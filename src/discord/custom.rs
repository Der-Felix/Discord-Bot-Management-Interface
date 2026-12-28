//! Eigene Befehle, automatische Antworten, Abläufe, Embed-Baukasten und geplante
//! Nachrichten.

mod command;
pub mod flows;
pub(super) mod message;

pub use command::{run, Pauses};

use crate::discord::{localized, tr};
use std::collections::{BTreeMap, HashSet};

use command::{Command, Stored, MAX_LIST, MAX_PAUSE};
use flows::Flow;
use message::{colour, emojis, Draft, Values};
use serde::{Deserialize, Deserializer, Serialize};
use serenity::all::{
    ChannelId, CommandInteraction, CommandOptionType, Context, CreateActionRow,
    CreateAllowedMentions, CreateCommand, CreateEmbed, CreateInputText, CreateInteractionResponse,
    CreateModal, EditMessage, GuildId, InputTextStyle, Message, MessageId, ModalInteraction,
    Permissions, RoleId,
};

use super::{
    describe, finish, int_arg,
    kit::{
        self, allowed, bool_arg, channel, channel_arg, inputs, moment, now, number, role, role_arg,
        seconds, text, whisper_modal, Guilds, BLUE,
    },
    option,
    reaction::check_role,
    reply, reserved,
    settings::{length, Places},
    shorten, slash, sticky, str_arg, sub_args, subcommand, Store,
};
use crate::{
    journal::{self, tell},
    manager::Bot,
};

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

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Answer {
    #[serde(flatten)]
    draft: Draft,
    /// Nur wenn die ganze Nachricht dem Auslöser entspricht.
    exact: bool,
    /// Reagiert damit auf die Nachricht.
    emojis: String,
    /// Leer: überall.
    channels: Vec<ChannelId>,
    /// Sekunden, bis der Auslöser auf dem Server wieder zählt.
    pause: u32,
    off: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Custom {
    #[serde(deserialize_with = "stored")]
    commands: BTreeMap<String, Command>,
    /// Wie oft jeder Befehl schon lief. Steht in der Datenbank einzeln.
    used: BTreeMap<String, u64>,
    replies: BTreeMap<String, Answer>,
    flows: Vec<Flow>,
    planned: Vec<Planned>,
    next: u32,
}

fn stored<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, Command>, D::Error> {
    let all = BTreeMap::<String, Stored>::deserialize(d)?.into_iter();
    Ok(all.map(|(name, own)| (name, own.into())).collect())
}

pub type Data = Guilds<Custom>;

#[derive(Serialize, Deserialize)]
struct CommandLine {
    name: String,
    #[serde(flatten)]
    command: Command,
    #[serde(default, skip_deserializing)]
    used: u64,
}

#[derive(Serialize, Deserialize)]
struct ReplyLine {
    word: String,
    #[serde(flatten)]
    answer: Answer,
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
    #[serde(default)]
    flows: Vec<Flow>,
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
            .map(|(name, command)| CommandLine {
                used: own.used.get(&name).copied().unwrap_or_default(),
                name,
                command,
            })
            .collect(),
        replies: replies
            .map(|(word, answer)| ReplyLine { word, answer })
            .collect(),
        flows: own.flows,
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
    for CommandLine { name, command, .. } in form.commands {
        let name = name.trim().trim_start_matches('/').to_lowercase();
        check_name(&name)?;
        if places.sounds.contains(&name) {
            return Err(format!("`/{name}` ist schon ein Sound."));
        }
        let command = command.checked(places);
        let command = command.map_err(|text| format!("`/{name}`: {text}"))?;
        if commands.insert(name.clone(), command).is_some() {
            return Err(format!("`/{name}` steht zweimal in der Liste."));
        }
    }
    if form.replies.len() > MAX_REPLIES {
        return Err(format!("Höchstens {MAX_REPLIES} Antworten je Server."));
    }
    let mut replies = BTreeMap::new();
    for ReplyLine { word, answer } in form.replies {
        let word = word.trim().to_lowercase();
        if word.is_empty() {
            return Err("Der Auslöser fehlt.".into());
        }
        length(&word, 100)?;
        let answer = answer.checked(places);
        let answer = answer.map_err(|text| format!("Antwort auf „{word}“: {text}"))?;
        if replies.insert(word.clone(), answer).is_some() {
            return Err(format!("„{word}“ steht zweimal in der Liste."));
        }
    }
    if form.flows.len() > flows::MAX_FLOWS {
        return Err(format!("Höchstens {} Abläufe je Server.", flows::MAX_FLOWS));
    }
    let own_flows = form.flows.into_iter().map(|f| f.checked(places));
    let own_flows = own_flows.collect::<Result<Vec<_>, _>>()?;
    let old = store.custom.get(guild).flows;
    if own_flows
        .iter()
        .any(|f| f.delete && !f.off && !old.contains(f))
    {
        places.may(Permissions::MANAGE_MESSAGES)?;
    }
    let mut names = HashSet::new();
    if let Some(twice) = own_flows.iter().find(|f| !names.insert(f.name.as_str())) {
        return Err(format!("Den Ablauf „{}“ gibt es zweimal.", twice.name));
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
        c.used.retain(|name, _| commands.contains_key(name));
        c.commands = commands;
        c.replies = replies;
        c.flows = own_flows;
    });
    Ok(())
}

/// Für „Bot prüfen“: Befehle und Abläufe, denen auf dem Server etwas fehlt.
pub fn troubles(
    store: &Store,
    guild: GuildId,
    channel: impl Fn(ChannelId) -> bool,
    role: impl Fn(RoleId) -> bool,
) -> Vec<String> {
    let own = store.custom.get(guild);
    let mut all = vec![];
    let mut check = |name: String, channels: Vec<ChannelId>, given: Vec<RoleId>| {
        if !channels.into_iter().all(&channel) {
            all.push(format!("{name}: Ein eingestellter Kanal wurde gelöscht."));
        }
        if !given.into_iter().all(&role) {
            all.push(format!(
                "{name}: Die Rolle gibt es nicht mehr, oder sie steht über der des Bots."
            ));
        }
    };
    for (name, c) in own.commands.iter().filter(|(_, c)| !c.off) {
        let channels = c.channels.iter().chain(&c.to).copied().collect();
        check(format!("/{name}"), channels, c.role.into_iter().collect());
    }
    for f in own.flows.iter().filter(|f| !f.off) {
        let channels = f.channel.into_iter().chain(f.to).collect();
        let given = f.give.into_iter().chain(f.take).collect();
        check(format!("Ablauf „{}“", f.name), channels, given);
    }
    all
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

impl Answer {
    fn checked(mut self, places: &Places) -> Result<Self, String> {
        self.draft = self.draft.checked()?;
        emojis(&self.emojis, 5)?;
        if self.draft.is_empty() && self.emojis.trim().is_empty() {
            return Err(tr("Es fehlt noch ein Text.").into());
        }
        if self.channels.len() > MAX_LIST {
            return Err(format!("Höchstens {MAX_LIST} Kanäle."));
        }
        if self.pause > MAX_PAUSE {
            return Err("Die Pause darf höchstens einen Tag dauern.".into());
        }
        for channel in &self.channels {
            places.channel(Some(*channel))?;
        }
        Ok(self)
    }
}

impl Custom {
    fn answer(&self, message: &str, channel: ChannelId) -> Option<(&str, &Answer)> {
        if self.replies.is_empty() {
            return None;
        }
        let message = message.trim().to_lowercase();
        let hit = |trigger: &str, a: &Answer| {
            let here = a.channels.is_empty() || a.channels.contains(&channel);
            let said = match a.exact {
                true => message == trigger,
                false => contains_word(&message, trigger),
            };
            !a.off && here && said
        };
        let mut all = self.replies.iter();
        all.find(|(t, a)| hit(t, a)).map(|(t, a)| (t.as_str(), a))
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
                    ))
                    .add_sub_option(
                        text("beschreibung", "Steht in Discord unter dem Namen", 100)
                            .required(false),
                    )
                    .add_sub_option(
                        text("titel", "Überschrift, macht daraus eine Karte", 200).required(false),
                    )
                    .add_sub_option(text("farbe", "Zum Beispiel #5865f2", 7).required(false))
                    .add_sub_option(text("bild", "Bildadresse mit https://", 500).required(false))
                    .add_sub_option(
                        option(
                            CommandOptionType::Boolean,
                            "privat",
                            "Nur wer den Befehl nutzt, sieht die Antwort",
                        )
                        .required(false),
                    )
                    .add_sub_option(
                        text("pause", "Wartezeit je Mitglied, z. B. 30s oder 5m", 10)
                            .required(false),
                    )
                    .add_sub_option(role("Bekommt, wer den Befehl nutzt").required(false)),
            )
            .add_option(
                subcommand("toggle", "Schaltet einen Befehl aus oder wieder ein")
                    .add_sub_option(text("name", "Name des Befehls", 32)),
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

/// Eigene Befehle eines Servers zum Anmelden bei Discord.
pub fn registered(bot: &Bot, guild: GuildId) -> Option<Vec<CreateCommand>> {
    let store = bot.store();
    if !store.custom.ids().contains(&guild) {
        return None;
    }
    let all = store.custom.get(guild).commands;
    Some(match bot.has("custom") {
        true => {
            let on = all.iter().filter(|(_, own)| !own.off);
            on.map(|(name, own)| own.definition(name)).collect()
        }
        false => vec![],
    })
}

pub async fn on_message(ctx: &Context, bot: &Bot, guild: GuildId, m: &Message) {
    let store = bot.store();
    let answer = store.custom.read(guild, |c| {
        let found = c.answer(&m.content, m.channel_id);
        found.map(|(word, answer)| (word.to_owned(), answer.clone()))
    });
    let Some((word, answer)) = answer else {
        return;
    };
    let pause = store
        .pauses
        .wait(guild, None, format!("reply:{word}"), answer.pause);
    if pause.is_some() {
        return journal::note(
            journal::Level::Debug,
            "custom",
            &format!("Antwort auf „{word}“ macht Pause"),
        );
    }
    for emoji in emojis(&answer.emojis, 5).unwrap_or_default() {
        let done = m.react(ctx, emoji).await;
        tell("custom", &format!("Antwort auf „{word}“, reagieren"), done);
    }
    if answer.draft.is_empty() {
        return;
    }
    let values = Values {
        channel: Some(m.channel_id),
        input: m.content.clone(),
        ..Values::new(ctx, guild, m.author.id, m.author.display_name())
    };
    let built = answer.draft.build(&values);
    let mentions = CreateAllowedMentions::new().replied_user(true);
    let mut message = kit::message(built.content)
        .reference_message(m)
        .allowed_mentions(mentions)
        .components(built.rows);
    if let Some(embed) = built.embed {
        message = message.embed(embed);
    }
    let done = m.channel_id.send_message(ctx, message).await;
    tell("custom", &format!("Antwort auf „{word}“"), done);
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
                let used = store.custom.get(guild).used;
                let lines = all.iter().map(|(name, own)| {
                    let text = match own.about.is_empty() {
                        true => &own.draft.text,
                        false => &own.about,
                    };
                    let mark = if own.off { "⏸️ " } else { "" };
                    let used = used.get(name).copied().unwrap_or_default();
                    format!("{mark}`/{name}` – {} · {used}×", kit::plain(text, 60))
                });
                lines.collect::<Vec<_>>().join("\n")
            }
        }),
        "toggle" => {
            let own = store.custom.with(guild, |c| {
                let own = c.commands.get_mut(&name)?;
                own.off = !own.off;
                Some(own.clone())
            });
            let own = own.ok_or(tr("Diesen Befehl gibt es nicht."))?;
            if own.off {
                unregister(ctx, guild, &name).await.map_err(fail)?;
                return Ok(say!("⏸️ `/{name}` ist aus." | "⏸️ `/{name}` is off."));
            }
            register(ctx, guild, &name, &own).await.map_err(fail)?;
            Ok(say!("✅ `/{name}` ist bereit." | "✅ `/{name}` is ready."))
        }
        "remove" => {
            let gone = store.custom.with(guild, |c| {
                c.used.remove(&name);
                c.commands.remove(&name)
            });
            if gone.is_none() {
                return Err(tr("Diesen Befehl gibt es nicht.").into());
            }
            unregister(ctx, guild, &name).await.map_err(fail)?;
            Ok(say!("🗑️ `/{name}` gelöscht." | "🗑️ `/{name}` deleted."))
        }
        _ => {
            check_name(&name)?;
            // Was nicht angegeben ist, bleibt bei einem vorhandenen Befehl, wie es war.
            let old = all.get(&name).cloned();
            let known = old.is_some();
            let mut own = old.unwrap_or_else(|| Command::simple(String::new()));
            own.draft.text = str_arg(&options, "antwort").to_owned();
            let given = |name| Some(str_arg(&options, name)).filter(|t| !t.is_empty());
            for (option, field) in [
                ("beschreibung", &mut own.about),
                ("titel", &mut own.draft.title),
                ("farbe", &mut own.draft.colour),
                ("bild", &mut own.draft.image),
            ] {
                if let Some(text) = given(option) {
                    *field = text.trim().to_owned();
                }
            }
            if let Some(private) = bool_arg(&options, "privat") {
                own.private = private;
            }
            if let Some(text) = given("pause") {
                let pause = seconds(text).and_then(|s| u32::try_from(s).ok());
                own.pause = pause.filter(|s| *s <= MAX_PAUSE).ok_or(tr(
                    "Die Pause verstehe ich nicht. Schreib zum Beispiel `30s` oder `5m`, höchstens `1d`.",
                ))?;
            }
            if let Some(role) = role_arg(&options, "rolle") {
                check_role(ctx, cmd, guild, role).await?;
                own.role = Some(role.id);
                own.action = command::Action::Give;
            }
            own.draft = own.draft.checked()?;
            own.off = false;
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
            }
            register(ctx, guild, &name, &own).await.map_err(fail)?;
            store
                .custom
                .with(guild, |c| c.commands.insert(name.clone(), own));
            Ok(say!(
                "✅ `/{name}` ist bereit. Schaltflächen, erlaubte Rollen und mehr stellst du im Dashboard ein." | "✅ `/{name}` is ready. Buttons, allowed roles and more can be set in the dashboard."
            ))
        }
    }
}

async fn register(
    ctx: &Context,
    guild: GuildId,
    name: &str,
    own: &Command,
) -> serenity::Result<()> {
    let command = &localized(&[own.definition(name)])[0];
    let done = ctx.http.create_guild_command(guild, command).await;
    done.map(drop)
}

async fn unregister(ctx: &Context, guild: GuildId, name: &str) -> serenity::Result<()> {
    for old in guild.get_commands(ctx).await? {
        if old.name == name {
            guild.delete_command(ctx, old.id).await?;
        }
    }
    Ok(())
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
            let answer = c.replies.entry(trigger.clone()).or_default();
            answer.draft.text = str_arg(&options, "antwort").into();
            answer.exact = bool_arg(&options, "genau").unwrap_or(answer.exact);
            say!("✅ Ich antworte jetzt auf „{trigger}“." | "✅ I now reply to \"{trigger}\".")
        }
        "remove" => match c.replies.remove(&trigger) {
            Some(_) => tr("Antwort gelöscht.").into(),
            None => tr("Diesen Auslöser gibt es nicht.").into(),
        },
        _ if c.replies.is_empty() => tr("Noch keine automatischen Antworten.").into(),
        _ => {
            let lines = c.replies.iter();
            let lines = lines.map(|(t, a)| {
                let text = format!("{} {}", a.emojis, a.draft.text);
                format!("„{t}“ → {}", kit::plain(text.trim(), 60))
            });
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
        let answer = |text: &str, exact| -> Answer {
            serde_json::from_value(serde_json::json!({"text": text, "exact": exact})).unwrap()
        };
        c.replies.insert("hi".into(), answer("Hallo", false));
        c.replies.insert("wie geht es".into(), answer("Gut", true));
        let elsewhere = Answer {
            channels: vec![ChannelId::new(2)],
            ..answer("Dort", false)
        };
        c.replies.insert("hier".into(), elsewhere);
        let off = Answer {
            off: true,
            ..answer("Nie", false)
        };
        c.replies.insert("aus".into(), off);
        for (message, wanted) in [
            ("Hi!", Some("Hallo")),
            ("na hi du", Some("Hallo")),
            ("Chip", None),
            ("Wie geht es", Some("Gut")),
            ("wie geht es dir", None),
            ("ähi", None),
            ("hier", None),
            ("aus", None),
        ] {
            let found = c.answer(message, ChannelId::new(1));
            let found = found.map(|(_, a)| a.draft.text.as_str());
            assert_eq!(found, wanted, "{message}");
        }
        assert!(c.answer("hier", ChannelId::new(2)).is_some());
    }

    #[test]
    fn stored_text_commands_become_full_ones() {
        let old = serde_json::json!({"commands": {"hi": "Hallo {user}"},
            "replies": {"x": {"text": "y", "exact": true}}, "planned": [], "next": 3});
        let own: Custom = serde_json::from_value(old).unwrap();
        assert_eq!(own.commands["hi"], Command::simple("Hallo {user}".into()));
        assert!(own.replies["x"].exact && own.flows.is_empty());
        let again: Custom = serde_json::from_value(serde_json::to_value(&own).unwrap()).unwrap();
        assert_eq!(again.commands, own.commands);
    }

    #[test]
    fn troubles_name_what_is_gone() {
        let store = Store::default();
        let guild = GuildId::new(1);
        let own = |channel, off| Command {
            to: Some(ChannelId::new(channel)),
            off,
            ..Command::simple("x".into())
        };
        store.custom.with(guild, |c| {
            c.commands.insert("gut".into(), own(1, false));
            c.commands.insert("weg".into(), own(2, false));
            c.commands.insert("aus".into(), own(2, true));
        });
        let all = troubles(&store, guild, |id| id.get() == 1, |_| true);
        assert_eq!(all.len(), 1);
        assert!(all[0].starts_with("/weg"));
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
