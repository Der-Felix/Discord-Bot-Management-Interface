//! Gewinnspiele mit Teilnahme-Button.

use crate::discord::{speak, tr};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rand::Rng;
use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, CommandOptionType, ComponentInteraction, Context,
    CreateActionRow, CreateAllowedMentions, CreateButton, CreateCommand, CreateEmbed,
    CreateInteractionResponse, CreateInteractionResponseMessage, CreateMessage, EditMessage,
    GuildId, Http, MessageId, Permissions, RoleId, UserId,
};

use super::{
    describe, finish, int_arg, kit, option, reply, shorten, slash, str_arg, sub_args, subcommand,
};
use crate::manager::{lock, Bot, Session};

pub const BUTTON: &str = "giveaway:join";
/// Je Server.
const MAX_ACTIVE: usize = 25;
/// Je Bot; darueber werden die aeltesten beendeten vergessen.
const MAX_STORED: usize = 200;
const ANNOUNCE_ATTEMPTS: u8 = 5;

#[derive(Default)]
pub struct Giveaways(Mutex<HashMap<MessageId, Giveaway>>);

#[derive(Clone, Serialize, Deserialize)]
pub struct Giveaway {
    guild: GuildId,
    channel: ChannelId,
    prize: String,
    winners: usize,
    ends_at: u64,
    entrants: HashSet<UserId>,
    /// Wer davon die doppelte Chance hat.
    #[serde(default)]
    lucky: HashSet<UserId>,
    /// `Some` = beendet und ausgelost.
    drawn: Option<Vec<UserId>>,
    announced: bool,
    attempts: u8,
    #[serde(default)]
    needs: Needs,
}

/// Bedingungen für die Teilnahme.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Needs {
    pub role: Option<RoleId>,
    pub level: u32,
    /// Mindestalter des Kontos in Tagen.
    pub days: u64,
    /// Doppelte Gewinnchance für Booster und diese Rolle.
    pub bonus: Option<RoleId>,
}

impl Needs {
    fn describe(&self) -> String {
        let mut all = vec![];
        if let Some(role) = self.role {
            all.push(say!("Rolle <@&{role}>" | "Role <@&{role}>"));
        }
        if self.level > 0 {
            all.push(say!(
                "mindestens Level {}" | "at least level {}",
                self.level
            ));
        }
        if self.days > 0 {
            all.push(say!(
                "Konto älter als {} Tage" | "account older than {} days",
                self.days
            ));
        }
        all.join(", ")
    }

    /// Was fehlt, `None` = darf teilnehmen.
    fn missing(&self, roles: &[RoleId], level: u32, created: u64, now: u64) -> Option<String> {
        let ok = self.role.is_none_or(|r| roles.contains(&r))
            && level >= self.level
            && created + self.days * 86_400 <= now;
        (!ok).then(|| {
            say!(
                "Dafür fehlt dir etwas. Nötig: {}."
                    | "You're missing something for this. Required: {}.",
                self.describe()
            )
        })
    }
}

impl Giveaway {
    fn has(&self, user: UserId) -> bool {
        self.entrants.contains(&user) || self.drawn.as_ref().is_some_and(|d| d.contains(&user))
    }

    fn draw(&self, exclude: &[UserId]) -> Vec<UserId> {
        let mut rng = rand::rng();
        let mut left: Vec<UserId> = self.entrants.iter().copied().collect();
        left.retain(|u| !exclude.contains(u));
        let mut drawn = vec![];
        while drawn.len() < self.winners && !left.is_empty() {
            let weight = |u: &UserId| 1 + usize::from(self.lucky.contains(u));
            let mut at = rng.random_range(0..left.iter().map(weight).sum());
            let hit = left.iter().position(|u| {
                let own = weight(u);
                let hit = at < own;
                at = at.saturating_sub(own);
                hit
            });
            drawn.push(left.swap_remove(hit.unwrap_or(0)));
        }
        drawn
    }
}

impl Giveaways {
    pub fn save(&self) -> Vec<(MessageId, Giveaway)> {
        lock(&self.0)
            .iter()
            .map(|(id, g)| (*id, g.clone()))
            .collect()
    }

    pub fn load(data: Vec<(MessageId, Giveaway)>) -> Self {
        Self(Mutex::new(data.into_iter().collect()))
    }

    pub fn about(&self, guild: GuildId, user: UserId) -> Vec<String> {
        let all = lock(&self.0);
        let own = all.values().filter(|g| g.guild == guild && g.has(user));
        own.map(|g| {
            say!(
                "Teilnahme am Gewinnspiel „{}“" | "Entry in the giveaway \"{}\"",
                g.prize
            )
        })
        .collect()
    }

    pub fn forget(&self, guild: GuildId, user: UserId) {
        for g in lock(&self.0).values_mut().filter(|g| g.guild == guild) {
            g.entrants.remove(&user);
            g.lucky.remove(&user);
            if let Some(drawn) = &mut g.drawn {
                drawn.retain(|u| *u != user);
            }
        }
    }

    pub fn forget_guild(&self, guild: GuildId) {
        lock(&self.0).retain(|_, g| g.guild != guild);
    }

    pub fn people(&self, guild: GuildId) -> Vec<UserId> {
        let all = lock(&self.0);
        let own = all.values().filter(|g| g.guild == guild);
        let each = |g: &Giveaway| {
            let drawn = g.drawn.iter().flatten();
            g.entrants.iter().chain(drawn).copied().collect::<Vec<_>>()
        };
        own.flat_map(each).collect()
    }

    pub fn guilds(&self) -> Vec<GuildId> {
        lock(&self.0).values().map(|g| g.guild).collect()
    }

    /// `None` = nicht (mehr) aktiv, sonst (nimmt jetzt teil, Anzahl).
    fn toggle(&self, id: MessageId, user: UserId, now: u64) -> Option<(bool, usize)> {
        let mut all = lock(&self.0);
        let g = all
            .get_mut(&id)
            .filter(|g| g.drawn.is_none() && g.ends_at > now)?;
        let joined = g.entrants.insert(user);
        if !joined {
            g.entrants.remove(&user);
        }
        Some((joined, g.entrants.len()))
    }

    /// Lost faellige Gewinnspiele aus und liefert alle, die noch zu verkuenden sind.
    fn take_due(&self, now: u64) -> Vec<(MessageId, Giveaway)> {
        let mut due = Vec::new();
        for (id, g) in lock(&self.0).iter_mut() {
            if g.drawn.is_none() && g.ends_at <= now {
                g.drawn = Some(g.draw(&[]));
            }
            if g.drawn.is_some() && !g.announced && g.attempts < ANNOUNCE_ATTEMPTS {
                g.attempts += 1;
                due.push((*id, g.clone()));
            }
        }
        due
    }

    fn count(&self, guild: GuildId, which: impl Fn(&Giveaway) -> bool) -> usize {
        let all = lock(&self.0);
        all.values()
            .filter(|g| g.guild == guild && which(g))
            .count()
    }

    /// Preise und Nummern zur Auswahl: laufende oder schon ausgeloste, neue zuerst.
    pub fn names(&self, guild: GuildId, drawn: bool) -> Vec<(MessageId, String)> {
        let all = lock(&self.0);
        let own = all.iter();
        let own = own.filter(|(_, g)| g.guild == guild && g.drawn.is_some() == drawn);
        let mut own: Vec<_> = own.map(|(id, g)| (*id, shorten(&g.prize, 60))).collect();
        own.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
        own
    }

    pub fn channel(&self, guild: GuildId, id: MessageId) -> Option<ChannelId> {
        let all = lock(&self.0);
        all.get(&id).filter(|g| g.guild == guild).map(|g| g.channel)
    }

    /// Lost beim nächsten Durchgang aus. `false`: Es läuft keins mit dieser Nummer.
    pub fn end(&self, guild: GuildId, id: MessageId) -> bool {
        let mut all = lock(&self.0);
        let own = all.get_mut(&id);
        own.filter(|g| g.guild == guild && g.drawn.is_none())
            .map(|g| g.ends_at = 0)
            .is_some()
    }

    /// Kanal, Text und neue Gewinner.
    fn reroll(
        &self,
        guild: GuildId,
        id: Option<MessageId>,
    ) -> Result<(ChannelId, String, Vec<UserId>), &'static str> {
        let missing = tr("Kein beendetes Gewinnspiel mit dieser ID gefunden.");
        let mut all = lock(&self.0);
        let g = id.and_then(|id| all.get_mut(&id));
        let g = g.filter(|g| g.guild == guild).ok_or(missing)?;
        let new = g.draw(g.drawn.as_deref().ok_or(missing)?);
        if new.is_empty() {
            return Err(tr("Es gibt keine weiteren Teilnehmenden."));
        }
        g.drawn = Some(new.clone());
        let text = say!(
            "🎉 Neu ausgelost: {} – **{}**" | "🎉 Drawn again: {} – **{}**",
            mentions(&new),
            g.prize
        );
        Ok((g.channel, text, new))
    }

    fn insert(&self, id: MessageId, g: Giveaway) {
        let mut all = lock(&self.0);
        if all.len() >= MAX_STORED {
            let old = all
                .iter()
                .filter(|(_, g)| g.drawn.is_some())
                .min_by_key(|(_, g)| g.ends_at)
                .map(|(id, _)| *id);
            if let Some(old) = old {
                all.remove(&old);
            }
        }
        all.insert(id, g);
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn definition() -> CreateCommand {
    let id = || {
        option(
            CommandOptionType::String,
            "nachricht_id",
            "ID der Gewinnspiel-Nachricht",
        )
    };
    slash("giveaway", "Verwaltet Gewinnspiele")
        .default_member_permissions(Permissions::MANAGE_GUILD)
        .add_option(
            subcommand("start", "Startet ein Gewinnspiel in diesem Kanal")
                .add_sub_option(
                    option(
                        CommandOptionType::String,
                        "preis",
                        "Was gibt es zu gewinnen?",
                    )
                    .max_length(200),
                )
                .add_sub_option(
                    option(CommandOptionType::Integer, "minuten", "Laufzeit in Minuten")
                        .min_int_value(1)
                        .max_int_value(40_320),
                )
                .add_sub_option(
                    option(
                        CommandOptionType::Integer,
                        "gewinner",
                        "Anzahl (Standard: 1)",
                    )
                    .required(false)
                    .min_int_value(1)
                    .max_int_value(20),
                )
                .add_sub_option(
                    option(CommandOptionType::Role, "rolle", "Nur mit dieser Rolle")
                        .required(false),
                )
                .add_sub_option(kit::number("level", "Nur ab diesem Level", 1, 500).required(false))
                .add_sub_option(
                    kit::number("kontoalter", "Konto mindestens so viele Tage alt", 1, 3650)
                        .required(false),
                )
                .add_sub_option(
                    option(
                        CommandOptionType::Role,
                        "bonusrolle",
                        "Doppelte Gewinnchance",
                    )
                    .required(false),
                ),
        )
        .add_option(subcommand("end", "Beendet ein Gewinnspiel sofort").add_sub_option(id()))
        .add_option(subcommand("reroll", "Lost neue Gewinner aus").add_sub_option(id()))
        .add_option(subcommand("list", "Zeigt laufende Gewinnspiele"))
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let store = &store.giveaways;
    let (sub, args) = sub_args(cmd.data.options());
    let id = str_arg(&args, "nachricht_id")
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|id| *id != 0)
        .map(MessageId::new);
    match sub {
        "start" => {
            cmd.defer_ephemeral(ctx).await?;
            let new = New {
                channel: cmd.channel_id,
                prize: str_arg(&args, "preis"),
                minutes: int_arg(&args, "minuten").unwrap_or(1),
                winners: int_arg(&args, "gewinner").unwrap_or(1),
                needs: Needs {
                    role: kit::role_arg(&args, "rolle").map(|r| r.id),
                    level: int_arg(&args, "level").unwrap_or(0) as u32,
                    days: int_arg(&args, "kontoalter").unwrap_or(0) as u64,
                    bonus: kit::role_arg(&args, "bonusrolle").map(|r| r.id),
                },
            };
            let done = start(&ctx.http, store, guild, new).await;
            finish(ctx, cmd, done.unwrap_or_else(|text| text)).await
        }
        "end" => {
            let text = match id.is_some_and(|id| store.end(guild, id)) {
                true => tr("Das Gewinnspiel wird jetzt ausgelost."),
                false => tr("Kein laufendes Gewinnspiel mit dieser ID gefunden."),
            };
            reply(ctx, cmd, text, true).await
        }
        "reroll" => {
            let (_, text, new) = match store.reroll(guild, id) {
                Ok(drawn) => drawn,
                Err(text) => return reply(ctx, cmd, text, true).await,
            };
            let message = CreateInteractionResponseMessage::new()
                .content(text)
                .allowed_mentions(CreateAllowedMentions::new().users(new));
            cmd.create_response(ctx, CreateInteractionResponse::Message(message))
                .await
        }
        _ => {
            let mut lines: Vec<String> = lock(&store.0)
                .iter()
                .filter(|(_, g)| g.guild == guild && g.drawn.is_none())
                .map(|(id, g)| {
                    let prize = shorten(&g.prize, 30);
                    say!(
                        "`{id}` {prize} – <t:{}:R>, {} dabei"
                            | "`{id}` {prize} – <t:{}:R>, {} taking part",
                        g.ends_at,
                        g.entrants.len()
                    )
                })
                .collect();
            if lines.is_empty() {
                lines.push(tr("Keine laufenden Gewinnspiele.").into());
            }
            reply(ctx, cmd, shorten(&lines.join("\n"), 2000), true).await
        }
    }
}

/// Angaben zu einem neuen Gewinnspiel.
pub struct New<'a> {
    pub channel: ChannelId,
    pub prize: &'a str,
    pub minutes: i64,
    pub winners: i64,
    pub needs: Needs,
}

pub async fn start(
    http: &Http,
    store: &Giveaways,
    guild: GuildId,
    new: New<'_>,
) -> Result<String, String> {
    let active = store.count(guild, |g| g.drawn.is_none());
    if active >= MAX_ACTIVE {
        return Err(tr("Es laufen bereits zu viele Gewinnspiele.").into());
    }
    let minutes = new.minutes.clamp(1, 40_320) as u64;
    let g = Giveaway {
        guild,
        channel: new.channel,
        prize: new.prize.to_owned(),
        winners: new.winners.clamp(1, 20) as usize,
        ends_at: now() + minutes * 60,
        entrants: HashSet::new(),
        drawn: None,
        announced: false,
        attempts: 0,
        lucky: HashSet::new(),
        needs: new.needs,
    };
    let button = CreateButton::new(BUTTON)
        .label(tr("Teilnehmen"))
        .emoji('🎉')
        .style(ButtonStyle::Primary);
    let message = CreateMessage::new()
        .embed(embed(&g))
        .components(vec![CreateActionRow::Buttons(vec![button])]);
    match new.channel.send_message(http, message).await {
        Ok(m) => {
            store.insert(m.id, g);
            Ok(say!(
                "Gewinnspiel gestartet. Nachrichten-ID: `{}`"
                    | "Giveaway started. Message ID: `{}`",
                m.id
            ))
        }
        Err(e) => Err(say!(
            "Ich kann hier nicht schreiben. {}" | "I can't write here. {}",
            describe(&e)
        )),
    }
}

/// Lost neu aus und sagt es dort, wo das Gewinnspiel lief.
pub async fn reroll(
    http: &Http,
    store: &Giveaways,
    guild: GuildId,
    id: MessageId,
) -> Result<(), String> {
    let (channel, text, new) = store.reroll(guild, Some(id))?;
    let message = CreateMessage::new()
        .content(text)
        .allowed_mentions(CreateAllowedMentions::new().users(new));
    let sent = channel.send_message(http, message).await;
    sent.map(drop).map_err(|e| describe(&e))
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let active = bot.has("giveaway");
    let store = bot.store();
    let needs = lock(&store.giveaways.0)
        .get(&c.message.id)
        .map(|g| g.needs.clone())
        .unwrap_or_default();
    let roles = c.member.as_ref().map(|m| m.roles.as_slice());
    let roles = roles.unwrap_or_default();
    let level = c
        .guild_id
        .map_or(0, |g| store.levels.get(g).level(c.user.id));
    let created = c.user.created_at().unix_timestamp().max(0) as u64;
    if let Some(text) = needs.missing(roles, level, created, now()) {
        // Austragen geht immer.
        let inside = lock(&store.giveaways.0)
            .get(&c.message.id)
            .is_some_and(|g| g.entrants.contains(&c.user.id));
        if active && !inside {
            return kit::whisper(ctx, c, text).await;
        }
    }
    if needs.bonus.is_some_and(|r| roles.contains(&r)) {
        if let Some(g) = lock(&store.giveaways.0).get_mut(&c.message.id) {
            g.lucky.insert(c.user.id);
        }
    }
    let text = match active
        .then(|| bot.store().giveaways.toggle(c.message.id, c.user.id, now()))
        .flatten()
    {
        // Der Button bleibt sichtbar, auch wenn das Modul abgeschaltet wird.
        _ if !active => tr("Dieses Modul ist nicht aktiv.").into(),
        Some((true, n)) => say!(
            "🎉 Du nimmst teil! ({n} dabei) Nochmal klicken zum Austragen."
                | "🎉 You're in! ({n} taking part) Click again to leave."
        ),
        Some((false, _)) => tr("Du nimmst nicht mehr teil.").into(),
        None => tr("Dieses Gewinnspiel ist beendet.").into(),
    };
    let message = CreateInteractionResponseMessage::new()
        .content(text)
        .ephemeral(true);
    c.create_response(ctx, CreateInteractionResponse::Message(message))
        .await
}

/// Lost faellige Gewinnspiele aus, solange der Bot laeuft. Was waehrend eines
/// Stopps ablief, wird beim naechsten Start nachgeholt.
pub async fn ticker(http: Arc<Http>, session: Session) {
    let all = session.bot.store();
    let store = &all.giveaways;
    loop {
        tokio::time::sleep(Duration::from_secs(3)).await;
        for (id, g) in store.take_due(now()) {
            let told = speak(&all, Some(g.guild), announce(&http, id, &g)).await;
            match told {
                Ok(()) => {
                    if let Some(g) = lock(&store.0).get_mut(&id) {
                        g.announced = true;
                    }
                }
                Err(e) => tracing::warn!(bot = %session.bot.id, "Gewinnspiel: {}", describe(&e)),
            }
        }
    }
}

async fn announce(http: &Http, id: MessageId, g: &Giveaway) -> serenity::Result<()> {
    let winners = g.drawn.clone().unwrap_or_default();
    let text = if winners.is_empty() {
        say!(
            "Das Gewinnspiel **{}** endet ohne Teilnehmende."
                | "The giveaway **{}** ends without participants.",
            g.prize
        )
    } else {
        say!(
            "🎉 Glückwunsch {}! Gewonnen: **{}**" | "🎉 Congratulations {}! You won: **{}**",
            mentions(&winners),
            g.prize
        )
    };
    let message = CreateMessage::new()
        .content(text)
        .allowed_mentions(CreateAllowedMentions::new().users(winners));
    g.channel.send_message(http, message).await?;
    // Die Originalnachricht kann geloescht sein; die Verkuendung zaehlt.
    let edit = EditMessage::new().embed(embed(g)).components(vec![]);
    let _ = g.channel.edit_message(http, id, edit).await;
    Ok(())
}

fn embed(g: &Giveaway) -> CreateEmbed {
    let state = match &g.drawn {
        None => say!(
            "Endet <t:{}:R>\nGewinner: {}" | "Ends <t:{}:R>\nWinners: {}",
            g.ends_at,
            g.winners
        ),
        Some(w) if w.is_empty() => tr("Beendet – keine Teilnehmenden").into(),
        Some(w) => say!("Beendet – gewonnen: {}" | "Ended – won by: {}", mentions(w)),
    };
    let needs = match g.needs.describe() {
        t if t.is_empty() => t,
        t => say!("\nVoraussetzung: {t}" | "\nRequirement: {t}"),
    };
    let bonus = g.needs.bonus.map_or(String::new(), |r| {
        say!("\nDoppelte Chance mit <@&{r}>" | "\nDouble chance with <@&{r}>")
    });
    CreateEmbed::new()
        .title(tr("🎉 Gewinnspiel"))
        .description(format!("**{}**\n\n{state}{needs}{bonus}", g.prize))
}

fn mentions(users: &[UserId]) -> String {
    let all: Vec<String> = users.iter().map(|u| format!("<@{u}>")).collect();
    all.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_name_what_is_missing() {
        let day = 86_400;
        let needs = Needs {
            role: Some(RoleId::new(7)),
            level: 3,
            days: 30,
            bonus: None,
        };
        let role = [RoleId::new(7)];
        assert_eq!(needs.missing(&role, 3, 0, 30 * day), None);
        assert!(needs.missing(&[], 3, 0, 30 * day).is_some());
        assert!(needs.missing(&role, 2, 0, 30 * day).is_some());
        let text = needs.missing(&role, 3, day, 30 * day).unwrap();
        assert!(text.contains("<@&7>") && text.contains("Level 3") && text.contains("30 Tage"));
        assert_eq!(Needs::default().missing(&[], 0, 5, 5), None);
    }

    #[test]
    fn bonus_entries_win_twice_as_often() {
        let mut g = giveaway(1);
        g.entrants = [1, 2, 3].map(UserId::new).into();
        g.lucky = [3].map(UserId::new).into();
        let wins = (0..4000)
            .filter(|_| g.draw(&[]) == [UserId::new(3)])
            .count();
        assert!((1800..2200).contains(&wins), "{wins}");
        g.winners = 5;
        assert_eq!(g.draw(&[UserId::new(1)]).len(), 2);
    }

    fn giveaway(winners: usize) -> Giveaway {
        Giveaway {
            lucky: HashSet::new(),
            needs: Needs::default(),
            guild: GuildId::new(1),
            channel: ChannelId::new(1),
            prize: "Preis".into(),
            winners,
            ends_at: 100,
            entrants: HashSet::new(),
            drawn: None,
            announced: false,
            attempts: 0,
        }
    }

    #[test]
    fn join_leave_and_draw() {
        let all = Giveaways::default();
        let id = MessageId::new(7);
        all.insert(id, giveaway(2));
        for u in 1..=3 {
            assert!(all.toggle(id, UserId::new(u), 50).unwrap().0);
        }
        assert_eq!(all.toggle(id, UserId::new(3), 50), Some((false, 2)));
        assert!(all.take_due(99).is_empty());
        // Nach Ablauf ist keine Teilnahme mehr moeglich, auch vor der Auslosung.
        assert_eq!(all.toggle(id, UserId::new(9), 100), None);

        let first = all.take_due(100)[0].1.drawn.clone().unwrap();
        let unique: HashSet<_> = first.iter().map(|u| u.get()).collect();
        assert_eq!(unique, HashSet::from([1, 2]));
        // Fehlgeschlagene Verkuendung wird mit denselben Gewinnern wiederholt, aber begrenzt.
        assert_eq!(all.take_due(101)[0].1.drawn.as_ref(), Some(&first));
        for _ in 0..ANNOUNCE_ATTEMPTS {
            all.take_due(102);
        }
        assert!(all.take_due(103).is_empty());
    }

    #[test]
    fn reroll_excludes_previous_winners() {
        let mut g = giveaway(5);
        g.entrants = (1..=4).map(UserId::new).collect();
        let next = g.draw(&[UserId::new(1), UserId::new(2)]);
        assert_eq!(next.len(), 2);
        assert!(!next.contains(&UserId::new(1)) && !next.contains(&UserId::new(2)));
    }

    /// Auch wenn das Modul zwischendurch abgeschaltet war.
    #[tokio::test]
    async fn giveaways_and_token_survive_updates() {
        use crate::manager::{CreateBot, Manager, SetToken, UpdateBot};

        let manager = Manager::new(Arc::new(crate::discord::DiscordConnector::default()));
        let token = format!("{0}.{0}.{0}", "a".repeat(20));
        let view = manager
            .create(CreateBot {
                name: "Alt".into(),
                token: Some(token.clone()),
                modules: vec!["giveaway".into()],
                rules: String::new(),
            })
            .unwrap();
        let bot = manager.get(&view.id).unwrap();
        bot.store().giveaways.insert(MessageId::new(7), giveaway(1));

        for modules in [vec!["poll".to_owned()], vec!["giveaway".to_owned()]] {
            let new = UpdateBot {
                name: "Neu".into(),
                modules,
                rules: "R".into(),
            };
            assert_eq!(manager.update(&view.id, new).await.unwrap().id, view.id);
        }
        let bot = manager.get(&view.id).unwrap();
        assert_eq!(bot.token().unwrap().expose(), token);
        assert_eq!(bot.config().name, "Neu");
        let joined = bot
            .store()
            .giveaways
            .toggle(MessageId::new(7), UserId::new(1), 50);
        assert_eq!(joined, Some((true, 1)));

        // Ein zurueckgesetztes Token gehoert zum selben Discord-Bot, ein fremdes nicht.
        let old_run = bot.store();
        for (first, kept) in [("a", 1), ("b", 0)] {
            let token = format!("{}.{1}.{1}", first.repeat(20), "c".repeat(20));
            manager
                .set_token(&view.id, SetToken { token })
                .await
                .unwrap();
            assert_eq!(lock(&bot.store().giveaways.0).len(), kept);
        }
        // Nachzuegler des alten Laufs erreichen den neuen Zustand nicht.
        old_run.giveaways.insert(MessageId::new(8), giveaway(1));
        assert!(lock(&bot.store().giveaways.0).is_empty());
    }
}
