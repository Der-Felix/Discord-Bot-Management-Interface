//! Eigene Befehle, automatische Antworten, Embed-Baukasten und geplante Nachrichten.

use crate::discord::tr;
use std::collections::{BTreeMap, HashSet};

use rand::seq::IndexedRandom;
use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, CommandInteraction, CommandOptionType, Context, CreateActionRow,
    CreateAllowedMentions, CreateCommand, CreateEmbed, CreateInputText, CreateInteractionResponse,
    CreateModal, EditMessage, GuildId, InputTextStyle, Message, MessageId, ModalInteraction,
    Permissions, UserId,
};

use super::{
    describe, finish, int_arg,
    kit::{
        self, allowed, bool_arg, channel, channel_arg, inputs, moment, now, number, seconds, text,
        whisper_modal, Guilds, BLUE,
    },
    option, reply, reserved,
    settings::{length, Places},
    shorten, slash, sticky, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

const MAX_COMMANDS: usize = 50;
const MAX_REPLIES: usize = 100;
const MAX_PLANNED: usize = 50;
/// Kürzere Abstände wären Spam.
const MIN_INTERVAL: u64 = 600;

#[derive(Clone, Serialize, Deserialize)]
struct Planned {
    id: u32,
    channel: ChannelId,
    text: String,
    at: u64,
    /// `Some` = danach immer wieder in diesem Abstand.
    every: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Answer {
    text: String,
    /// Nur wenn die ganze Nachricht dem Auslöser entspricht.
    exact: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Custom {
    commands: BTreeMap<String, String>,
    replies: BTreeMap<String, Answer>,
    planned: Vec<Planned>,
    next: u32,
}

pub type Data = Guilds<Custom>;

#[derive(Serialize, Deserialize)]
struct CommandLine {
    name: String,
    text: String,
}

#[derive(Serialize, Deserialize)]
struct ReplyLine {
    word: String,
    text: String,
    exact: bool,
}

#[derive(Serialize, Deserialize)]
struct PlannedLine {
    /// Fehlt bei einer neuen Nachricht.
    id: Option<u32>,
    channel: ChannelId,
    text: String,
    at: u64,
    every: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct StickyLine {
    channel: ChannelId,
    text: String,
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    commands: Vec<CommandLine>,
    replies: Vec<ReplyLine>,
    planned: Vec<PlannedLine>,
    sticky: Vec<StickyLine>,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let own = store.custom.get(guild);
    let commands = own.commands.into_iter();
    let replies = own.replies.into_iter();
    let planned = own.planned.into_iter().map(|p| PlannedLine {
        id: Some(p.id),
        channel: p.channel,
        text: p.text,
        at: p.at,
        every: p.every,
    });
    Form {
        commands: commands
            .map(|(name, text)| CommandLine { name, text })
            .collect(),
        replies: replies
            .map(|(word, Answer { text, exact })| ReplyLine { word, text, exact })
            .collect(),
        planned: planned.collect(),
        sticky: sticky::texts(&store.sticky.get(guild))
            .map(|(channel, text)| StickyLine { channel, text })
            .collect(),
    }
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    let filled = |text: &str| match text.trim().is_empty() {
        true => Err(tr("Es fehlt noch ein Text.").into()),
        false => length(text, 2000),
    };
    if form.commands.len() > MAX_COMMANDS {
        return Err(format!(
            "Höchstens {MAX_COMMANDS} eigene Befehle je Server."
        ));
    }
    let mut commands = BTreeMap::new();
    for CommandLine { name, text } in form.commands {
        let name = name.trim().trim_start_matches('/').to_lowercase();
        check_name(&name)?;
        if places.sounds.contains(&name) {
            return Err(format!("`/{name}` ist schon ein Sound."));
        }
        filled(&text)?;
        if commands.insert(name.clone(), text).is_some() {
            return Err(format!("`/{name}` steht zweimal in der Liste."));
        }
    }
    if form.replies.len() > MAX_REPLIES {
        return Err(format!("Höchstens {MAX_REPLIES} Antworten je Server."));
    }
    let mut replies = BTreeMap::new();
    for ReplyLine { word, text, exact } in form.replies {
        let word = word.trim().to_lowercase();
        if word.is_empty() {
            return Err("Der Auslöser fehlt.".into());
        }
        length(&word, 100)?;
        filled(&text)?;
        if replies
            .insert(word.clone(), Answer { text, exact })
            .is_some()
        {
            return Err(format!("„{word}“ steht zweimal in der Liste."));
        }
    }
    if form.planned.len() > MAX_PLANNED {
        return Err(format!("Höchstens {MAX_PLANNED} geplante Nachrichten."));
    }
    let now = now();
    for line in &form.planned {
        places.channel(Some(line.channel))?;
        filled(&line.text)?;
        if line.every.is_some_and(|every| every < MIN_INTERVAL) {
            return Err("Der Abstand muss mindestens zehn Minuten sein.".into());
        }
        // Was sich wiederholt, war vielleicht gerade eben erst dran.
        if line.at <= now && line.every.is_none() || !in_reach(line.at, now) {
            return Err("Die Zeit einer geplanten Nachricht liegt nicht in der Zukunft.".into());
        }
    }
    if form.sticky.len() > sticky::MAX {
        return Err(format!(
            "Höchstens {} feste Nachrichten je Server.",
            sticky::MAX
        ));
    }
    let mut lasting = BTreeMap::new();
    for StickyLine { channel, text } in form.sticky {
        places.channel(Some(channel))?;
        filled(&text)?;
        if lasting.insert(channel, text).is_some() {
            return Err("Jeder Kanal hat nur eine feste Nachricht.".into());
        }
    }
    store
        .sticky
        .with(guild, |all| sticky::replace(all, lasting));
    store.custom.with(guild, |c| {
        let mut known: HashSet<u32> = c.planned.iter().map(|p| p.id).collect();
        let planned = form.planned.into_iter().map(|line| {
            let id = line.id.filter(|id| known.remove(id));
            let id = id.unwrap_or_else(|| {
                c.next += 1;
                c.next
            });
            let mut plan = Planned {
                id,
                channel: line.channel,
                text: line.text,
                at: line.at,
                every: line.every,
            };
            plan.skip_missed(now);
            plan
        });
        let planned = planned.collect();
        c.planned = planned;
        c.commands = commands;
        c.replies = replies;
    });
    Ok(())
}

/// Weiter als fünf Jahre plant niemand, dahinter steckt ein Tippfehler.
fn in_reach(at: u64, now: u64) -> bool {
    at < now + 5 * 366 * 86_400
}

impl Planned {
    /// Bei einer Wiederholung der nächste Termin nach `now`.
    fn skip_missed(&mut self, now: u64) {
        if let Some(every) = self.every.filter(|_| self.at <= now) {
            self.at += (now - self.at) / every * every + every;
        }
    }
}

impl Custom {
    fn answer(&self, message: &str) -> Option<&str> {
        let message = message.trim().to_lowercase();
        let hit = |trigger: &str, exact: bool| match exact {
            true => message == trigger,
            false => contains_word(&message, trigger),
        };
        let mut all = self.replies.iter();
        all.find(|(t, a)| hit(t, a.exact))
            .map(|(_, a)| a.text.as_str())
    }

    /// Fällige Nachrichten. Verpasste Termine werden einmal nachgeholt, nicht mehrfach.
    fn due(&mut self, now: u64) -> Vec<(ChannelId, String)> {
        let mut out = vec![];
        self.planned.retain_mut(|p| {
            if p.at > now {
                return true;
            }
            out.push((p.channel, p.text.clone()));
            p.skip_missed(now);
            p.every.is_some()
        });
        out
    }
}

/// `trigger` als ganzes Wort, damit „hi“ nicht in „Chip“ anschlägt.
fn contains_word(text: &str, trigger: &str) -> bool {
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    text.match_indices(trigger).any(|(i, _)| {
        edge(text[..i].chars().next_back()) && edge(text[i + trigger.len()..].chars().next())
    })
}

pub fn definitions() -> Vec<CreateCommand> {
    let manage = |c: CreateCommand| c.default_member_permissions(Permissions::MANAGE_GUILD);
    vec![
        manage(slash("command", "Eigene Befehle für diesen Server"))
            .add_option(
                subcommand("add", "Legt einen Befehl an oder ändert ihn")
                    .add_sub_option(text("name", "Kleinbuchstaben, Ziffern, - und _", 32))
                    .add_sub_option(text(
                        "antwort",
                        "Platzhalter: {user}, {server}, {text}, {zufall:a|b|c}",
                        2000,
                    )),
            )
            .add_option(
                subcommand("remove", "Löscht einen Befehl").add_sub_option(text(
                    "name",
                    "Name des Befehls",
                    32,
                )),
            )
            .add_option(subcommand("list", "Zeigt alle eigenen Befehle")),
        manage(slash("autoreply", "Antwortet automatisch auf Wörter"))
            .add_option(
                subcommand("add", "Legt eine Antwort an")
                    .add_sub_option(text("ausloeser", "Wort oder Satz", 100))
                    .add_sub_option(text("antwort", "Platzhalter wie bei /command", 2000))
                    .add_sub_option(
                        option(
                            CommandOptionType::Boolean,
                            "genau",
                            "Nur wenn die Nachricht genau so lautet",
                        )
                        .required(false),
                    ),
            )
            .add_option(
                subcommand("remove", "Löscht eine Antwort").add_sub_option(text(
                    "ausloeser",
                    "Wort oder Satz",
                    100,
                )),
            )
            .add_option(subcommand("list", "Zeigt alle Antworten")),
        manage(slash(
            "embed",
            "Gestaltet eine Nachricht mit Rahmen, Farbe und Bild",
        ))
        .add_option(channel("Wohin").required(false))
        .add_option(
            text("nachricht_id", "Nachricht des Bots, die ersetzt wird", 20).required(false),
        ),
        manage(slash(
            "schedule",
            "Sendet Nachrichten zu einer Zeit oder regelmäßig",
        ))
        .add_option(
            subcommand("add", "Plant eine Nachricht")
                .add_sub_option(channel("Wohin"))
                .add_sub_option(text("text", "Inhalt", 2000))
                .add_sub_option(
                    text("wann", "Zum Beispiel 24.12.2026 18:00 oder in 2h", 30).required(false),
                )
                .add_sub_option(
                    text("alle", "Wiederholen, zum Beispiel 1d oder 12h", 20).required(false),
                ),
        )
        .add_option(
            subcommand("remove", "Löscht eine geplante Nachricht").add_sub_option(number(
                "nummer",
                "Nummer aus der Liste",
                1,
                1_000_000,
            )),
        )
        .add_option(subcommand("list", "Zeigt alle geplanten Nachrichten")),
    ]
}

fn check_name(name: &str) -> Result<(), String> {
    if !valid(name) {
        return Err(tr("Der Name darf nur Kleinbuchstaben, Ziffern, - und _ enthalten.").into());
    }
    if reserved(name) {
        return Err(say!(
            "`/{name}` ist schon ein Befehl des Bots."
                | "`/{name}` is already a command of the bot."
        ));
    }
    Ok(())
}

fn valid(name: &str) -> bool {
    let fits =
        |c: char| c.is_alphanumeric() && c.is_lowercase() || c.is_ascii_digit() || "-_".contains(c);
    (1..=32).contains(&name.chars().count()) && name.chars().all(fits)
}

pub fn own(name: &str) -> CreateCommand {
    slash(name, "Eigener Befehl dieses Servers")
        .add_option(text("text", "Optionaler Text", 500).required(false))
}

/// Eigene Befehle eines Servers zum Anmelden bei Discord.
pub fn registered(bot: &Bot, guild: GuildId) -> Option<Vec<CreateCommand>> {
    let store = bot.store();
    if !store.custom.ids().contains(&guild) {
        return None;
    }
    let all = store.custom.get(guild).commands;
    Some(match bot.has("custom") {
        true => all.keys().map(|n| own(n)).collect(),
        false => vec![],
    })
}

fn fill(template: &str, user: UserId, server: &str, input: &str) -> String {
    let mut out = String::new();
    let mut rest = template;
    // Zufallsblöcke zuerst, damit Eingaben keine eigenen einschleusen.
    while let Some((start, block)) = ["{zufall:", "{random:"]
        .iter()
        .filter_map(|b| Some((rest.find(b)?, *b)))
        .min()
    {
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        out.push_str(&rest[..start]);
        let all: Vec<_> = rest[start + block.len()..start + end].split('|').collect();
        out.push_str(all.choose(&mut rand::rng()).unwrap_or(&""));
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    let out = out
        .replace("{user}", &format!("<@{user}>"))
        .replace("{server}", server)
        .replace("{text}", input);
    match shorten(&out, 2000) {
        t if t.trim().is_empty() => "…".into(),
        t => t,
    }
}

fn server(ctx: &Context, guild: GuildId) -> String {
    ctx.cache
        .guild(guild)
        .map(|g| g.name.clone())
        .unwrap_or_default()
}

/// Führt einen eigenen Befehl aus; `None`, wenn es ihn nicht gibt.
pub async fn run(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> Option<serenity::Result<()>> {
    let template = bot
        .store()
        .custom
        .with(guild, |c| c.commands.get(&cmd.data.name).cloned())?;
    let options = cmd.data.options();
    let text = fill(
        &template,
        cmd.user.id,
        &server(ctx, guild),
        str_arg(&options, "text"),
    );
    Some(reply(ctx, cmd, text, false).await)
}

pub async fn on_message(ctx: &Context, bot: &Bot, guild: GuildId, m: &Message) {
    let answer = bot
        .store()
        .custom
        .with(guild, |c| c.answer(&m.content).map(str::to_owned));
    if let Some(template) = answer {
        let text = fill(&template, m.author.id, &server(ctx, guild), &m.content);
        let mentions = CreateAllowedMentions::new().replied_user(true);
        let message = kit::message(text)
            .reference_message(m)
            .allowed_mentions(mentions);
        let _ = m.channel_id.send_message(ctx, message).await;
    }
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
    if cmd.data.name == "embed" {
        return builder(ctx, cmd).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let result = match cmd.data.name.as_str() {
        "command" => own_commands(ctx, bot, cmd, guild).await,
        "autoreply" => Ok(replies(bot, cmd, guild)),
        _ => schedule(bot, cmd, guild),
    };
    finish(ctx, cmd, shorten(&result.unwrap_or_else(|e| e), 2000)).await
}

async fn own_commands(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> Result<String, String> {
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    let name = str_arg(&options, "name")
        .trim()
        .trim_start_matches('/')
        .to_lowercase();
    let fail = |e: serenity::Error| describe(&e);
    let all = store.custom.get(guild).commands;
    match sub {
        "list" => Ok(match all.is_empty() {
            true => tr("Noch keine eigenen Befehle. Lege einen mit `/command add` an.").into(),
            false => {
                let lines = all
                    .iter()
                    .map(|(n, t)| format!("`/{n}` – {}", kit::plain(t, 60)));
                lines.collect::<Vec<_>>().join("\n")
            }
        }),
        "remove" => {
            if store
                .custom
                .with(guild, |c| c.commands.remove(&name))
                .is_none()
            {
                return Err(tr("Diesen Befehl gibt es nicht.").into());
            }
            for old in guild.get_commands(ctx).await.map_err(fail)? {
                if old.name == name {
                    guild.delete_command(ctx, old.id).await.map_err(fail)?;
                }
            }
            Ok(say!("🗑️ `/{name}` gelöscht." | "🗑️ `/{name}` deleted."))
        }
        _ => {
            check_name(&name)?;
            let known = all.contains_key(&name);
            if !known {
                let taken = guild.get_commands(ctx).await.map_err(fail)?;
                if taken.iter().any(|c| c.name == name) {
                    return Err(say!(
                        "`/{name}` ist schon ein Sound." | "`/{name}` is already a sound."
                    ));
                }
                if all.len() >= MAX_COMMANDS {
                    return Err(say!(
                        "Höchstens {MAX_COMMANDS} eigene Befehle je Server."
                            | "At most {MAX_COMMANDS} custom commands per server."
                    ));
                }
                guild.create_command(ctx, own(&name)).await.map_err(fail)?;
            }
            let answer = str_arg(&options, "antwort").to_owned();
            store
                .custom
                .with(guild, |c| c.commands.insert(name.clone(), answer));
            Ok(say!("✅ `/{name}` ist bereit." | "✅ `/{name}` is ready."))
        }
    }
}

fn replies(bot: &Bot, cmd: &CommandInteraction, guild: GuildId) -> String {
    let (sub, options) = sub_args(cmd.data.options());
    let trigger = str_arg(&options, "ausloeser").trim().to_lowercase();
    bot.store().custom.with(guild, |c| match sub {
        "add" if trigger.is_empty() => tr("Der Auslöser fehlt.").into(),
        "add" if c.replies.len() >= MAX_REPLIES => {
            say!(
                "Höchstens {MAX_REPLIES} Antworten je Server."
                    | "At most {MAX_REPLIES} replies per server."
            )
        }
        "add" => {
            let answer = Answer {
                text: str_arg(&options, "antwort").into(),
                exact: bool_arg(&options, "genau").unwrap_or(false),
            };
            c.replies.insert(trigger.clone(), answer);
            say!("✅ Ich antworte jetzt auf „{trigger}“." | "✅ I now reply to \"{trigger}\".")
        }
        "remove" => match c.replies.remove(&trigger) {
            Some(_) => tr("Antwort gelöscht.").into(),
            None => tr("Diesen Auslöser gibt es nicht.").into(),
        },
        _ if c.replies.is_empty() => tr("Noch keine automatischen Antworten.").into(),
        _ => {
            let lines = c.replies.iter();
            let lines = lines.map(|(t, a)| format!("„{t}“ → {}", kit::plain(&a.text, 60)));
            lines.collect::<Vec<_>>().join("\n")
        }
    })
}

fn schedule(bot: &Bot, cmd: &CommandInteraction, guild: GuildId) -> Result<String, String> {
    let (sub, options) = sub_args(cmd.data.options());
    let store = bot.store();
    match sub {
        "add" => {
            let channel = channel_arg(&options, "kanal").ok_or(tr("Der Kanal ist ungültig."))?;
            let every = match str_arg(&options, "alle").trim() {
                "" => None,
                t => Some(seconds(t).filter(|s| *s >= MIN_INTERVAL).ok_or(tr(
                    "Der Abstand muss mindestens zehn Minuten sein, z. B. `12h`.",
                ))?),
            };
            let now = now();
            let at = match (str_arg(&options, "wann").trim(), every) {
                ("", Some(every)) => now + every,
                ("", None) => return Err(tr("Gib `wann` oder `alle` an.").into()),
                (t, _) => when(t, now)
                    .ok_or(tr("Schreib die Zeit als `24.12.2026 18:00` oder `in 2h`."))?,
            };
            let id = store.custom.with(guild, |c| {
                if c.planned.len() >= MAX_PLANNED {
                    return Err(say!(
                        "Höchstens {MAX_PLANNED} geplante Nachrichten."
                            | "At most {MAX_PLANNED} scheduled messages."
                    ));
                }
                c.next += 1;
                c.planned.push(Planned {
                    id: c.next,
                    channel: channel.id,
                    text: str_arg(&options, "text").into(),
                    at,
                    every,
                });
                Ok(c.next)
            })?;
            Ok(say!(
                "🗓️ Nr. {id} kommt <t:{at}:f> in <#{}>."
                    | "🗓️ No. {id} will be sent <t:{at}:f> in <#{}>.",
                channel.id
            ))
        }
        "remove" => {
            let id = int_arg(&options, "nummer").unwrap_or(0) as u32;
            store.custom.with(guild, |c| {
                let before = c.planned.len();
                c.planned.retain(|p| p.id != id);
                match c.planned.len() < before {
                    true => Ok(tr("Gelöscht.").into()),
                    false => Err(tr("Diese Nummer gibt es nicht.").into()),
                }
            })
        }
        _ => {
            let all = store.custom.get(guild).planned;
            let lines = all.iter().map(|p| {
                let again = if p.every.is_some() { " 🔁" } else { "" };
                format!(
                    "{}. <t:{}:f>{again} <#{}>: {}",
                    p.id,
                    p.at,
                    p.channel,
                    kit::plain(&p.text, 50)
                )
            });
            Ok(match lines.collect::<Vec<_>>().join("\n") {
                t if t.is_empty() => tr("Nichts geplant.").into(),
                t => t,
            })
        }
    }
}

/// `in 2h`, `2h` oder ein Datum in der Zukunft.
pub fn when(text: &str, now: u64) -> Option<u64> {
    let text = text.trim();
    let relative = seconds(text.strip_prefix("in ").unwrap_or(text)).map(|s| now.saturating_add(s));
    relative
        .or_else(|| moment(text, now))
        .filter(|t| *t > now && in_reach(*t, now))
}

pub async fn tick(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    for guild in store.custom.ids() {
        for (channel, text) in store.custom.with(guild, |c| c.due(now())) {
            if let Err(e) = channel.send_message(ctx, kit::message(text)).await {
                tracing::warn!(bot = %bot.id, "Geplante Nachricht: {}", describe(&e));
            }
        }
    }
}

async fn builder(ctx: &Context, cmd: &CommandInteraction) -> serenity::Result<()> {
    let options = cmd.data.options();
    let channel = channel_arg(&options, "kanal").map_or(cmd.channel_id, |c| c.id);
    let message = str_arg(&options, "nachricht_id")
        .trim()
        .parse()
        .unwrap_or(0u64);
    let field = |id, label, style, max| {
        let input = CreateInputText::new(style, label, id)
            .max_length(max)
            .required(false);
        CreateActionRow::InputText(input)
    };
    let short = InputTextStyle::Short;
    let modal = CreateModal::new(
        format!("embed:{channel}:{message}"),
        tr("Nachricht gestalten"),
    )
    .components(vec![
        field("title", tr("Überschrift"), short, 256),
        field("body", tr("Text"), InputTextStyle::Paragraph, 4000),
        field("colour", tr("Farbe, z. B. #5865f2"), short, 7),
        field("image", tr("Bildadresse (https)"), short, 500),
        field("footer", tr("Fußzeile"), short, 200),
    ]);
    cmd.create_response(ctx, CreateInteractionResponse::Modal(modal))
        .await
}

fn colour(text: &str) -> Option<u32> {
    let hex = text.trim().trim_start_matches('#');
    (hex.len() == 6).then(|| u32::from_str_radix(hex, 16).ok())?
}

pub async fn on_modal(ctx: &Context, m: &ModalInteraction) -> serenity::Result<()> {
    if !kit::may(m.member.as_ref(), Permissions::MANAGE_GUILD) {
        return whisper_modal(ctx, m, tr("Dafür brauchst du „Server verwalten“.")).await;
    }
    let mut ids = m
        .data
        .custom_id
        .split(':')
        .skip(1)
        .filter_map(|p| p.parse::<u64>().ok());
    let (Some(channel), Some(message)) = (ids.next().filter(|c| *c != 0), ids.next()) else {
        return Ok(());
    };
    let v = inputs(m);
    let get = |i: usize| v.get(i).map_or("", |s| s.trim());
    if get(0).is_empty() && get(1).is_empty() {
        return whisper_modal(ctx, m, tr("Überschrift oder Text fehlt.")).await;
    }
    let mut embed = CreateEmbed::new().colour(colour(get(2)).unwrap_or(BLUE));
    if !get(0).is_empty() {
        embed = embed.title(get(0));
    }
    if !get(1).is_empty() {
        embed = embed.description(get(1));
    }
    if get(3).starts_with("https://") {
        embed = embed.image(get(3));
    }
    if !get(4).is_empty() {
        embed = embed.footer(serenity::all::CreateEmbedFooter::new(get(4)));
    }
    let channel = ChannelId::new(channel);
    // Der Kanal muss zu diesem Server gehören, die Kennung kommt vom Client zurück.
    let here = channel.to_channel(ctx).await.ok().and_then(|c| c.guild());
    if here.map(|c| c.guild_id) != m.guild_id {
        return whisper_modal(ctx, m, tr("Dieser Kanal gehört nicht zu diesem Server.")).await;
    }
    let done = match message {
        0 => channel
            .send_message(ctx, kit::message("").embed(embed))
            .await
            .map(drop),
        id => {
            let edit = EditMessage::new().embed(embed);
            channel
                .edit_message(ctx, MessageId::new(id), edit)
                .await
                .map(drop)
        }
    };
    let text = done.map_or_else(|e| describe(&e), |()| tr("✅ Gesendet.").into());
    whisper_modal(ctx, m, text).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_match_whole_words() {
        let mut c = Custom::default();
        let answer = |text: &str, exact| Answer {
            text: text.into(),
            exact,
        };
        c.replies.insert("hi".into(), answer("Hallo", false));
        c.replies.insert("wie geht es".into(), answer("Gut", true));
        for (message, wanted) in [
            ("Hi!", Some("Hallo")),
            ("na hi du", Some("Hallo")),
            ("Chip", None),
            ("Wie geht es", Some("Gut")),
            ("wie geht es dir", None),
            ("ähi", None),
        ] {
            assert_eq!(c.answer(message), wanted, "{message}");
        }
    }

    #[test]
    fn placeholders_are_filled_once() {
        let user = UserId::new(7);
        let text = fill("{user} auf {server}: {text}", user, "S", "{zufall:x|y}");
        assert_eq!(text, "<@7> auf S: {zufall:x|y}");
        let pick = fill("{zufall:a|b}!", user, "", "");
        assert!(["a!", "b!"].contains(&pick.as_str()));
        assert_eq!(fill("{zufall:a", user, "", ""), "{zufall:a");
        assert_eq!(fill("{text}", user, "", ""), "…");
    }

    #[test]
    fn missed_repetitions_are_sent_once() {
        let mut c = Custom::default();
        let plan = |id, at, every| Planned {
            id,
            channel: ChannelId::new(1),
            text: id.to_string(),
            at,
            every,
        };
        c.planned = vec![
            plan(1, 100, None),
            plan(2, 100, Some(1000)),
            plan(3, 9000, None),
        ];
        assert_eq!(c.due(3500).len(), 2);
        assert_eq!(
            c.planned.iter().map(|p| p.at).collect::<Vec<_>>(),
            [4100, 9000]
        );
        assert!(c.due(3501).is_empty());
    }

    #[test]
    fn names_colours_and_times() {
        assert!(valid("größe-2") && !valid("Groß") && !valid("a b") && !valid(""));
        assert_eq!(colour("#ff0000"), Some(0xff0000));
        assert_eq!(colour("rot"), None);
        assert_eq!(when("in 2h", 1000), Some(8200));
        assert_eq!(when("99999999d", 1000), None);
    }
}
