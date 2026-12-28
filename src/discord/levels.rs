//! Erfahrungspunkte fürs Schreiben und Sprechen, Ränge und Rollen als Belohnung.

use crate::discord::{or_default, speak, tr};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Mutex,
    time::{Duration, Instant},
};

use rand::Rng;
use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, CommandInteraction, Context, CreateAttachment, CreateCommand, CreateEmbed,
    CreateInteractionResponseFollowup, GuildId, Message, Permissions, RoleId, User, UserId,
};

use super::{
    card, describe, finish, int_arg,
    kit::{
        self, allowed, bool_arg, channel, channel_arg, embed, number, ranking, role, role_arg,
        text, user, user_arg, Guilds,
    },
    option,
    privacy::Personal,
    reaction::check_role,
    reply,
    settings::{length, Places},
    slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::{lock, Bot};

const COOLDOWN: Duration = Duration::from_secs(60);
const VOICE_XP: u64 = 8;
const DEFAULT: &str = "🎉 {user} ist jetzt Level **{level}**!";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Score {
    xp: u64,
    messages: u64,
    voice: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Levels {
    users: HashMap<UserId, Score>,
    rewards: BTreeMap<u32, RoleId>,
    ignored: BTreeSet<ChannelId>,
    /// Kanal für Aufstiege, sonst dort, wo geschrieben wurde.
    channel: Option<ChannelId>,
    silent: bool,
    text: String,
    /// Prozent, 0 = nicht gesetzt (100).
    rate: u64,
}

pub type Data = Guilds<Levels>;

impl Personal for Levels {
    fn about(&self, user: UserId) -> Vec<String> {
        let own = self.users.get(&user).into_iter();
        own.map(|s| {
            say!(
                "Level {}: {} Punkte, {} Nachrichten, {} Minuten im Sprachkanal"
                    | "Level {}: {} points, {} messages, {} minutes in voice channels",
                level(s.xp).0,
                s.xp,
                s.messages,
                s.voice
            )
        })
        .collect()
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.users.remove(&user);
    }

    fn people(&self) -> Vec<UserId> {
        self.users.keys().copied().collect()
    }
}

#[derive(Default)]
pub struct Cooldowns(Mutex<HashMap<(GuildId, UserId), Instant>>);

impl Cooldowns {
    fn ready(&self, key: (GuildId, UserId)) -> bool {
        let mut all = lock(&self.0);
        if all.len() > 10_000 {
            all.retain(|_, t| t.elapsed() < COOLDOWN);
        }
        let ready = all.get(&key).is_none_or(|t| t.elapsed() >= COOLDOWN);
        if ready {
            all.insert(key, Instant::now());
        }
        ready
    }
}

/// Punkte von diesem bis zum nächsten Level.
fn step(level: u32) -> u64 {
    let l = u64::from(level);
    5 * l * l + 50 * l + 100
}

/// Level und Fortschritt darin.
pub fn level(mut xp: u64) -> (u32, u64) {
    let mut level = 0;
    while xp >= step(level) && level < 1000 {
        xp -= step(level);
        level += 1;
    }
    (level, xp)
}

fn total(level: u32) -> u64 {
    (0..level).map(step).sum()
}

impl Levels {
    pub fn level(&self, user: UserId) -> u32 {
        self.users.get(&user).map_or(0, |s| level(s.xp).0)
    }

    pub fn set(&mut self, user: UserId, level: u32) -> String {
        self.users.entry(user).or_default().xp = total(level.min(1000));
        say!("<@{user}> ist jetzt Level {level}." | "<@{user}> is now level {level}.")
    }

    /// Neues Level, falls die Punkte dafür reichen.
    fn earn(&mut self, user: UserId, xp: u64) -> Option<u32> {
        let rate = if self.rate == 0 { 100 } else { self.rate };
        let score = self.users.entry(user).or_default();
        let before = level(score.xp).0;
        score.xp += xp * rate / 100;
        let after = level(score.xp).0;
        (after > before).then_some(after)
    }

    fn place(&self, user: UserId) -> usize {
        let own = self.users.get(&user).map_or(0, |s| s.xp);
        1 + self.users.values().filter(|s| s.xp > own).count()
    }
}

#[derive(Serialize, Deserialize)]
struct Reward {
    level: u32,
    role: RoleId,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    channel: Option<ChannelId>,
    silent: bool,
    text: String,
    rate: u64,
    ignored: BTreeSet<ChannelId>,
    rewards: Vec<Reward>,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    store.levels.with(guild, |l| Form {
        channel: l.channel,
        silent: l.silent,
        text: or_default(&l.text, DEFAULT).to_owned(),
        rate: if l.rate == 0 { 100 } else { l.rate },
        ignored: l.ignored.clone(),
        rewards: l
            .rewards
            .iter()
            .map(|(level, role)| Reward {
                level: *level,
                role: *role,
            })
            .collect(),
    })
}

/// Ändert nur die Einstellungen, die Punkte der Mitglieder bleiben.
pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    places.channel(form.channel)?;
    for channel in &form.ignored {
        places.channel(Some(*channel))?;
    }
    length(form.text.trim(), 500)?;
    if !(10..=1000).contains(&form.rate) {
        return Err("Das Tempo muss zwischen 10 und 1000 Prozent liegen.".into());
    }
    let mut rewards = BTreeMap::new();
    for Reward { level, role } in form.rewards {
        places.assignable(Some(role))?;
        if !(1..=500).contains(&level) {
            return Err("Belohnungen gibt es für Level 1 bis 500.".into());
        }
        if rewards.insert(level, role).is_some() {
            return Err(format!("Für Level {level} sind zwei Rollen eingetragen."));
        }
    }
    store.levels.with(guild, |l| {
        l.channel = form.channel;
        l.silent = form.silent;
        l.text = form.text.trim().to_owned();
        l.rate = form.rate;
        l.ignored = form.ignored;
        l.rewards = rewards;
    });
    Ok(())
}

pub fn top(bot: &Bot, guild: GuildId) -> CreateEmbed {
    let all = bot.store().levels.get(guild).users;
    let list = all.iter().map(|(u, s)| (*u, s.xp)).collect();
    embed(tr("🏆 Rangliste"), ranking(list, "XP"))
}

/// Der eigene Stand als Text für das Menü.
pub fn own(bot: &Bot, guild: GuildId, user: UserId) -> String {
    let all = bot.store().levels.get(guild);
    let score = all.users.get(&user).cloned().unwrap_or_default();
    let (level, progress) = level(score.xp);
    say!(
        "**Level {level}** · Platz {}\n{progress} / {} XP · {} Nachrichten · {} Minuten Sprache"
            | "**Level {level}** · Rank {}\n{progress} / {} XP · {} messages · {} minutes of voice",
        all.place(user),
        step(level),
        score.messages,
        score.voice
    )
}

pub fn definitions() -> Vec<CreateCommand> {
    let manage = "(Server verwalten)";
    vec![
        slash("rank", "Zeigt dein Level als Karte")
            .add_option(user("Standard: du selbst").required(false)),
        slash("leaderboard", "Zeigt die aktivsten Mitglieder"),
        slash("level", "Stellt das Levelsystem ein")
            .default_member_permissions(Permissions::MANAGE_GUILD)
            .add_option(
                subcommand("reward", "Rolle ab einem Level")
                    .add_sub_option(number("level", "Ab diesem Level", 1, 500))
                    .add_sub_option(role("Leer lassen zum Entfernen").required(false)),
            )
            .add_option(
                subcommand(
                    "message",
                    &say!("Meldung beim Aufstieg {manage}" | "Message on level-up {manage}"),
                )
                .add_sub_option(channel("Leer: dort, wo geschrieben wurde").required(false))
                .add_sub_option(text("text", "Platzhalter: {user}, {level}", 500).required(false))
                .add_sub_option(
                    option(
                        serenity::all::CommandOptionType::Boolean,
                        "aus",
                        "Keine Meldungen",
                    )
                    .required(false),
                ),
            )
            .add_option(
                subcommand(
                    "ignore",
                    "Kein XP in einem Kanal, erneut wählen hebt es auf",
                )
                .add_sub_option(channel("Welcher Kanal")),
            )
            .add_option(
                subcommand("rate", "Wie schnell man aufsteigt").add_sub_option(number(
                    "prozent",
                    "Standard: 100",
                    10,
                    1000,
                )),
            )
            .add_option(
                subcommand("set", "Setzt das Level eines Mitglieds")
                    .add_sub_option(user("Wessen Level"))
                    .add_sub_option(number("level", "Neues Level", 0, 500)),
            )
            .add_option(subcommand("show", "Zeigt die Einstellungen")),
    ]
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let options = cmd.data.options();
    match cmd.data.name.as_str() {
        "rank" => {
            let who = user_arg(&options, "mitglied").unwrap_or(&cmd.user);
            rank(ctx, bot, cmd, guild, who).await
        }
        "leaderboard" => kit::show(ctx, cmd, top(bot, guild), false).await,
        _ => settings(ctx, bot, cmd, guild).await,
    }
}

async fn rank(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
    who: &User,
) -> serenity::Result<()> {
    let all = bot.store().levels.get(guild);
    let score = all.users.get(&who.id).cloned().unwrap_or_default();
    let (level, progress) = level(score.xp);
    let next = step(level);
    let place = all.place(who.id);
    cmd.defer(ctx).await?;
    let name = who.global_name.as_deref().unwrap_or(&who.name);
    let details = say!(
        "{} Nachrichten  ·  {} Minuten Sprache" | "{} messages  ·  {} minutes of voice",
        score.messages,
        score.voice
    );
    let picture = card::render(&card::Card {
        avatar: Some(who.face()),
        title: name.to_owned(),
        right: say!("Level {level}   #{place}" | "Level {level}   #{place}"),
        lines: vec![format!("{progress} / {next} XP"), details.clone()],
        bar: Some(progress as f32 / next as f32),
    })
    .await;
    match picture {
        Some(png) => {
            let file = CreateAttachment::bytes(png, "rang.png");
            let message = CreateInteractionResponseFollowup::new().add_file(file);
            cmd.create_followup(ctx, message).await.map(drop)
        }
        // Ohne FFmpeg oder Schriftart geht es als Text.
        None => {
            let text = say!(
                "**{name}** · Level {level} · Platz {place}\n{progress} / {next} XP · {details}" | "**{name}** · Level {level} · Rank {place}\n{progress} / {next} XP · {details}"
            );
            finish(ctx, cmd, text).await
        }
    }
}

async fn settings(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    let wanted = int_arg(&options, "level").unwrap_or(0).max(0) as u32;
    if sub == "reward" {
        let role = role_arg(&options, "rolle");
        if let Some(role) = role {
            if let Err(text) = check_role(ctx, cmd, guild, role).await {
                return finish(ctx, cmd, text).await;
            }
        }
        let text = store.levels.with(guild, |l| match role {
            Some(role) => {
                l.rewards.insert(wanted, role.id);
                say!(
                    "Ab Level {wanted} gibt es <@&{}>." | "From level {wanted} on you get <@&{}>.",
                    role.id
                )
            }
            None => {
                l.rewards.remove(&wanted);
                say!("Keine Rolle mehr für Level {wanted}." | "No more role for level {wanted}.")
            }
        });
        return finish(ctx, cmd, text).await;
    }
    let text = store.levels.with(guild, |l| match sub {
        "message" => {
            l.channel = channel_arg(&options, "kanal").map(|c| c.id);
            l.text = str_arg(&options, "text").into();
            l.silent = bool_arg(&options, "aus").unwrap_or(false);
            tr("Gespeichert.").to_owned()
        }
        "ignore" => match channel_arg(&options, "kanal").map(|c| c.id) {
            Some(c) if l.ignored.remove(&c) => {
                say!("In <#{c}> gibt es wieder XP." | "XP is back on in <#{c}>.")
            }
            Some(c) => {
                l.ignored.insert(c);
                say!("In <#{c}> gibt es kein XP mehr." | "There is no more XP in <#{c}>.")
            }
            None => tr("Der Kanal ist ungültig.").into(),
        },
        "rate" => {
            l.rate = int_arg(&options, "prozent").unwrap_or(100) as u64;
            say!(
                "Es gibt jetzt {} % der üblichen Punkte."
                    | "Members now get {} % of the usual points.",
                l.rate
            )
        }
        "set" => match user_arg(&options, "mitglied") {
            Some(u) => l.set(u.id, wanted),
            None => tr("Das Mitglied ist ungültig.").into(),
        },
        _ => {
            let rewards = l
                .rewards
                .iter()
                .map(|(n, r)| say!("Level {n}: <@&{r}>" | "Level {n}: <@&{r}>"));
            let rewards = rewards.collect::<Vec<_>>().join("\n");
            let ignored = l.ignored.iter().map(|c| format!("<#{c}>"));
            let ignored = ignored.collect::<Vec<_>>().join(" ");
            say!(
                "**Belohnungen**\n{}\n**Ohne XP:** {}\n**Tempo:** {} %"
                    | "**Rewards**\n{}\n**Without XP:** {}\n**Speed:** {} %",
                if rewards.is_empty() {
                    tr("keine")
                } else {
                    &rewards
                },
                if ignored.is_empty() {
                    tr("keine")
                } else {
                    &ignored
                },
                if l.rate == 0 { 100 } else { l.rate },
            )
        }
    });
    finish(ctx, cmd, text).await
}

pub async fn on_message(ctx: &Context, bot: &Bot, guild: GuildId, m: &Message) {
    let store = bot.store();
    let user = m.author.id;
    let ready = store.cooldowns.ready((guild, user));
    let xp = rand::rng().random_range(15..=25);
    let up = store.levels.with(guild, |l| {
        if l.ignored.contains(&m.channel_id) {
            return None;
        }
        l.users.entry(user).or_default().messages += 1;
        ready.then(|| l.earn(user, xp)).flatten()
    });
    if let Some(level) = up {
        rise(ctx, bot, guild, user, level, Some(m.channel_id)).await;
    }
}

/// Einmal je Minute: Wer sich mit anderen unterhält, bekommt Punkte.
pub async fn on_minute(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    for guild in ctx.cache.guilds() {
        let talking = talking(ctx, guild);
        let up: Vec<_> = store.levels.with(guild, |l| {
            let all = talking.iter().filter(|(_, c)| !l.ignored.contains(c));
            let users: Vec<_> = all.map(|(u, _)| *u).collect();
            let up = users.into_iter().filter_map(|user| {
                l.users.entry(user).or_default().voice += 1;
                l.earn(user, VOICE_XP).map(|level| (user, level))
            });
            up.collect()
        });
        for (user, level) in up {
            let told = rise(ctx, bot, guild, user, level, None);
            speak(&store, Some(guild), told).await;
        }
    }
}

/// Wer mit mindestens einem weiteren Menschen spricht und nicht taub geschaltet ist.
pub fn talking(ctx: &Context, guild: GuildId) -> Vec<(UserId, ChannelId)> {
    let Some(guild) = ctx.cache.guild(guild) else {
        return vec![];
    };
    let afk = guild.afk_metadata.as_ref().map(|a| a.afk_channel_id);
    let human = |u: &UserId, v: &serenity::all::VoiceState| {
        let member = v.member.as_ref().or_else(|| guild.members.get(u));
        member.is_some_and(|m| !m.user.bot)
    };
    let states = guild.voice_states.iter();
    let active = states.filter(|(u, v)| !v.self_deaf && !v.deaf && human(u, v));
    let active: Vec<_> = active
        .filter_map(|(u, v)| v.channel_id.map(|c| (*u, c)))
        .filter(|(_, c)| afk != Some(*c))
        .collect();
    let together = |c: ChannelId| active.iter().filter(|(_, x)| *x == c).count() > 1;
    active
        .iter()
        .copied()
        .filter(|(_, c)| together(*c))
        .collect()
}

async fn rise(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    user: UserId,
    level: u32,
    here: Option<ChannelId>,
) {
    let l = bot.store().levels.with(guild, |l| {
        (
            l.rewards.clone(),
            l.channel.or(here),
            l.silent,
            l.text.clone(),
        )
    });
    let (rewards, channel, silent, text) = l;
    for role in rewards.range(..=level).map(|(_, r)| *r) {
        let reason = Some(tr("Levelbelohnung"));
        if let Err(e) = ctx.http.add_member_role(guild, user, role, reason).await {
            tracing::warn!(bot = %bot.id, "Levelbelohnung: {}", describe(&e));
        }
    }
    if let Some(channel) = channel.filter(|_| !silent) {
        let text = or_default(&text, DEFAULT);
        let text = text
            .replace("{user}", &format!("<@{user}>"))
            .replace("{level}", &level.to_string());
        let mentions = serenity::all::CreateAllowedMentions::new().users(vec![user]);
        let message = kit::message(text).allowed_mentions(mentions);
        crate::journal::tell(
            "levels",
            "Meldung zum Aufstieg",
            channel.send_message(ctx, message).await,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_match_their_totals() {
        assert_eq!(level(0), (0, 0));
        assert_eq!(level(99), (0, 99));
        assert_eq!(level(100), (1, 0));
        for l in [1, 5, 50, 500] {
            assert_eq!(level(total(l)), (l, 0));
            assert_eq!(level(total(l) - 1).0, l - 1);
        }
    }

    #[test]
    fn earning_reports_only_new_levels() {
        let mut l = Levels::default();
        let user = UserId::new(1);
        assert_eq!(l.earn(user, 99), None);
        assert_eq!(l.earn(user, 1), Some(1));
        l.rate = 200;
        assert_eq!(l.earn(user, 10), None);
        assert_eq!(l.users[&user].xp, 120);
        l.earn(UserId::new(2), 500);
        assert_eq!((l.place(user), l.place(UserId::new(2))), (2, 1));
    }

    #[test]
    fn messages_count_once_a_minute() {
        let c = Cooldowns::default();
        let key = (GuildId::new(1), UserId::new(1));
        assert!(c.ready(key) && !c.ready(key));
        assert!(c.ready((GuildId::new(2), UserId::new(1))));
    }
}
