//! Schutz vor Raids und Prüfung neuer Mitglieder.

use crate::discord::{tr, within};
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::{Duration, Instant},
};

use rand::{seq::SliceRandom, Rng};
use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context, CreateCommand,
    CreateInteractionResponse, CreateMessage, EditMember, GuildId, Http, Member, Permissions,
    RoleId, Timestamp, UserId,
};

use super::{
    describe, finish, int_arg,
    kit::{
        self, allowed, button, channel, channel_arg, choices, embed, now, number, response, role,
        role_arg, rows, text, Guilds, RED,
    },
    logs,
    reaction::check_role,
    reply,
    settings::Places,
    setup::lacking,
    slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::{lock, Bot};

/// So lange gilt der Alarm nach dem letzten auffälligen Beitritt.
const ALARM: Duration = Duration::from_secs(600);
const ANIMALS: [(&str, &str); 10] = [
    ("🐸", "den Frosch"),
    ("🐘", "den Elefanten"),
    ("🦊", "den Fuchs"),
    ("🐢", "die Schildkröte"),
    ("🐙", "den Kraken"),
    ("🦉", "die Eule"),
    ("🐝", "die Biene"),
    ("🐧", "den Pinguin"),
    ("🦁", "den Löwen"),
    ("🐌", "die Schnecke"),
];
pub(super) const PUNISHMENTS: [(&str, &str); 3] = [
    ("Eine Stunde stummschalten", "timeout"),
    ("Kicken", "kick"),
    ("Bannen", "ban"),
];

/// Das Recht, mit dem jemand in Discord selbst so strafen dürfte.
pub(super) fn right(punishment: &str) -> Permissions {
    match punishment {
        "ban" => Permissions::BAN_MEMBERS,
        "kick" => Permissions::KICK_MEMBERS,
        _ => Permissions::MODERATE_MEMBERS,
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Protection {
    /// So viele Beitritte in so vielen Sekunden lösen den Alarm aus.
    raid: Option<(u32, u32)>,
    punishment: String,
    min_age_days: u32,
    verified: Option<RoleId>,
}

pub type Data = Guilds<Protection>;

#[derive(Serialize, Deserialize)]
pub struct Form {
    raid: bool,
    joins: u32,
    seconds: u32,
    punishment: String,
    age: u32,
    role: Option<RoleId>,
    /// Hierhin kommt beim Speichern eine neue Schaltfläche zum Bestätigen.
    panel: Option<ChannelId>,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let p = store.protection.get(guild);
    let (joins, seconds) = p.raid.unwrap_or((8, 30));
    Form {
        raid: p.raid.is_some(),
        joins,
        seconds,
        punishment: match p.punishment.is_empty() {
            true => "timeout".into(),
            false => p.punishment,
        },
        age: p.min_age_days,
        role: p.verified,
        panel: None,
    }
}

pub async fn apply(
    store: &Store,
    http: &Http,
    guild: GuildId,
    form: Form,
    places: &Places,
) -> Result<(), String> {
    if !(3..=100).contains(&form.joins) || !(5..=600).contains(&form.seconds) {
        return Err(tr("Erlaubt sind 3 bis 100 Beitritte in 5 bis 600 Sekunden.").into());
    }
    if !PUNISHMENTS.iter().any(|(_, kind)| *kind == form.punishment) {
        return Err(tr("Diese Strafe gibt es nicht.").into());
    }
    if form.age > 365 {
        return Err(tr("Das Mindestalter darf höchstens 365 Tage sein.").into());
    }
    places.assignable(form.role)?;
    places.channel(form.panel)?;
    let old = self::form(store, guild);
    let key = |f: &Form| (f.raid, f.joins, f.seconds, f.punishment.clone());
    if form.raid && key(&form) != key(&old) {
        places.may(right(&form.punishment))?;
    }
    if form.age > 0 && form.age != old.age {
        places.may(Permissions::KICK_MEMBERS)?;
    }
    if let Some(channel) = form.panel {
        if form.role.is_none() {
            return Err(tr("Wähle zuerst die Rolle nach der Bestätigung.").into());
        }
        send_panel(store, http, guild, channel).await?;
    }
    store.protection.with(guild, |p| {
        p.raid = form.raid.then_some((form.joins, form.seconds));
        p.punishment = form.punishment;
        p.min_age_days = form.age;
        p.verified = form.role;
    });
    Ok(())
}

pub async fn send_panel(
    store: &Store,
    http: &Http,
    guild: GuildId,
    channel: ChannelId,
) -> Result<(), String> {
    let message = within(store, guild, panel);
    let sent = channel.send_message(http, message).await;
    sent.map(drop).map_err(|e| describe(&e))
}

/// Ohne Rolle hätte die Bestätigung keine Folge.
pub fn is_ready(store: &Store, guild: GuildId) -> bool {
    store.protection.read(guild, |p| p.verified.is_some())
}

/// Nachricht mit der Schaltfläche zum Bestätigen.
fn panel() -> CreateMessage {
    kit::message("")
        .embed(embed(
            tr("Bist du ein Mensch?"),
            tr("Klicke auf die Schaltfläche und löse die kurze Aufgabe. Danach siehst du den ganzen Server."),
        ))
        .components(rows(vec![button(
            "verify:start",
            tr("Bestätigen"),
            ButtonStyle::Success,
        )]))
}

/// Flüchtiger Stand, der einen Neustart nicht überleben muss.
#[derive(Default)]
pub struct Watch {
    joins: Mutex<HashMap<GuildId, Joins>>,
    /// Gesuchtes Tier je Mitglied und die Zeit des letzten Fehlers.
    checks: Mutex<HashMap<(GuildId, UserId), Check>>,
}

type Check = (usize, Option<Instant>);

#[derive(Default)]
struct Joins {
    recent: VecDeque<(Instant, UserId)>,
    alarm: Option<Instant>,
}

impl Joins {
    /// Mitglieder, die jetzt bestraft werden, und ob der Alarm neu ist.
    fn add(&mut self, user: UserId, at: Instant, limit: (u32, u32)) -> (Vec<UserId>, bool) {
        let window = Duration::from_secs(limit.1.into());
        self.recent.push_back((at, user));
        while self.recent.front().is_some_and(|(t, _)| at - *t > window) {
            self.recent.pop_front();
        }
        let running = self.alarm.is_some_and(|t| at - t < ALARM);
        let many = self.recent.len() >= limit.0 as usize;
        if many {
            self.alarm = Some(at);
        }
        match (running, many) {
            (true, _) => (vec![user], false),
            (false, true) => (self.recent.iter().map(|(_, u)| *u).collect(), true),
            _ => (vec![], false),
        }
    }
}

pub fn definitions() -> Vec<CreateCommand> {
    vec![
        slash("antiraid", "Schützt vor massenhaften Beitritten")
            .default_member_permissions(Permissions::MANAGE_GUILD)
            .add_option(
                subcommand("on", "Bestraft alle, wenn zu viele auf einmal beitreten")
                    .add_sub_option(number("beitritte", "So viele Beitritte …", 3, 100))
                    .add_sub_option(number("sekunden", "… in so vielen Sekunden", 5, 600))
                    .add_sub_option(choices(text("strafe", "Was passiert", 10), &PUNISHMENTS)),
            )
            .add_option(
                subcommand("age", "Kickt Konten, die zu neu sind").add_sub_option(number(
                    "tage",
                    "Mindestalter des Kontos, 0 schaltet ab",
                    0,
                    365,
                )),
            )
            .add_option(subcommand("show", "Zeigt die Einstellungen"))
            .add_option(subcommand("off", "Schaltet den Schutz ab")),
        slash(
            "verify",
            "Neue Mitglieder müssen sich als Mensch bestätigen",
        )
        .default_member_permissions(Permissions::MANAGE_GUILD)
        .add_option(
            subcommand("setup", "Sendet die Bestätigung in einen Kanal")
                .add_sub_option(channel("Einziger Kanal, den Neue sehen"))
                .add_sub_option(role("Rolle nach der Bestätigung")),
        )
        .add_option(subcommand("off", "Schaltet die Bestätigung ab")),
    ]
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
    }
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    if cmd.data.name == "verify" {
        if sub == "off" {
            store.protection.with(guild, |p| p.verified = None);
            return reply(ctx, cmd, tr("Bestätigung abgeschaltet."), true).await;
        }
        let (Some(channel), Some(role)) =
            (channel_arg(&options, "kanal"), role_arg(&options, "rolle"))
        else {
            return reply(ctx, cmd, tr("Kanal oder Rolle ist ungültig."), true).await;
        };
        cmd.defer_ephemeral(ctx).await?;
        if let Err(text) = check_role(ctx, cmd, guild, role).await {
            return finish(ctx, cmd, text).await;
        }
        if let Err(e) = channel.id.send_message(ctx, panel()).await {
            return finish(ctx, cmd, describe(&e)).await;
        }
        store.protection.with(guild, |p| p.verified = Some(role.id));
        let text = say!(
            "Fertig. Blende die übrigen Kanäle für `@everyone` aus und gib sie für <@&{}> frei."
                | "Done. Hide the other channels from `@everyone` and allow them for <@&{}>.",
            role.id
        );
        return finish(ctx, cmd, text).await;
    }
    let need = match sub {
        "on" => right(str_arg(&options, "strafe")),
        "age" if int_arg(&options, "tage").unwrap_or(0) > 0 => Permissions::KICK_MEMBERS,
        _ => Permissions::empty(),
    };
    if !allowed(cmd, need) {
        return reply(ctx, cmd, &lacking(need), true).await;
    }
    let text = store.protection.with(guild, |p| match sub {
        "on" => {
            let get = |name, default| int_arg(&options, name).unwrap_or(default) as u32;
            p.raid = Some((get("beitritte", 8), get("sekunden", 30)));
            p.punishment = str_arg(&options, "strafe").into();
            tr("🛡️ Raid-Schutz ist aktiv.").to_owned()
        }
        "age" => {
            p.min_age_days = int_arg(&options, "tage").unwrap_or(0) as u32;
            match p.min_age_days {
                0 => tr("Kein Mindestalter mehr.").into(),
                n => say!(
                    "Konten unter {n} Tagen werden gekickt."
                        | "Accounts younger than {n} days get kicked."
                ),
            }
        }
        "off" => {
            p.raid = None;
            p.min_age_days = 0;
            tr("Raid-Schutz abgeschaltet.").into()
        }
        _ => {
            let raid = p.raid.map_or(tr("aus").into(), |(n, s)| {
                say!(
                    "ab {n} Beitritten in {s} Sekunden → {}" | "from {n} joins in {s} seconds → {}",
                    p.punishment
                )
            });
            say!(
                "**Raid-Schutz:** {raid}\n**Mindestalter:** {} Tage"
                    | "**Raid protection:** {raid}\n**Minimum age:** {} days",
                p.min_age_days
            )
        }
    });
    reply(ctx, cmd, text, true).await
}

/// Liefert, ob das Mitglied bleiben darf.
pub async fn on_join(ctx: &Context, bot: &Bot, member: &Member) -> bool {
    if member.user.bot {
        return true;
    }
    let guild = member.guild_id;
    let store = bot.store();
    let p = store.protection.get(guild);
    let created = member.user.created_at().unix_timestamp().max(0) as u64;
    if now().saturating_sub(created) < u64::from(p.min_age_days) * 86_400 {
        let reason = tr("Konto zu neu (automatisch)");
        let kicked = guild.kick_with_reason(ctx, member.user.id, reason).await;
        return kicked.is_err();
    }
    let Some(limit) = p.raid else {
        return true;
    };
    let (targets, new) = lock(&store.watch.joins).entry(guild).or_default().add(
        member.user.id,
        Instant::now(),
        limit,
    );
    if new {
        let body = say!(
            "{} Beitritte in {} Sekunden. Neue Mitglieder bekommen zehn Minuten lang: {}."
                | "{} joins in {} seconds. For ten minutes new members get: {}.",
            limit.0,
            limit.1,
            p.punishment
        );
        let entry = embed(tr("🚨 Raid erkannt"), body).colour(RED);
        logs::write(ctx, bot, guild, "moderation", entry).await;
    }
    for user in &targets {
        if let Err(e) = punish(
            ctx,
            guild,
            *user,
            &p.punishment,
            tr("Raid-Schutz (automatisch)"),
        )
        .await
        {
            tracing::warn!(bot = %bot.id, "Raid-Schutz: {}", describe(&e));
        }
    }
    targets.is_empty()
}

pub async fn punish(
    http: impl AsRef<Http>,
    guild: GuildId,
    user: UserId,
    kind: &str,
    reason: &str,
) -> serenity::Result<()> {
    let http = http.as_ref();
    match kind {
        "ban" => guild.ban_with_reason(http, user, 1, reason).await,
        "kick" => guild.kick_with_reason(http, user, reason).await,
        _ => {
            let until = Timestamp::from_unix_timestamp(now() as i64 + 3600);
            let until = until.unwrap_or_else(|_| Timestamp::now());
            let edit = EditMember::new()
                .disable_communication_until_datetime(until)
                .audit_log_reason(reason);
            guild.edit_member(http, user, edit).await.map(drop)
        }
    }
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let store = bot.store();
    let Some(role) = store.protection.get(guild).verified else {
        return kit::whisper(ctx, c, tr("Die Bestätigung ist abgeschaltet.")).await;
    };
    let key = (guild, c.user.id);
    let choice = c.data.custom_id.strip_prefix("verify:pick:");
    let Some(choice) = choice else {
        let wait = lock(&store.watch.checks)
            .get(&key)
            .and_then(|(_, failed)| *failed)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(20));
        if wait {
            return kit::whisper(ctx, c, tr("Warte 20 Sekunden bis zum nächsten Versuch.")).await;
        }
        let (wanted, order) = {
            let mut rng = rand::rng();
            let mut order: Vec<usize> = (0..ANIMALS.len()).collect();
            order.shuffle(&mut rng);
            (rng.random_range(0..ANIMALS.len()), order)
        };
        {
            let mut checks = lock(&store.watch.checks);
            if checks.len() > 10_000 {
                checks.clear();
            }
            checks.insert(key, (wanted, None));
        }
        let buttons = order.into_iter().map(|i| {
            button(
                format!("verify:pick:{i}"),
                ANIMALS[i].0,
                ButtonStyle::Secondary,
            )
        });
        let message = response(
            say!(
                "Klicke auf **{}**." | "Click **{}**.",
                tr(ANIMALS[wanted].1)
            ),
            true,
        )
        .components(rows(buttons.collect()));
        return c
            .create_response(ctx, CreateInteractionResponse::Message(message))
            .await;
    };
    let right = {
        let mut checks = lock(&store.watch.checks);
        let right = checks
            .get(&key)
            .is_some_and(|(w, failed)| failed.is_none() && choice.parse() == Ok(*w));
        match right {
            true => drop(checks.remove(&key)),
            false => drop(checks.insert(key, (usize::MAX, Some(Instant::now())))),
        }
        right
    };
    let text = if !right {
        tr("Das war falsch. Versuche es in 20 Sekunden noch einmal.").into()
    } else {
        let reason = Some(tr("Bestätigt"));
        match ctx
            .http
            .add_member_role(guild, c.user.id, role, reason)
            .await
        {
            Ok(()) => tr("✅ Willkommen! Du hast jetzt Zugriff.").into(),
            Err(e) => describe(&e),
        }
    };
    kit::replace(ctx, c, response(text, true).components(vec![])).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raid_punishes_the_whole_wave_and_later_joins() {
        let mut joins = Joins::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let user = UserId::new;
        assert_eq!(joins.add(user(1), at(0), (3, 10)), (vec![], false));
        // Der erste Beitritt ist beim dritten schon zu lange her.
        assert_eq!(joins.add(user(2), at(8), (3, 10)), (vec![], false));
        assert_eq!(joins.add(user(3), at(12), (3, 10)), (vec![], false));
        let all = vec![user(2), user(3), user(4)];
        assert_eq!(joins.add(user(4), at(13), (3, 10)), (all, true));
        assert_eq!(joins.add(user(5), at(300), (3, 10)), (vec![user(5)], false));
        assert_eq!(joins.add(user(6), at(2000), (3, 10)), (vec![], false));
    }
}
