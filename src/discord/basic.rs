//! Hilfe, Ping, Infos, Wuerfel und Regeln.

use crate::discord::tr;
use std::time::{SystemTime, UNIX_EPOCH};

use rand::Rng;
use serenity::all::{
    CommandInteraction, CommandOptionType, Context, CreateCommand, CreateEmbed,
    CreateInteractionResponse, CreateInteractionResponseMessage, GuildId, ResolvedValue,
};

use super::{int_arg, menu, option, reply, slash};
use crate::manager::Bot;

const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;

pub fn commands(bot: &Bot) -> Vec<CreateCommand> {
    let mut all = vec![menu::help_definition(bot)];
    if bot.has("ping") {
        all.extend([
            slash("ping", "Prüft, ob der Bot erreichbar ist"),
            slash("serverinfo", "Zeigt Informationen über diesen Server"),
            slash("userinfo", "Zeigt Informationen über ein Mitglied").add_option(
                option(CommandOptionType::User, "mitglied", "Standard: du selbst").required(false),
            ),
            slash("roll", "Würfelt eine Zufallszahl").add_option(
                option(
                    CommandOptionType::Integer,
                    "seiten",
                    "Anzahl der Seiten (Standard: 6)",
                )
                .required(false)
                .min_int_value(2)
                .max_int_value(1_000_000),
            ),
        ]);
    }
    if bot.has("rules") {
        all.push(slash("rules", "Zeigt die Serverregeln"));
    }
    all
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    match cmd.data.name.as_str() {
        "help" => menu::help(ctx, bot, cmd).await,
        "ping" => {
            // Die Interaktions-ID enthaelt den Zeitpunkt, an dem Discord sie erzeugt hat.
            let created = (cmd.id.get() >> 22) + DISCORD_EPOCH_MS;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            let delay = now.saturating_sub(created);
            reply(
                ctx,
                cmd,
                say!("🏓 Pong! ({delay} ms)" | "🏓 Pong! ({delay} ms)"),
                false,
            )
            .await
        }
        "roll" => {
            let sides = int_arg(&cmd.data.options(), "seiten").unwrap_or(6).max(2);
            let n = rand::rng().random_range(1..=sides);
            reply(ctx, cmd, format!("🎲 {n} (1–{sides})"), false).await
        }
        "serverinfo" => {
            let created = format!("<t:{}:D>", guild.created_at().unix_timestamp());
            let info = ctx.cache.guild(guild).map(|g| {
                CreateEmbed::new()
                    .title(g.name.clone())
                    .field(tr("Mitglieder"), g.member_count.to_string(), true)
                    .field(tr("Kanäle"), g.channels.len().to_string(), true)
                    .field(tr("Rollen"), g.roles.len().to_string(), true)
                    .field(tr("Inhaber"), format!("<@{}>", g.owner_id), true)
                    .field(tr("Erstellt"), created, true)
            });
            match info {
                Some(e) => embed(ctx, cmd, e).await,
                None => reply(ctx, cmd, tr("Serverdaten sind noch nicht geladen."), true).await,
            }
        }
        "userinfo" => {
            let options = cmd.data.options();
            let picked = options.iter().find_map(|o| match o.value {
                ResolvedValue::User(u, m) => Some((u, m.and_then(|m| m.joined_at))),
                _ => None,
            });
            let own = || (&cmd.user, cmd.member.as_ref().and_then(|m| m.joined_at));
            let (user, joined) = picked.unwrap_or_else(own);
            let created = format!("<t:{}:D>", user.created_at().unix_timestamp());
            let mut e = CreateEmbed::new()
                .title(user.tag())
                .thumbnail(user.face())
                .field("ID", user.id.to_string(), true)
                .field(tr("Konto erstellt"), created, true);
            if let Some(j) = joined {
                e = e.field(
                    tr("Beigetreten"),
                    format!("<t:{}:D>", j.unix_timestamp()),
                    true,
                );
            }
            embed(ctx, cmd, e).await
        }
        "rules" => match rules(bot) {
            Some(e) => embed(ctx, cmd, e).await,
            None => reply(ctx, cmd, tr("Es sind noch keine Regeln hinterlegt."), true).await,
        },
        _ => reply(ctx, cmd, tr("Unbekannter Befehl."), true).await,
    }
}

pub(super) fn rules(bot: &Bot) -> Option<CreateEmbed> {
    let config = bot.config();
    let shown = CreateEmbed::new().title(tr("📜 Regeln"));
    (!config.rules.is_empty()).then(|| shown.description(&config.rules))
}

async fn embed(ctx: &Context, cmd: &CommandInteraction, e: CreateEmbed) -> serenity::Result<()> {
    let message = CreateInteractionResponseMessage::new().embed(e);
    cmd.create_response(ctx, CreateInteractionResponse::Message(message))
        .await
}

/// Modul, Befehle für alle und Befehle für das Team.
const HELP: [(&str, &str, &str); 35] = [
    ("ping", "`/ping` – Erreichbarkeit\n`/serverinfo`, `/userinfo` – Informationen\n`/roll` – Würfel", ""),
    ("rules", "`/rules` – Serverregeln", ""),
    ("giveaway", "", "`/giveaway start|end|reroll|list` – Gewinnspiele"),
    ("reaction", "", "`/reactionrole add|remove|list` – Rollen per Reaktion\n`/rolepanel` – Rollen zum Anklicken"),
    ("music", "`/upload`, `/play`, `/pause`, `/resume`, `/skip`, `/stop`, `/queue` – Musik\n`/nowplaying`, `/loop`, `/shuffle`, `/seek`, `/remove` – Steuerung\n`/autoplay`, `/lyrics` – weiterspielen, Songtext\n`/volume` – Lautstärke, Bass, Höhen und Effekte\n`/playlist` – Playlists, Favoriten und zuletzt gespielte Titel\n`/sound play|list|intro` – Soundboard", "`/manage sound add|remove` – Sounds mit eigenen Befehlen\n`/stay` – im Kanal bleiben\n`/dj` – wer die Musik steuern darf"),
    ("moderation", "", "`/timeout`, `/untimeout`, `/kick`, `/ban`, `/unban`, `/warn` – Mitglieder verwalten\n`/clear`, `/slowmode`, `/lock`, `/unlock`, `/nick` – Kanäle und Namen"),
    ("poll", "`/poll` – Umfragen", ""),
    ("welcome", "", "`/welcome` – Begrüßung, Bild, Rolle und Abschied"),
    ("automod", "", "`/automod` – automatische Filter"),
    ("logs", "", "`/logs` – Serverprotokoll"),
    ("protection", "", "`/antiraid`, `/verify` – Schutz vor Raids und Bots"),
    ("tickets", "`/ticket` – Support-Tickets", "`/manage ticket setup` – Schaltfläche für Tickets senden"),
    ("custom", "", "`/command`, `/autoreply` – eigene Befehle und Antworten\n`/embed`, `/schedule`, `/sticky` – gestaltete, geplante und feste Nachrichten"),
    ("applications", "`/apply` – für das Team bewerben", ""),
    ("modmail", "", "`/modmail` – private Nachrichten an das Team beantworten"),
    ("backup", "", "`/backup` – Rollen und Kanäle sichern"),
    ("levels", "`/rank`, `/leaderboard` – Level und Rangliste", "`/level` – Levelsystem einstellen"),
    ("community", "`/birthday`, `/suggestion`, `/remind`, `/afk` – Gemeinschaft", "`/starboard` – beliebte Nachrichten sammeln\n`/manage birthday|suggestion channel` – Kanäle dafür"),
    ("stats", "`/invites`, `/activity` – Einladungen und Aktivität", "`/counter` – Kanäle, die Zahlen zeigen"),
    ("events", "`/events` – nächste Termine", "`/event create|cancel` – Termine anlegen und absagen"),
    ("voice", "`/room`, `/tts`, `/record` – eigene Räume, Vorlesen, Aufnahme", "`/manage room setup|off` – eigene Räume einrichten\n`/manage tts channel|language` – Vorlesen einstellen"),
    ("economy", "`/money`, `/shop`, `/casino` – Spielgeld", "`/manage money set|unit` – Guthaben und Währung\n`/manage shop add|remove` – Angebote"),
    ("games", "`/game`, `/meme` – Spiele, Quiz und Memes", "`/counting` – Zählkanal"),
    ("cards", "`/cards` – Karten sammeln und tauschen", ""),
    ("feeds", "", "`/feed` – Neues von Twitch, YouTube, Reddit und RSS"),
    ("translate", "`/translate` oder Rechtsklick auf eine Nachricht – Übersetzer", ""),
    ("ai", "`/ai ask` oder den Bot erwähnen – Chat mit Claude", "`/manage ai channel|persona|model|limit` – KI-Chat einstellen"),
    ("adventure", "`/adventure` – Rollenspiel mit eigener Figur", ""),
    ("pets", "`/pet` – eigene Haustiere", ""),
    ("fishing", "`/fishing` – angeln und sammeln", ""),
    ("channels", "", "`/autochannel set|off|list` – Kanäle, die sich selbst pflegen"),
    ("temproles", "", "`/temprole add|end|list|join` – Rollen auf Zeit"),
    ("daily", "", "`/question` – jeden Tag eine Frage"),
    ("confess", "`/confess` – anonym schreiben", "`/manage confess setup|off|block|unblock` – anonyme Beiträge"),
    ("bump", "`/bumps` – wer am meisten gebumpt hat", "`/manage bumps setup|off` – Erinnerung ans Bumpen"),
];

/// Befehle der aktiven unter den genannten Modulen, die des Teams nur mit `team`.
pub(super) fn help(bot: &Bot, modules: &[&str], team: bool) -> String {
    let active = || {
        HELP.iter()
            .filter(|(m, ..)| modules.contains(m) && bot.has(m))
    };
    let join = |lines: Vec<&str>| {
        let lines: Vec<_> = lines.into_iter().filter(|l| !l.is_empty()).collect();
        lines.join("\n")
    };
    let mut text = join(active().map(|(_, all, _)| tr(all)).collect());
    let own = join(active().map(|(.., own)| tr(own)).collect());
    if team && !own.is_empty() {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(tr("**Nur für das Team**\n"));
        text.push_str(&own);
    }
    text
}
