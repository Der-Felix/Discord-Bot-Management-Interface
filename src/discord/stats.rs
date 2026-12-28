//! Einladungen, Zählkanäle und Aktivität.

use crate::discord::{tr, within};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, ChannelType, CommandInteraction, Context, CreateChannel, CreateCommand, EditChannel,
    GuildId, Http, Member, PermissionOverwrite, PermissionOverwriteType, Permissions, RoleId,
    UserId,
};

use super::{
    describe, finish,
    kit::{
        self, allowed, berlin, choices, date, embed, now, ranking, text, user, user_arg, Guilds,
    },
    levels, logs,
    privacy::Personal,
    reply,
    settings::Places,
    slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::{lock, Bot};

const DAYS: usize = 30;
pub(super) const COUNTERS: [(&str, &str); 6] = [
    ("Mitglieder", "members"),
    ("Kanäle", "channels"),
    ("Rollen", "roles"),
    ("Boosts", "boosts"),
    ("Im Sprachkanal", "voice"),
    ("Datum", "date"),
];

#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
struct Day {
    messages: u64,
    voice: u64,
    joined: u64,
    left: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    /// Zählkanal und was er zeigt.
    counters: BTreeMap<ChannelId, String>,
    days: BTreeMap<i64, Day>,
    /// Wer wie viele Mitglieder brachte und wie viele davon wieder gingen.
    invited: HashMap<UserId, (u64, u64)>,
    by: HashMap<UserId, UserId>,
}

pub type Data = Guilds<Stats>;

impl Personal for Stats {
    fn about(&self, user: UserId) -> Vec<String> {
        let mut all = vec![];
        if let Some((came, left)) = self.invited.get(&user) {
            all.push(say!(
                "Eingeladene Mitglieder: {came}, davon wieder gegangen: {left}"
                    | "Invited members: {came}, of which left again: {left}"
            ));
        }
        if let Some(by) = self.by.get(&user) {
            all.push(say!(
                "Eingeladen vom Discord-Konto {by}" | "Invited by the Discord account {by}"
            ));
        }
        all
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.invited.remove(&user);
        self.by.retain(|member, by| *member != user && *by != user);
    }

    fn people(&self) -> Vec<UserId> {
        let by = self.by.iter().flat_map(|(a, b)| [*a, *b]);
        self.invited.keys().copied().chain(by).collect()
    }
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    counters: BTreeSet<String>,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let counters = store.stats.with(guild, |s| s.counters.clone());
    Form {
        counters: counters.into_values().collect(),
    }
}

/// Legt fehlende Zählkanäle an und löscht abgewählte.
pub async fn apply(
    store: &Store,
    http: &Http,
    guild: GuildId,
    form: Form,
    places: &Places,
) -> Result<(), String> {
    let known = |kind: &String| COUNTERS.iter().any(|(_, k)| k == kind);
    if !form.counters.iter().all(known) {
        return Err(tr("Diese Zahl gibt es nicht.").into());
    }
    let mut missing = form.counters.clone();
    for (channel, kind) in store.stats.get(guild).counters {
        let exists = places.voice(Some(channel)).is_ok();
        if exists && form.counters.contains(&kind) {
            missing.remove(&kind);
            continue;
        }
        if exists {
            channel.delete(http).await.map_err(|e| describe(&e))?;
        }
        store.stats.with(guild, |s| s.counters.remove(&channel));
    }
    for kind in missing {
        let label = COUNTERS.iter().find(|(_, k)| *k == kind);
        // Die Zahl kennt nur der laufende Bot, er trägt sie in den nächsten Minuten ein.
        let name = format!(
            "{}: …",
            within(store, guild, || label.map_or("", |(label, _)| tr(label)))
        );
        let me = places.me().ok_or("Der Bot ist nicht bekannt.")?;
        let made = add(store, http, guild, me, &kind, name).await;
        made.map_err(|e| describe(&e))?;
    }
    Ok(())
}

type Uses = HashMap<String, (u64, UserId)>;

/// Zuletzt bekannte Nutzungen der Einladungen.
#[derive(Default)]
pub struct Invites(Mutex<HashMap<GuildId, Uses>>);

impl Stats {
    fn today(&mut self) -> &mut Day {
        let now = now();
        let today = (now as i64 + berlin(now)) / 86_400;
        self.days.retain(|d, _| today - d < DAYS as i64);
        self.days.entry(today).or_default()
    }

    fn joined(&mut self, member: UserId, by: Option<UserId>) {
        self.today().joined += 1;
        if let Some(by) = by {
            self.invited.entry(by).or_default().0 += 1;
            self.by.insert(member, by);
        }
    }

    fn left(&mut self, member: UserId) {
        self.today().left += 1;
        if let Some(by) = self.by.remove(&member) {
            self.invited.entry(by).or_default().1 += 1;
        }
    }
}

/// Einladung, die seit dem letzten Stand genau einmal mehr benutzt wurde.
fn used(old: &Uses, new: &Uses) -> Option<UserId> {
    let mut grown = new
        .iter()
        .filter(|(code, (uses, _))| *uses > old.get(*code).map_or(0, |o| o.0));
    let first = grown.next().map(|(_, (_, by))| *by);
    // Zwei Kandidaten: lieber niemandem zuschreiben als dem Falschen.
    first.filter(|_| grown.next().is_none())
}

pub fn definitions() -> Vec<CreateCommand> {
    vec![
        slash("invites", "Zeigt, wer wie viele Mitglieder eingeladen hat")
            .add_option(user("Leer lassen für die Rangliste").required(false)),
        slash("activity", "Zeigt die Aktivität der letzten 30 Tage"),
        slash("counter", "Kanäle, die Zahlen im Namen zeigen")
            .default_member_permissions(Permissions::MANAGE_GUILD)
            .add_option(
                subcommand("add", "Legt einen Zählkanal an")
                    .add_sub_option(choices(text("art", "Was gezählt wird", 20), &COUNTERS)),
            )
            .add_option(subcommand("remove", "Löscht alle Zählkanäle")),
    ]
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    match cmd.data.name.as_str() {
        "invites" => {
            let s = store.stats.get(guild);
            let body = match user_arg(&cmd.data.options(), "mitglied") {
                Some(u) => {
                    let (all, left) = s.invited.get(&u.id).copied().unwrap_or_default();
                    let kept = all.saturating_sub(left);
                    say!("<@{}> hat **{kept}** Mitglieder gebracht ({all} kamen, {left} gingen wieder)." | "<@{}> brought **{kept}** members ({all} came, {left} left again).", u.id)
                }
                None => {
                    let all = s.invited.iter();
                    ranking(
                        all.map(|(u, (a, l))| (*u, a.saturating_sub(*l))).collect(),
                        tr("Einladungen"),
                    )
                }
            };
            kit::show(ctx, cmd, embed(tr("📨 Einladungen"), body), false).await
        }
        "activity" => {
            let days = store.stats.with(guild, |s| {
                s.today();
                s.days.clone()
            });
            kit::show(ctx, cmd, embed(tr("📈 Aktivität"), report(&days)), false).await
        }
        _ => counter(ctx, bot, cmd, guild).await,
    }
}

fn report(days: &BTreeMap<i64, Day>) -> String {
    let sum = |f: fn(&Day) -> u64| days.values().map(f).sum::<u64>();
    let top = days.values().map(|d| d.messages).max().unwrap_or(0).max(1);
    let lines = days.iter().rev().take(14).rev().map(|(d, day)| {
        let (dd, mm, _) = date(*d);
        let width = (day.messages * 16 / top) as usize;
        format!(
            "{dd:02}.{mm:02}. {:<16} {}",
            "█".repeat(width),
            day.messages
        )
    });
    say!(
        "**{}** Nachrichten · **{}** Stunden Sprache · **+{}** / **−{}** Mitglieder\n```\n{}\n```"
            | "**{}** messages · **{}** hours of voice · **+{}** / **−{}** members\n```\n{}\n```",
        sum(|d| d.messages),
        sum(|d| d.voice) / 60,
        sum(|d| d.joined),
        sum(|d| d.left),
        lines.collect::<Vec<_>>().join("\n")
    )
}

fn label(ctx: &Context, guild: GuildId, kind: &str) -> Option<String> {
    let g = ctx.cache.guild(guild)?;
    Some(match kind {
        "members" => say!("👥 Mitglieder: {}" | "👥 Members: {}", g.member_count),
        "channels" => say!("💬 Kanäle: {}" | "💬 Channels: {}", g.channels.len()),
        "roles" => say!("🎭 Rollen: {}" | "🎭 Roles: {}", g.roles.len()),
        "boosts" => say!(
            "🚀 Boosts: {}" | "🚀 Boosts: {}",
            g.premium_subscription_count.unwrap_or(0)
        ),
        "voice" => {
            let here = g.voice_states.values().filter(|v| v.channel_id.is_some());
            say!("🔊 Im Sprachkanal: {}" | "🔊 In voice: {}", here.count())
        }
        _ => {
            let now = now();
            let (d, m, y) = date((now as i64 + berlin(now)) / 86_400);
            format!("📅 {d:02}.{m:02}.{y}")
        }
    })
}

async fn counter(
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
    if sub == "remove" {
        let all = store.stats.with(guild, |s| std::mem::take(&mut s.counters));
        for channel in all.keys() {
            crate::journal::tell("stats", "Zählkanal löschen", channel.delete(ctx).await);
        }
        return finish(
            ctx,
            cmd,
            say!(
                "{} Zählkanäle gelöscht." | "{} counter channels deleted.",
                all.len()
            ),
        )
        .await;
    }
    let kind = str_arg(&options, "art");
    let name = label(ctx, guild, kind).unwrap_or_else(|| "…".into());
    let me = ctx.cache.current_user().id;
    let text = match add(&store, &ctx.http, guild, me, kind, name).await {
        Ok(()) => tr("Zählkanal angelegt. Er wird alle zehn Minuten aktualisiert.").into(),
        Err(e) => describe(&e),
    };
    finish(ctx, cmd, text).await
}

async fn add(
    store: &Store,
    http: &Http,
    guild: GuildId,
    me: UserId,
    kind: &str,
    name: String,
) -> serenity::Result<()> {
    // Sichtbar für alle, aber niemand kann beitreten.
    let access = PermissionOverwrite {
        allow: Permissions::VIEW_CHANNEL,
        deny: Permissions::CONNECT,
        kind: PermissionOverwriteType::Role(RoleId::new(guild.get())),
    };
    let own = PermissionOverwrite {
        allow: Permissions::CONNECT | Permissions::MANAGE_CHANNELS | Permissions::VIEW_CHANNEL,
        deny: Permissions::empty(),
        kind: PermissionOverwriteType::Member(me),
    };
    let new = CreateChannel::new(name)
        .kind(ChannelType::Voice)
        .position(0)
        .permissions([access, own]);
    let channel = guild.create_channel(http, new).await?.id;
    store
        .stats
        .with(guild, |s| s.counters.insert(channel, kind.into()));
    Ok(())
}

/// Discord erlaubt nur zwei Umbenennungen in zehn Minuten.
pub async fn on_ten_minutes(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    for guild in store.stats.ids() {
        for (channel, kind) in store.stats.get(guild).counters {
            let Some(name) = within(&store, guild, || label(ctx, guild, &kind)) else {
                continue;
            };
            let old = ctx
                .cache
                .guild(guild)
                .and_then(|g| g.channels.get(&channel).map(|c| c.name.clone()));
            if old.as_ref() != Some(&name) {
                crate::journal::tell(
                    "stats",
                    "Zählkanal umbenennen",
                    channel.edit(ctx, EditChannel::new().name(name)).await,
                );
            }
        }
    }
}

pub fn on_minute(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    for guild in ctx.cache.guilds() {
        let count = levels::talking(ctx, guild).len() as u64;
        if count > 0 {
            store.stats.with(guild, |s| s.today().voice += count);
        }
    }
}

pub fn on_message(bot: &Bot, guild: GuildId) {
    bot.store().stats.with(guild, |s| s.today().messages += 1);
}

pub fn on_channel_delete(bot: &Bot, guild: GuildId, channel: ChannelId) {
    bot.store()
        .stats
        .with(guild, |s| s.counters.remove(&channel));
}

async fn load(ctx: &Context, guild: GuildId) -> Option<Uses> {
    let all = guild.invites(ctx).await.ok()?;
    let all = all.into_iter();
    Some(
        all.filter_map(|i| Some((i.code, (i.uses, i.inviter?.id))))
            .collect(),
    )
}

/// Merkt sich den Stand der Einladungen, beim Start und nach jeder Änderung.
pub async fn remember(ctx: &Context, bot: &Bot, guild: GuildId) {
    if let Some(new) = load(ctx, guild).await {
        lock(&bot.store().invites.0).insert(guild, new);
    }
}

pub async fn on_join(ctx: &Context, bot: &Bot, member: &Member) {
    let guild = member.guild_id;
    let store = bot.store();
    let new = load(ctx, guild).await;
    let by = new.and_then(|new| {
        let old = lock(&store.invites.0).insert(guild, new.clone());
        used(&old?, &new)
    });
    store.stats.with(guild, |s| s.joined(member.user.id, by));
    if let Some(by) = by {
        let body = say!(
            "<@{}> kam über eine Einladung von <@{by}>."
                | "<@{}> came through an invite from <@{by}>.",
            member.user.id
        );
        logs::write(ctx, bot, guild, "members", embed(tr("📨 Einladung"), body)).await;
    }
}

pub fn on_leave(bot: &Bot, guild: GuildId, user: UserId) {
    bot.store().stats.with(guild, |s| s.left(user));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invites_are_only_credited_when_clear() {
        let u = UserId::new;
        let uses = |all: &[(&str, u64, u64)]| -> Uses {
            all.iter()
                .map(|(c, n, by)| (c.to_string(), (*n, u(*by))))
                .collect()
        };
        let old = uses(&[("a", 1, 1), ("b", 5, 2)]);
        assert_eq!(used(&old, &uses(&[("a", 2, 1), ("b", 5, 2)])), Some(u(1)));
        assert_eq!(
            used(&old, &uses(&[("a", 1, 1), ("b", 5, 2), ("c", 1, 3)])),
            Some(u(3))
        );
        assert_eq!(used(&old, &uses(&[("a", 2, 1), ("b", 6, 2)])), None);
        assert_eq!(used(&old, &old), None);

        let mut s = Stats::default();
        s.joined(u(9), Some(u(1)));
        s.joined(u(8), None);
        s.left(u(9));
        s.left(u(9));
        assert_eq!(s.invited[&u(1)], (1, 1));
        assert_eq!((s.today().joined, s.today().left), (2, 2));
    }

    #[test]
    fn report_fits_into_an_embed() {
        let day = Day {
            messages: u64::MAX / 1000,
            ..Day::default()
        };
        let days = (0..30).map(|d| (d, day.clone())).collect();
        assert!(report(&days).chars().count() < 4000);
        assert!(report(&BTreeMap::new()).contains("**0** Nachrichten"));
    }
}
