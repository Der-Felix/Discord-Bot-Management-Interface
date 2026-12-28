//! Protokoll über Nachrichten, Mitglieder, Moderation, Sprache und Serveränderungen.

use crate::discord::tr;
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serenity::all::{
    audit_log::{Action, ChannelAction, MemberAction, RoleAction},
    AuditLogEntry, ChannelId, CommandInteraction, Context, CreateCommand, CreateEmbed, GuildId,
    Http, Member, Message, MessageId, Permissions, Timestamp, User, VoiceState,
};

use super::{
    kit::{
        self, allowed, bool_arg, channel, channel_arg, choices, embed, Guilds, BLUE, GREEN, RED,
        YELLOW,
    },
    option, reply,
    settings::Places,
    shorten, slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

const KINDS: [(&str, &str); 5] = [
    ("Nachrichten", "messages"),
    ("Beitritte und Austritte", "members"),
    ("Moderation", "moderation"),
    ("Sprachkanäle", "voice"),
    ("Kanäle und Rollen", "server"),
];

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Logs {
    channel: Option<ChannelId>,
    off: BTreeSet<String>,
}

pub type Data = Guilds<Logs>;

pub fn definition() -> CreateCommand {
    slash("logs", "Protokolliert, was auf dem Server passiert")
        .default_member_permissions(Permissions::MANAGE_GUILD)
        .add_option(
            subcommand("channel", "Legt den Protokollkanal fest")
                .add_sub_option(channel("Nur für das Team sichtbarer Kanal")),
        )
        .add_option(
            subcommand("events", "Schaltet eine Art von Einträgen ein oder aus")
                .add_sub_option(choices(kit::text("art", "Was", 20), &KINDS))
                .add_sub_option(option(
                    serenity::all::CommandOptionType::Boolean,
                    "an",
                    "Protokollieren?",
                )),
        )
        .add_option(subcommand("show", "Zeigt die Einstellungen"))
        .add_option(subcommand("off", "Schaltet das Protokoll ab"))
}

pub fn apply(store: &Store, guild: GuildId, form: Logs, places: &Places) -> Result<(), String> {
    places.channel(form.channel)?;
    if !form.off.iter().all(|k| KINDS.iter().any(|(_, x)| x == k)) {
        return Err(tr("Diese Art von Einträgen gibt es nicht.").into());
    }
    store.logs.with(guild, |l| *l = form);
    Ok(())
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
    let text = store.logs.with(guild, |l| match sub {
        "channel" => {
            l.channel = channel_arg(&options, "kanal").map(|c| c.id);
            tr("Protokoll eingerichtet. Für Moderation brauche ich „Audit-Log einsehen“.")
                .to_owned()
        }
        "events" => {
            let kind = str_arg(&options, "art").to_owned();
            match bool_arg(&options, "an") {
                Some(true) => l.off.remove(&kind),
                _ => l.off.insert(kind),
            };
            tr("Gespeichert.").into()
        }
        "off" => {
            l.channel = None;
            tr("Protokoll abgeschaltet.").into()
        }
        _ => {
            let channel = l.channel.map_or(tr("aus").into(), |c| format!("<#{c}>"));
            let lines = KINDS.map(|(label, k)| {
                let mark = if l.off.contains(k) { "❌" } else { "✅" };
                format!("{mark} {}", tr(label))
            });
            say!(
                "**Kanal:** {channel}\n{}" | "**Channel:** {channel}\n{}",
                lines.join("\n")
            )
        }
    });
    reply(ctx, cmd, text, true).await
}

pub async fn write(
    http: impl AsRef<Http>,
    bot: &Bot,
    guild: GuildId,
    kind: &str,
    entry: CreateEmbed,
) {
    if !bot.has("logs") {
        return;
    }
    let logs = bot.store().logs.get(guild);
    if let Some(channel) = logs.channel.filter(|_| !logs.off.contains(kind)) {
        let entry = entry.timestamp(Timestamp::now());
        if !kit::send(http, channel, entry).await {
            tracing::debug!(bot = %bot.id, "Protokollkanal nicht erreichbar");
        }
    }
}

pub async fn deleted(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    channel: ChannelId,
    ids: &[MessageId],
) {
    if bot.store().logs.get(guild).channel == Some(channel) {
        return;
    }
    let body = match ids {
        [id] => {
            let old = ctx
                .cache
                .message(channel, *id)
                .map(|m| (m.author.clone(), m.content.clone()));
            match old {
                Some((author, _)) if author.bot => return,
                Some((author, text)) => {
                    say!(
                        "Von <@{}> in <#{channel}>\n{}" | "By <@{}> in <#{channel}>\n{}",
                        author.id,
                        quote(&text)
                    )
                }
                None => say!(
                    "Ältere Nachricht in <#{channel}>, Inhalt nicht bekannt."
                        | "Older message in <#{channel}>, content unknown."
                ),
            }
        }
        ids => say!(
            "{} Nachrichten in <#{channel}>" | "{} messages in <#{channel}>",
            ids.len()
        ),
    };
    let entry = embed(tr("🗑️ Nachricht gelöscht"), body).colour(RED);
    write(ctx, bot, guild, "messages", entry).await;
}

fn quote(text: &str) -> String {
    match text.trim() {
        "" => tr("(ohne Text)").into(),
        t => shorten(t, 1500),
    }
}

pub async fn edited(ctx: &Context, bot: &Bot, old: Option<Message>, new: &Message) {
    let (Some(guild), Some(old)) = (new.guild_id, old) else {
        return;
    };
    // Auch eine nachgeladene Linkvorschau meldet Discord als Änderung.
    if new.author.bot || old.content == new.content {
        return;
    }
    let body = say!(
        "Von <@{}> in <#{}> · [Zur Nachricht]({})\n**Vorher:** {}\n**Jetzt:** {}"
            | "By <@{}> in <#{}> · [Go to message]({})\n**Before:** {}\n**Now:** {}",
        new.author.id,
        new.channel_id,
        new.link(),
        quote(&old.content),
        quote(&new.content)
    );
    let entry = embed(tr("✏️ Nachricht bearbeitet"), body).colour(YELLOW);
    write(ctx, bot, guild, "messages", entry).await;
}

pub async fn joined(ctx: &Context, bot: &Bot, member: &Member) {
    let created = member.user.created_at().unix_timestamp();
    let body = say!(
        "<@{}> ({})\nKonto erstellt <t:{created}:R>"
            | "<@{}> ({})\nAccount created <t:{created}:R>",
        member.user.id,
        member.user.tag()
    );
    let entry = embed(tr("📥 Beigetreten"), body).colour(GREEN);
    write(ctx, bot, member.guild_id, "members", entry).await;
}

pub async fn left(ctx: &Context, bot: &Bot, guild: GuildId, user: &User) {
    let body = format!("<@{}> ({})", user.id, user.tag());
    let entry = embed(tr("📤 Verlassen"), body).colour(RED);
    write(ctx, bot, guild, "members", entry).await;
}

pub async fn voice(ctx: &Context, bot: &Bot, old: Option<&VoiceState>, new: &VoiceState) {
    let Some(guild) = new.guild_id else {
        return;
    };
    let before = old.and_then(|o| o.channel_id);
    let body = match (before, new.channel_id) {
        (a, b) if a == b => return,
        (None, Some(c)) => say!("<@{}> kam in <#{c}>" | "<@{}> joined <#{c}>", new.user_id),
        (Some(c), None) => say!("<@{}> verließ <#{c}>" | "<@{}> left <#{c}>", new.user_id),
        (Some(a), Some(b)) => say!(
            "<@{}> wechselte von <#{a}> zu <#{b}>" | "<@{}> moved from <#{a}> to <#{b}>",
            new.user_id
        ),
        (None, None) => return,
    };
    write(ctx, bot, guild, "voice", embed(tr("🔊 Sprachkanal"), body)).await;
}

/// Überschrift und Art eines Audit-Log-Eintrags; `None` = nicht protokollieren.
fn title(action: Action) -> Option<(&'static str, &'static str, u32)> {
    Some(match action {
        Action::Member(MemberAction::Kick) => (tr("👢 Gekickt"), "moderation", RED),
        Action::Member(MemberAction::BanAdd) => (tr("🔨 Gebannt"), "moderation", RED),
        Action::Member(MemberAction::BanRemove) => (tr("🕊️ Entbannt"), "moderation", GREEN),
        Action::Member(MemberAction::Update) => (tr("🛠️ Mitglied geändert"), "moderation", YELLOW),
        Action::Member(MemberAction::RoleUpdate) => {
            (tr("🎭 Rollen geändert"), "moderation", YELLOW)
        }
        Action::Channel(ChannelAction::Create) => (tr("➕ Kanal erstellt"), "server", GREEN),
        Action::Channel(ChannelAction::Delete) => (tr("➖ Kanal gelöscht"), "server", RED),
        Action::Channel(ChannelAction::Update) => (tr("🛠️ Kanal geändert"), "server", YELLOW),
        Action::Role(RoleAction::Create) => (tr("➕ Rolle erstellt"), "server", GREEN),
        Action::Role(RoleAction::Delete) => (tr("➖ Rolle gelöscht"), "server", RED),
        Action::Role(RoleAction::Update) => (tr("🛠️ Rolle geändert"), "server", YELLOW),
        Action::GuildUpdate => (tr("🛠️ Server geändert"), "server", BLUE),
        _ => return None,
    })
}

pub async fn audit(ctx: &Context, bot: &Bot, guild: GuildId, entry: &AuditLogEntry) {
    let Some((title, kind, colour)) = title(entry.action) else {
        return;
    };
    let target = entry.target_id.map(|t| t.get()).unwrap_or_default();
    let target = match entry.action {
        Action::Member(_) => format!("<@{target}> "),
        Action::Channel(ChannelAction::Delete) | Action::Role(RoleAction::Delete) => {
            format!("ID {target} ")
        }
        Action::Channel(_) => format!("<#{target}> "),
        Action::Role(_) => format!("<@&{target}> "),
        _ => String::new(),
    };
    let mut body = say!("{target}durch <@{}>" | "{target}by <@{}>", entry.user_id);
    if let Some(reason) = entry.reason.as_deref().filter(|r| !r.is_empty()) {
        body.push_str(&say!(
            "\n**Grund:** {}" | "\n**Reason:** {}",
            shorten(reason, 500)
        ));
    }
    write(ctx, bot, guild, kind, embed(title, body).colour(colour)).await;
}
