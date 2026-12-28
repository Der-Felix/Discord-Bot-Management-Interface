//! Aktionen aus dem Dashboard: was sonst ein Slash-Befehl auslöst, ohne Discord zu öffnen.
//!
//! Die Liste beschreibt jede Aktion mit ihren Feldern, die Oberfläche zeichnet daraus ihre
//! Formulare. Geprüft wird alles hier: zuerst die Form der Eingaben, dann mit frischen Daten
//! von Discord, was die auslösende Person auf diesem Server darf.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde::{ser::SerializeSeq, Serialize, Serializer};
use serde_json::{json, Map, Value};
use serenity::all::{
    ChannelId, ChannelType, CreateAllowedMentions, CreateMessage, GuildChannel, GuildId, Http,
    HttpError, Member, MessageId, PartialGuild, Permissions, RoleId, UserId,
};

use super::{
    backup, basic,
    cases::Scene,
    custom::message::{Draft, Link, Values},
    daily, describe,
    economy::MAX_COINS,
    events, games, giveaway,
    kit::{self, berlin, date, now, seconds},
    moderation::{self, Actor},
    poll, protection,
    rank::Rank,
    rooms,
    settings::Places,
    setup, speak, speak_in, spoken, sticky, temproles, tickets, Store,
};
use crate::{
    journal::{self, Here, Level},
    manager::{lock, Bot, Status},
};

const DAY: i64 = 86_400;
/// Das erste Vorlesen darf dauern, danach läuft es im Hintergrund weiter.
const SPEAK: Duration = Duration::from_secs(10);
/// Millisekunden zwischen 1970 und dem Beginn der Zeitrechnung von Discord.
const EPOCH: u64 = 1_420_070_400_000;
const MAX_ROLES: usize = 5;
const ROLES: [&str; MAX_ROLES] = ["role1", "role2", "role3", "role4", "role5"];

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Text,
    Area,
    Channel,
    Voice,
    Role,
    Member,
    Number,
    Choice,
    Tick,
    Duration,
}

#[derive(Clone, Copy, Serialize)]
#[serde(untagged)]
enum Preset {
    Empty,
    Text(&'static str),
    Number(i64),
}

/// Auswahl, die erst der Server kennt.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    Fixed,
    Running,
    Drawn,
}

/// `most` zählt Zeichen, `min` und `max` gelten für Zahlen und in Sekunden für Dauern.
#[derive(Clone, Copy, Serialize)]
struct Field {
    name: &'static str,
    label: &'static str,
    kind: Kind,
    required: bool,
    min: Option<i64>,
    max: Option<i64>,
    most: Option<usize>,
    #[serde(serialize_with = "pairs")]
    options: &'static [(&'static str, &'static str)],
    hint: &'static str,
    value: Preset,
    /// Der Bot vergibt diese Rolle. Zur Wahl stehen nur die mit `assignable`.
    assign: bool,
    #[serde(skip)]
    source: Source,
}

fn pairs<S: Serializer>(all: &[(&str, &str)], to: S) -> Result<S::Ok, S::Error> {
    let mut list = to.serialize_seq(Some(all.len()))?;
    for pair in all {
        list.serialize_element(pair)?;
    }
    list.end()
}

const fn field(name: &'static str, label: &'static str, kind: Kind) -> Field {
    Field {
        name,
        label,
        kind,
        required: false,
        min: None,
        max: None,
        most: None,
        options: &[],
        hint: "",
        value: Preset::Empty,
        assign: false,
        source: Source::Fixed,
    }
}

const fn number(
    name: &'static str,
    label: &'static str,
    (min, max): (i64, i64),
    value: i64,
) -> Field {
    Field {
        min: Some(min),
        max: Some(max),
        value: Preset::Number(value),
        required: true,
        ..field(name, label, Kind::Number)
    }
}

const fn text(name: &'static str, label: &'static str, most: usize) -> Field {
    Field {
        most: Some(most),
        ..field(name, label, Kind::Text)
    }
}

const fn area(name: &'static str, label: &'static str, most: usize) -> Field {
    Field {
        most: Some(most),
        ..field(name, label, Kind::Area)
    }
}

impl Field {
    const fn needed(self) -> Self {
        Self {
            required: true,
            ..self
        }
    }

    const fn hint(self, hint: &'static str) -> Self {
        Self { hint, ..self }
    }

    const fn given(self) -> Self {
        Self {
            assign: true,
            ..self
        }
    }

    const fn optional(self) -> Self {
        Self {
            required: false,
            value: Preset::Empty,
            ..self
        }
    }
}

const CHANNEL: Field = field("channel", "Kanal", Kind::Channel).needed();
const MEMBER: Field = field("member", "Mitglied", Kind::Member)
    .needed()
    .hint("Nutzer-ID oder genauer Benutzername");
const REASON: Field = text("reason", "Grund", 300).hint("Erscheint im Audit-Log");
const ROLE: Field = field("role", "Rolle", Kind::Role).needed().given();

#[derive(Clone, Copy, Serialize)]
struct Action {
    key: &'static str,
    name: &'static str,
    text: &'static str,
    group: &'static str,
    module: Option<&'static str>,
    danger: bool,
    /// Geht nur, solange der Bot läuft.
    running: bool,
    fields: &'static [Field],
    /// Was ein Gast dafür auf dem Server braucht. „Server verwalten“ hat jeder.
    #[serde(skip)]
    server: Permissions,
    /// Und was in dem gewählten Kanal. Das braucht auch der Bot.
    #[serde(skip)]
    place: Permissions,
}

const BASE: Action = Action {
    key: "",
    name: "",
    text: "",
    group: "",
    module: None,
    danger: false,
    running: false,
    fields: &[],
    server: Permissions::empty(),
    place: POST,
};
const POST: Permissions = Permissions::VIEW_CHANNEL.union(Permissions::SEND_MESSAGES);
const TALK: Permissions = Permissions::VIEW_CHANNEL
    .union(Permissions::CONNECT)
    .union(Permissions::SPEAK);

const WRITE: &str = "Nachrichten";
const JOIN: &str = "Mitmachen";
const TEAM: &str = "Moderation";
const PEOPLE: &str = "Mitglieder";
const SERVER: &str = "Server";

const ACTIONS: &[Action] = &[
    Action {
        key: "message",
        name: "Nachricht senden",
        text: "Schreibt als Bot, auf Wunsch mit Rahmen, Bild und Link.",
        group: WRITE,
        fields: &[
            CHANNEL,
            area("text", "Text", 2000),
            text("title", "Überschrift", 200),
            text("colour", "Farbe", 7).hint("Zum Beispiel #5865f2"),
            text("image", "Bildadresse", 1000).hint("Beginnt mit https://"),
            text("label", "Schaltfläche", 80).hint("Beschriftung, dazu gehört ein Link"),
            text("link", "Link der Schaltfläche", 500).hint("Beginnt mit https://"),
            field("everyone", "@everyone erwähnen", Kind::Tick),
        ],
        ..BASE
    },
    Action {
        key: "rules",
        name: "Regeln posten",
        text: "Sendet die hinterlegten Serverregeln.",
        group: WRITE,
        module: Some("rules"),
        fields: &[CHANNEL],
        ..BASE
    },
    Action {
        key: "sticky-on",
        name: "Feste Nachricht",
        text: "Hält einen Text immer ganz unten im Kanal.",
        group: WRITE,
        module: Some("custom"),
        running: true,
        fields: &[CHANNEL, area("text", "Text", 2000).needed()],
        place: POST.union(Permissions::MANAGE_MESSAGES),
        ..BASE
    },
    Action {
        key: "sticky-off",
        name: "Feste Nachricht entfernen",
        text: "Nimmt den festen Text wieder aus dem Kanal.",
        group: WRITE,
        module: Some("custom"),
        running: true,
        fields: &[CHANNEL],
        place: POST.union(Permissions::MANAGE_MESSAGES),
        ..BASE
    },
    Action {
        key: "speak",
        name: "Text vorlesen",
        text: "Der Bot kommt in den Sprachkanal und liest vor.",
        group: WRITE,
        module: Some("voice"),
        running: true,
        fields: &[
            field("channel", "Sprachkanal", Kind::Voice).needed(),
            area("text", "Text", rooms::MAX_SPEECH).needed(),
        ],
        place: TALK,
        ..BASE
    },
    Action {
        key: "poll",
        name: "Umfrage starten",
        text: "Eine Abstimmung mit zwei bis zehn Antworten.",
        group: JOIN,
        module: Some("poll"),
        fields: &[
            CHANNEL,
            text("question", "Frage", poll::MAX_QUESTION as usize).needed(),
            area("answers", "Antworten", 600)
                .needed()
                .hint("Eine je Zeile, zwei bis zehn"),
            number("hours", "Laufzeit in Stunden", (1, poll::MAX_HOURS), 24),
            field("multiple", "Mehrere Antworten erlauben", Kind::Tick),
        ],
        place: POST.union(Permissions::SEND_POLLS),
        ..BASE
    },
    Action {
        key: "giveaway-start",
        name: "Gewinnspiel starten",
        text: "Mitglieder nehmen per Schaltfläche teil, der Bot lost aus.",
        group: JOIN,
        module: Some("giveaway"),
        running: true,
        fields: &[
            CHANNEL,
            text("prize", "Preis", 200).needed(),
            Field {
                min: Some(60),
                max: Some(28 * DAY),
                value: Preset::Text("1d"),
                ..field("length", "Laufzeit", Kind::Duration)
                    .needed()
                    .hint(LENGTHS)
            },
            number("winners", "Gewinner", (1, 20), 1),
            field("role", "Nur mit dieser Rolle", Kind::Role),
        ],
        ..BASE
    },
    Action {
        key: "giveaway-end",
        name: "Gewinnspiel auslosen",
        text: "Beendet ein laufendes Gewinnspiel sofort.",
        group: JOIN,
        module: Some("giveaway"),
        running: true,
        fields: &[Field {
            source: Source::Running,
            ..field("giveaway", "Gewinnspiel", Kind::Choice).needed()
        }],
        ..BASE
    },
    Action {
        key: "giveaway-reroll",
        name: "Neu auslosen",
        text: "Zieht neue Gewinner für ein beendetes Gewinnspiel.",
        group: JOIN,
        module: Some("giveaway"),
        running: true,
        fields: &[Field {
            source: Source::Drawn,
            ..field("giveaway", "Gewinnspiel", Kind::Choice).needed()
        }],
        ..BASE
    },
    Action {
        key: "quiz",
        name: "Quizfrage stellen",
        text: "Alle im Kanal raten mit.",
        group: JOIN,
        module: Some("games"),
        running: true,
        fields: &[CHANNEL],
        ..BASE
    },
    Action {
        key: "hangman",
        name: "Galgenraten starten",
        text: "Alle im Kanal raten gemeinsam ein Wort.",
        group: JOIN,
        module: Some("games"),
        running: true,
        fields: &[CHANNEL],
        ..BASE
    },
    Action {
        key: "number",
        name: "Zahlenraten starten",
        text: "Alle im Kanal suchen eine geheime Zahl.",
        group: JOIN,
        module: Some("games"),
        running: true,
        fields: &[CHANNEL, number("max", "Höchste Zahl", (10, 1_000_000), 100)],
        ..BASE
    },
    Action {
        key: "question",
        name: "Frage des Tages jetzt stellen",
        text: "Stellt sofort eine noch nicht gestellte Frage.",
        group: JOIN,
        module: Some("daily"),
        fields: &[field("channel", "Kanal", Kind::Channel).hint("Leer: der eingestellte Kanal")],
        ..BASE
    },
    Action {
        key: "event",
        name: "Termin anlegen",
        text: "Mit Zu- und Absagen und einer Erinnerung.",
        group: JOIN,
        module: Some("events"),
        running: true,
        fields: &[
            CHANNEL,
            text("title", "Titel", 100).needed(),
            text("when", "Wann", 40)
                .needed()
                .hint("24.12. 18:00 oder in 2h, deutsche Zeit"),
            area("text", "Beschreibung", 1000),
            number("seats", "Plätze", (1, 1000), 1)
                .optional()
                .hint("Leer: unbegrenzt"),
        ],
        server: Permissions::MANAGE_EVENTS,
        ..BASE
    },
    Action {
        key: "clear",
        name: "Nachrichten löschen",
        text: "Löscht die neuesten Nachrichten. Angepinnte und über 14 Tage alte bleiben.",
        group: TEAM,
        module: Some("moderation"),
        danger: true,
        fields: &[
            CHANNEL,
            number("count", "Anzahl", (1, 100), 10),
            field("member", "Nur von", Kind::Member).hint("Leer: von allen"),
        ],
        place: Permissions::VIEW_CHANNEL
            .union(Permissions::READ_MESSAGE_HISTORY)
            .union(Permissions::MANAGE_MESSAGES),
        ..BASE
    },
    Action {
        key: "slowmode",
        name: "Kanal bremsen",
        text: "Legt die Pause zwischen zwei Nachrichten fest.",
        group: TEAM,
        module: Some("moderation"),
        fields: &[
            CHANNEL,
            number("seconds", "Sekunden", (0, 21_600), 10).hint("0 schaltet ab"),
        ],
        place: Permissions::VIEW_CHANNEL.union(Permissions::MANAGE_CHANNELS),
        ..BASE
    },
    Action {
        key: "lock",
        name: "Kanal sperren",
        text: "Nur Rollen mit eigener Erlaubnis können noch schreiben.",
        group: TEAM,
        module: Some("moderation"),
        fields: &[CHANNEL],
        place: Permissions::VIEW_CHANNEL.union(Permissions::MANAGE_CHANNELS),
        ..BASE
    },
    Action {
        key: "unlock",
        name: "Kanal freigeben",
        text: "Hebt die Sperre wieder auf.",
        group: TEAM,
        module: Some("moderation"),
        fields: &[CHANNEL],
        place: Permissions::VIEW_CHANNEL.union(Permissions::MANAGE_CHANNELS),
        ..BASE
    },
    Action {
        key: "warn",
        name: "Verwarnen",
        text: "Hält die Verwarnung fest und sagt es dem Mitglied.",
        group: TEAM,
        module: Some("moderation"),
        fields: &[MEMBER, text("reason", "Grund", 300).needed()],
        server: Permissions::MODERATE_MEMBERS,
        ..BASE
    },
    Action {
        key: "timeout",
        name: "Stummschalten",
        text: "Das Mitglied kann eine Weile weder schreiben noch sprechen.",
        group: TEAM,
        module: Some("moderation"),
        fields: &[
            MEMBER,
            Field {
                min: Some(60),
                max: Some(28 * DAY),
                value: Preset::Text("1h"),
                ..field("length", "Dauer", Kind::Duration)
                    .needed()
                    .hint(LENGTHS)
            },
            REASON,
        ],
        server: Permissions::MODERATE_MEMBERS,
        ..BASE
    },
    Action {
        key: "untimeout",
        name: "Stummschaltung aufheben",
        text: "Das Mitglied darf sofort wieder schreiben.",
        group: TEAM,
        module: Some("moderation"),
        fields: &[MEMBER, REASON],
        server: Permissions::MODERATE_MEMBERS,
        ..BASE
    },
    Action {
        key: "kick",
        name: "Kicken",
        text: "Wirft ein Mitglied vom Server. Es kann wieder beitreten.",
        group: TEAM,
        module: Some("moderation"),
        danger: true,
        fields: &[MEMBER, REASON],
        server: Permissions::KICK_MEMBERS,
        ..BASE
    },
    Action {
        key: "ban",
        name: "Bannen",
        text: "Sperrt ein Konto dauerhaft aus, auch wenn es schon weg ist.",
        group: TEAM,
        module: Some("moderation"),
        danger: true,
        fields: &[
            MEMBER,
            number("days", "Nachrichten der letzten Tage löschen", (0, 7), 0),
            REASON,
        ],
        server: Permissions::BAN_MEMBERS,
        ..BASE
    },
    Action {
        key: "unban",
        name: "Bann aufheben",
        text: "Die Person kann danach wieder beitreten.",
        group: TEAM,
        module: Some("moderation"),
        fields: &[
            field("member", "Nutzer-ID", Kind::Member)
                .needed()
                .hint("Nur die Nummer"),
            REASON,
        ],
        server: Permissions::BAN_MEMBERS,
        ..BASE
    },
    Action {
        key: "nick",
        name: "Spitznamen ändern",
        text: "Leer setzt ihn zurück.",
        group: TEAM,
        module: Some("moderation"),
        fields: &[MEMBER, text("name", "Neuer Name", 32)],
        server: Permissions::MANAGE_NICKNAMES,
        ..BASE
    },
    Action {
        key: "role-give",
        name: "Rolle geben",
        text: "Dauerhaft, bis sie jemand wieder nimmt.",
        group: PEOPLE,
        fields: &[MEMBER, ROLE],
        server: Permissions::MANAGE_ROLES,
        ..BASE
    },
    Action {
        key: "role-take",
        name: "Rolle nehmen",
        text: "Nimmt eine Rolle, auch eine auf Zeit.",
        group: PEOPLE,
        fields: &[MEMBER, ROLE],
        server: Permissions::MANAGE_ROLES,
        ..BASE
    },
    Action {
        key: "temprole",
        name: "Rolle auf Zeit geben",
        text: "Verschwindet nach der Dauer von selbst.",
        group: PEOPLE,
        module: Some("temproles"),
        running: true,
        fields: &[
            MEMBER,
            ROLE,
            Field {
                min: Some(60),
                max: Some(365 * DAY),
                value: Preset::Text("7d"),
                ..field("length", "Dauer", Kind::Duration)
                    .needed()
                    .hint(LENGTHS)
            },
        ],
        server: Permissions::MANAGE_ROLES,
        ..BASE
    },
    Action {
        key: "money",
        name: "Guthaben ändern",
        text: "Gibt oder nimmt Spielgeld oder setzt einen festen Stand.",
        group: PEOPLE,
        module: Some("economy"),
        fields: &[
            MEMBER,
            Field {
                options: &[
                    ("Dazugeben", "add"),
                    ("Abziehen", "take"),
                    ("Genau setzen", "set"),
                ],
                value: Preset::Text("add"),
                ..field("how", "Was", Kind::Choice).needed()
            },
            number("amount", "Betrag", (0, MAX_COINS as i64), 100),
        ],
        ..BASE
    },
    Action {
        key: "level",
        name: "Level setzen",
        text: "Die Punkte passen sich an.",
        group: PEOPLE,
        module: Some("levels"),
        fields: &[MEMBER, number("level", "Level", (0, 500), 1)],
        ..BASE
    },
    Action {
        key: "ticket-panel",
        name: "Schaltfläche für Tickets",
        text: "Sendet die Nachricht, über die Mitglieder Tickets öffnen.",
        group: SERVER,
        module: Some("tickets"),
        fields: &[
            CHANNEL,
            area("text", "Text darüber", 1000).hint("Leer: ein fertiger Text"),
        ],
        ..BASE
    },
    Action {
        key: "verify-panel",
        name: "Schaltfläche zum Bestätigen",
        text: "Sendet die Nachricht, über die sich neue Mitglieder bestätigen.",
        group: SERVER,
        module: Some("protection"),
        fields: &[CHANNEL],
        ..BASE
    },
    Action {
        key: "role-panel",
        name: "Rollen zum Anklicken",
        text: "Sendet bis zu fünf Rollen zur Auswahl. Mehr gehen in den Einstellungen.",
        group: SERVER,
        module: Some("reaction"),
        fields: &[
            CHANNEL,
            text("title", "Überschrift", 200).needed(),
            field(ROLES[0], "Erste Rolle", Kind::Role).needed().given(),
            field(ROLES[1], "Zweite Rolle", Kind::Role).given(),
            field(ROLES[2], "Dritte Rolle", Kind::Role).given(),
            field(ROLES[3], "Vierte Rolle", Kind::Role).given(),
            field(ROLES[4], "Fünfte Rolle", Kind::Role).given(),
            field("menu", "Als Auswahlmenü", Kind::Tick),
            field("single", "Nur eine Rolle zur selben Zeit", Kind::Tick),
        ],
        server: Permissions::MANAGE_ROLES,
        ..BASE
    },
    Action {
        key: "backup",
        name: "Sicherung anlegen",
        text: "Merkt sich Rollen, Kanäle und Rechte. Fünf Sicherungen bleiben.",
        group: SERVER,
        module: Some("backup"),
        server: Permissions::ADMINISTRATOR,
        ..BASE
    },
];
const LENGTHS: &str = "Zum Beispiel 30m, 2h, 3d oder 1w";

/// Warum eine Aktion nicht ging.
#[derive(Debug, PartialEq)]
pub enum Refused {
    /// Diese Aktion gibt es nicht.
    Unknown,
    /// Die Eingaben passen nicht, oder Discord lehnt ab.
    Bad(String),
    Forbidden(String),
    /// Der Bot läuft nicht, oder das Modul ist aus.
    Stopped(String),
    /// Discord antwortet nicht.
    Away(String),
}

impl From<String> for Refused {
    fn from(text: String) -> Self {
        Self::Bad(text)
    }
}

impl From<&str> for Refused {
    fn from(text: &str) -> Self {
        Self::Bad(text.into())
    }
}

/// Wer im Dashboard handelt.
pub struct Caller {
    /// So steht er im Protokoll und im Audit-Log.
    pub name: String,
    /// Nummer bei Discord, wenn es ein Gast ohne eigenes Konto ist.
    pub guest: Option<UserId>,
}

/// Eine Aktion mit Eingaben, deren Form stimmt.
pub struct Order {
    action: &'static Action,
    given: HashMap<&'static str, Given>,
}

#[derive(Clone, Debug, PartialEq)]
enum Given {
    Text(String),
    Number(i64),
    Tick,
    Channel(ChannelId),
    Role(RoleId),
}

impl Order {
    /// Prüft alles, was ohne Discord geht.
    pub fn read(bot: &Bot, key: &str, body: Map<String, Value>) -> Result<Self, Refused> {
        let action = ACTIONS.iter().find(|a| a.key == key);
        let action = action.ok_or(Refused::Unknown)?;
        if action.module.is_some_and(|module| !bot.has(module)) {
            let text = "Das Modul dafür ist bei diesem Bot nicht eingeschaltet.";
            return Err(Refused::Stopped(text.into()));
        }
        let known = |name: &String| action.fields.iter().any(|f| f.name == name.as_str());
        if body.keys().any(|name| !known(name)) {
            return Err("Unbekanntes Feld.".into());
        }
        let mut given = HashMap::new();
        for field in action.fields {
            let value = body.get(field.name).unwrap_or(&Value::Null);
            match field.read(value)? {
                Some(value) => drop(given.insert(field.name, value)),
                None if field.required => {
                    return Err(format!("„{}“ fehlt.", field.label).into());
                }
                None => {}
            }
        }
        let order = Self { action, given };
        if action.running && !is_running(bot) {
            let text = "Der Bot läuft gerade nicht. Starte ihn zuerst.";
            return Err(Refused::Stopped(text.into()));
        }
        Ok(order)
    }

    fn text(&self, name: &str) -> &str {
        match self.given.get(name) {
            Some(Given::Text(text)) => text,
            _ => "",
        }
    }

    fn number(&self, name: &str) -> Option<i64> {
        match self.given.get(name) {
            Some(Given::Number(n)) => Some(*n),
            _ => None,
        }
    }

    fn tick(&self, name: &str) -> bool {
        self.given.get(name) == Some(&Given::Tick)
    }

    fn channel(&self) -> Option<ChannelId> {
        match self.given.get("channel") {
            Some(Given::Channel(id)) => Some(*id),
            _ => None,
        }
    }

    fn role(&self, name: &str) -> Option<RoleId> {
        match self.given.get(name) {
            Some(Given::Role(id)) => Some(*id),
            _ => None,
        }
    }
}

fn is_running(bot: &Bot) -> bool {
    bot.view().status == Status::Online
}

/// Nummer bei Discord. Die beiden Ränder nimmt die Bibliothek nicht an.
fn id(text: &str) -> Option<u64> {
    text.parse().ok().filter(|id| *id != 0 && *id != u64::MAX)
}

impl Field {
    /// `None`: nicht ausgefüllt.
    fn read(&self, value: &Value) -> Result<Option<Given>, String> {
        let wrong = || format!("„{}“ ist ungültig.", self.label);
        if self.kind == Kind::Tick {
            return match value {
                Value::Null | Value::Bool(false) => Ok(None),
                Value::Bool(true) => Ok(Some(Given::Tick)),
                _ => Err(wrong()),
            };
        }
        let text = match value {
            Value::Null => return Ok(None),
            Value::String(text) => clean(text, self.kind == Kind::Area),
            // Eine Zahl darf auch als Zahl kommen, sonst ist alles Text.
            Value::Number(n) if self.kind == Kind::Number => n.to_string(),
            _ => return Err(wrong()),
        };
        if text.is_empty() {
            return Ok(None);
        }
        let most = self.most.unwrap_or(100);
        if text.chars().count() > most {
            let label = self.label;
            return Err(format!(
                "„{label}“ darf höchstens {most} Zeichen lang sein."
            ));
        }
        let fits =
            |n: &i64| self.min.is_none_or(|min| *n >= min) && self.max.is_none_or(|max| *n <= max);
        Ok(Some(match self.kind {
            Kind::Channel | Kind::Voice => {
                Given::Channel(ChannelId::new(id(&text).ok_or_else(wrong)?))
            }
            Kind::Role => Given::Role(RoleId::new(id(&text).ok_or_else(wrong)?)),
            Kind::Number => {
                let n = text.parse().map_err(|_| wrong())?;
                if !fits(&n) {
                    let (min, max) = (self.min.unwrap_or(0), self.max.unwrap_or(i64::MAX));
                    let label = self.label;
                    return Err(format!("„{label}“ muss zwischen {min} und {max} liegen."));
                }
                Given::Number(n)
            }
            Kind::Duration => {
                let n = seconds(&text).and_then(|n| i64::try_from(n).ok());
                let n = n.filter(fits).ok_or_else(|| {
                    let most = self.max.unwrap_or(0) / DAY;
                    let label = self.label;
                    format!("„{label}“: Schreib 30m, 2h, 3d oder 1w, höchstens {most} Tage.")
                })?;
                Given::Number(n)
            }
            Kind::Choice => {
                let fits = match self.source {
                    Source::Fixed => self.options.iter().any(|(_, key)| *key == text),
                    _ => id(&text).is_some(),
                };
                fits.then_some(Given::Text(text)).ok_or_else(wrong)?
            }
            _ => Given::Text(text),
        }))
    }
}

/// Ohne Steuerzeichen. Mehrere Zeilen gibt es nur in großen Feldern.
fn clean(text: &str, lines: bool) -> String {
    let text = text.replace("\r\n", "\n");
    let each = text.chars().map(|c| match c {
        '\n' if lines => '\n',
        '\n' | '\r' | '\t' => ' ',
        c => c,
    });
    let kept: String = each.filter(|c| *c == '\n' || !c.is_control()).collect();
    kept.trim().to_owned()
}

/// Der Server, wie Discord ihn gerade zeigt, und wer dort handelt.
pub struct Site<'a> {
    http: &'a Http,
    bot: &'a Arc<Bot>,
    me: UserId,
    guild: GuildId,
    info: PartialGuild,
    channels: Vec<GuildChannel>,
    own: Member,
    guest: Option<(Member, Rank)>,
    actor: Actor,
    name: String,
    /// Namen zu den Nummern, die in einer Antwort vorkommen.
    people: Mutex<HashMap<UserId, String>>,
}

fn is_missing(e: &serenity::Error) -> bool {
    matches!(e, serenity::Error::Http(HttpError::UnsuccessfulRequest(r))
        if r.status_code.as_u16() == 404)
}

impl<'a> Site<'a> {
    /// Fragt immer neu. Wer ein Recht gerade verloren hat, soll nichts mehr auslösen.
    pub async fn fetch(
        http: &'a Http,
        bot: &'a Arc<Bot>,
        me: UserId,
        guild: GuildId,
        caller: Caller,
    ) -> Result<Self, Refused> {
        let member = async {
            match caller.guest {
                Some(user) => http.get_member(guild, user).await.map(Some),
                None => Ok(None),
            }
        };
        let found = async {
            tokio::join!(
                http.get_guild(guild),
                http.get_channels(guild),
                http.get_member(guild, me),
                member,
            )
        };
        let away = |text: &str| Refused::Away(text.into());
        let found = tokio::time::timeout(Duration::from_secs(15), found).await;
        let found = found.map_err(|_| away("Discord antwortet gerade nicht."))?;
        let fail = |e| away(&describe(&e));
        let info = found.0.map_err(fail)?;
        let channels = found.1.map_err(fail)?;
        let own = found.2.map_err(fail)?;
        let member = match found.3 {
            Err(e) if is_missing(&e) => {
                let text = "Du bist nicht mehr auf diesem Server.";
                return Err(Refused::Forbidden(text.into()));
            }
            member => member.map_err(fail)?,
        };
        let guest = match member {
            None => None,
            Some(member) => {
                let rank = Rank::of(&info, &member).ok_or_else(|| {
                    let text = "Dir fehlt auf diesem Server das Recht „Server verwalten“.";
                    Refused::Forbidden(text.into())
                })?;
                Some((member, rank))
            }
        };
        let actor = match &guest {
            Some((member, rank)) => Actor::guest(member.user.id, &caller.name, *rank),
            None => Actor::account(&caller.name),
        };
        Ok(Self {
            http,
            bot,
            me,
            guild,
            info,
            channels,
            own,
            guest,
            actor,
            name: caller.name,
            people: Mutex::default(),
        })
    }

    fn places(&self) -> Places {
        // Von einem Kanal, den ein Gast nicht sieht, erfährt er auch hier nichts.
        let seen = self.channels.iter().filter(|c| self.sees(c)).cloned();
        let roles = self.info.roles.values().cloned().collect();
        let rank = self.guest.as_ref().map(|(_, rank)| *rank);
        Places::new(seen.collect(), roles, &self.own, self.guild, rank)
    }

    fn sees(&self, channel: &GuildChannel) -> bool {
        self.lacks(channel, Permissions::VIEW_CHANNEL).is_empty()
    }

    /// Was dem Gast in einem Kanal fehlt. Ein Konto des Dashboards darf, was der Bot darf.
    fn lacks(&self, channel: &GuildChannel, need: Permissions) -> Permissions {
        match &self.guest {
            Some((member, _)) => need - self.info.user_permissions_in(channel, member),
            None => Permissions::empty(),
        }
    }

    fn may(&self, need: Permissions) -> bool {
        let guest = self.guest.as_ref();
        guest.is_none_or(|(_, rank)| rank.may(need))
    }

    /// Ob es für den Gast überhaupt einen Kanal gibt, in dem das ginge.
    fn offers(&self, action: &Action) -> bool {
        let mut fields = action.fields.iter();
        let kind = fields.find(|f| f.name == "channel").map(|f| f.kind);
        let fits = |c: &&GuildChannel| kind.is_some_and(|kind| is_kind(c, kind));
        let mut fitting = self.channels.iter().filter(fits);
        self.may(action.server)
            && (kind.is_none() || fitting.any(|c| self.lacks(c, action.place).is_empty()))
    }

    /// Alles, was der Bot kann und die Person darf, mit Kanälen und Rollen zur Auswahl.
    pub fn list(&self) -> Value {
        let store = self.bot.store();
        let mut all = vec![];
        for action in ACTIONS {
            let is_on = action.module.is_none_or(|module| self.bot.has(module));
            if !is_on || !self.offers(action) {
                continue;
            }
            let mut shown = json!(action);
            let mut is_empty = false;
            for (i, field) in action.fields.iter().enumerate() {
                if field.source == Source::Fixed {
                    continue;
                }
                let drawn = field.source == Source::Drawn;
                let names = store.giveaways.names(self.guild, drawn).into_iter();
                let names = names.filter(|(id, _)| self.reaches(&store, *id)).take(25);
                let names: Vec<_> = names.map(|(id, prize)| [prize, id.to_string()]).collect();
                is_empty = names.is_empty();
                shown["fields"][i]["options"] = json!(names);
            }
            if !is_empty {
                all.push(shown);
            }
        }
        json!({ "actions": all, "places": self.places(), "online": is_running(self.bot) })
    }

    /// Ob ein Gewinnspiel in einem Kanal läuft, in dem die Person schreiben darf.
    fn reaches(&self, store: &Store, id: MessageId) -> bool {
        let channel = store.giveaways.channel(self.guild, id);
        channel.is_some_and(|channel| self.check(channel, Kind::Channel, POST).is_ok())
    }

    /// Prüft den Kanal für die Person und für den Bot.
    fn check(&self, id: ChannelId, kind: Kind, need: Permissions) -> Result<(), Refused> {
        let mut all = self.channels.iter();
        let found = all.find(|c| c.id == id && is_kind(c, kind) && self.sees(c));
        let channel = found.ok_or("Diesen Kanal gibt es nicht.")?;
        let missing = self.lacks(channel, need);
        if !missing.is_empty() {
            let missing = setup::spelled(missing);
            let text = format!("In diesem Kanal fehlt dir: {missing}.");
            return Err(Refused::Forbidden(text));
        }
        let missing = need - self.info.user_permissions_in(channel, &self.own);
        match missing.is_empty() {
            true => Ok(()),
            false => {
                let missing = setup::spelled(missing);
                Err(format!("In diesem Kanal fehlt dem Bot: {missing}.").into())
            }
        }
    }

    /// Prüft alles, was die Person auf diesem Server braucht, und führt die Aktion aus.
    pub async fn run(&self, order: Order) -> Result<String, Refused> {
        let action = order.action;
        if !self.may(action.server) {
            let text = format!(
                "Dir fehlt auf diesem Server: {}.",
                setup::spelled(action.server)
            );
            return Err(Refused::Forbidden(text));
        }
        if let Some(channel) = order.channel() {
            let mut fields = action.fields.iter();
            let kind = fields.find(|f| f.name == "channel").map(|f| f.kind);
            self.check(channel, kind.unwrap_or(Kind::Channel), action.place)?;
        } else if action.key == "question" {
            // Der eingestellte Kanal kann einer sein, den die Person nicht sieht.
            let channel = self.bot.store().daily.get(self.guild).channel;
            let missing = "Wähle einen Kanal, es ist noch keiner eingestellt.";
            let channel = channel.ok_or(missing)?;
            self.check(channel, Kind::Channel, action.place)?;
        }
        let places = self.places();
        for field in action.fields {
            let role = order.role(field.name);
            places.role(role)?;
            if field.assign {
                places.assignable(role).map_err(Refused::Forbidden)?;
            }
        }
        let here = Here::new(self.bot);
        let store = self.bot.store();
        // Nachrichten erscheinen in der Sprache des Servers, auch die Antwort.
        let task = speak(&store, Some(self.guild), async {
            let done = self.act(&store, &order, &places).await;
            let area = action.module.unwrap_or_default();
            let (name, who) = (action.name, &self.name);
            match &done {
                Ok(_) => {
                    let text = format!("Im Dashboard ausgelöst von {who}: {name}");
                    journal::note(Level::Info, area, &text);
                }
                Err(Refused::Bad(why) | Refused::Away(why)) => {
                    let text = format!("Im Dashboard ausgelöst von {who}: {name}. {why}");
                    journal::note(Level::Warn, area, &text);
                }
                Err(_) => {}
            }
            done
        });
        let done = journal::within(Some(here), task).await?;
        Ok(self.readable(&done))
    }

    async fn act(&self, store: &Store, order: &Order, places: &Places) -> Result<String, Refused> {
        let (http, guild, actor) = (self.http, self.guild, &self.actor);
        let scene = Scene {
            http,
            me: self.me,
            guild,
            actor,
        };
        let reason = order.text("reason");
        // Nur Aktionen ohne Kanal kommen ohne ihn aus.
        let channel = order.channel().unwrap_or_default();
        let sent = |done: serenity::Result<_>| match done {
            Ok(_) => Ok(say!("In <#{channel}> gesendet." | "Sent in <#{channel}>.")),
            Err(e) => Err(Refused::Bad(describe(&e))),
        };
        Ok(match order.action.key {
            "message" => {
                let message = self.message(order, channel)?;
                sent(channel.send_message(http, message).await)?
            }
            "rules" => {
                let rules = basic::rules(self.bot);
                let rules = rules.ok_or("Es sind noch keine Regeln hinterlegt.")?;
                let message = kit::message("").embed(rules);
                sent(channel.send_message(http, message).await)?
            }
            "sticky-on" => sticky::put(store, guild, channel, Some(order.text("text")))?,
            "sticky-off" => sticky::put(store, guild, channel, None)?,
            "speak" => self.speak(store, channel, order.text("text")).await?,
            "poll" => {
                let answers: Vec<_> = order.text("answers").lines().map(str::trim).collect();
                let answers: Vec<_> = answers.into_iter().filter(|a| !a.is_empty()).collect();
                let (most, longest) = (poll::MAX_ANSWERS, usize::from(poll::MAX_ANSWER));
                if answers.len() > most || answers.iter().any(|a| a.chars().count() > longest) {
                    let text = format!("Höchstens {most} Antworten mit je {longest} Zeichen.");
                    return Err(text.into());
                }
                let hours = order.number("hours").unwrap_or(24);
                let (question, multiple) = (order.text("question"), order.tick("multiple"));
                let poll = poll::poll(question, &answers, hours, multiple)?;
                let message = CreateMessage::new().poll(poll);
                sent(channel.send_message(http, message).await)?
            }
            "giveaway-start" => {
                let new = giveaway::New {
                    channel,
                    prize: order.text("prize"),
                    minutes: order.number("length").unwrap_or(0) / 60,
                    winners: order.number("winners").unwrap_or(1),
                    needs: giveaway::Needs {
                        role: order.role("role"),
                        ..Default::default()
                    },
                };
                giveaway::start(http, &store.giveaways, guild, new).await?;
                say!(
                    "Das Gewinnspiel läuft in <#{channel}>."
                        | "The giveaway is running in <#{channel}>."
                )
            }
            key @ ("giveaway-end" | "giveaway-reroll") => {
                let missing = "Dieses Gewinnspiel gibt es nicht.";
                let id = id(order.text("giveaway")).map(MessageId::new);
                let id = id.filter(|id| self.reaches(store, *id)).ok_or(missing)?;
                if key == "giveaway-end" {
                    if !store.giveaways.end(guild, id) {
                        return Err(missing.into());
                    }
                    super::tr("Das Gewinnspiel wird jetzt ausgelost.").into()
                } else {
                    giveaway::reroll(http, &store.giveaways, guild, id).await?;
                    super::tr("Neu ausgelost.").into()
                }
            }
            key @ ("quiz" | "hangman" | "number") => {
                let max = order.number("max").unwrap_or(100);
                games::start(http, store, channel, key, max).await?;
                say!("Das Spiel läuft in <#{channel}>." | "The game is running in <#{channel}>.")
            }
            "question" => {
                let done = daily::ask(http, store, guild, order.channel()).await;
                let channel = done.map_err(|failed| failed.text())?;
                say!("Gestellt in <#{channel}>." | "Asked in <#{channel}>.")
            }
            "event" => {
                let new = events::New {
                    channel,
                    by: actor.id,
                    title: order.text("title"),
                    text: order.text("text"),
                    at: order.text("when"),
                    max: order.number("seats"),
                };
                events::create(http, store, guild, new).await?
            }
            "clear" => {
                let from = match order.text("member") {
                    "" => None,
                    raw => Some(self.find(raw).await?),
                };
                let what = (order.number("count").unwrap_or(1), from);
                let before = MessageId::new(snowflake(now() + 1));
                moderation::clear(http, channel, actor, what, before).await?
            }
            "slowmode" => {
                let seconds = order.number("seconds").unwrap_or(0);
                scene.slowmode(channel, seconds).await?
            }
            key @ ("lock" | "unlock") => scene.lock(channel, key == "lock").await?,
            "warn" => {
                let user = self.member(order).await?.user.id;
                scene.warn(self.bot, &self.info.name, user, reason).await?
            }
            key @ ("timeout" | "untimeout") => {
                let user = self.member(order).await?.user.id;
                // Die Uhr des Rechners darf ein paar Minuten vorgehen.
                let minutes = order.number("length").unwrap_or(0) / 60;
                let minutes = (key == "timeout").then_some(minutes.min(28 * 24 * 60 - 5));
                let what = (minutes, reason);
                moderation::timeout(http, self.me, guild, actor, user, what, now() as i64).await?
            }
            "kick" => {
                scene
                    .kick(self.member(order).await?.user.id, reason)
                    .await?
            }
            "ban" => {
                let user = self.find(order.text("member")).await?;
                let days = order.number("days").unwrap_or(0);
                scene.ban(user, days, reason).await?
            }
            "unban" => {
                let user = id(order.text("member"));
                let user = user.ok_or("Die Nutzer-ID ist ungültig.")?;
                scene.unban(UserId::new(user), reason).await?
            }
            "nick" => {
                let user = self.member(order).await?.user.id;
                scene.nick(user, order.text("name")).await?
            }
            key @ ("role-give" | "role-take") => self.role(store, order, key).await?,
            "temprole" => {
                let member = self.member(order).await?;
                self.not_me(member.user.id)?;
                let role = order.role("role").unwrap_or_default();
                let length = order.number("length").unwrap_or(60).max(60) as u64;
                temproles::give(http, store, guild, actor, &member, role, length).await?
            }
            "money" => {
                let user = self.member(order).await?.user.id;
                let amount = order.number("amount").unwrap_or(0).max(0) as u64;
                store.economy.with(guild, |e| {
                    let coins = match order.text("how") {
                        "add" => e.coins(user).saturating_add(amount),
                        "take" => e.coins(user).saturating_sub(amount),
                        _ => amount,
                    };
                    e.set(user, coins)
                })
            }
            "level" => {
                let user = self.member(order).await?.user.id;
                let level = order.number("level").unwrap_or(0).max(0) as u32;
                store.levels.with(guild, |l| l.set(user, level))
            }
            "ticket-panel" => {
                if !tickets::is_ready(store, guild) {
                    return Err(
                        "Lege zuerst in den Einstellungen die Rolle deines Teams fest.".into(),
                    );
                }
                tickets::send_panel(store, http, guild, channel, order.text("text")).await?;
                say!("In <#{channel}> gesendet." | "Sent in <#{channel}>.")
            }
            "verify-panel" => {
                if !protection::is_ready(store, guild) {
                    return Err(
                        "Lege zuerst in den Einstellungen die Rolle nach der Bestätigung fest."
                            .into(),
                    );
                }
                protection::send_panel(store, http, guild, channel).await?;
                say!("In <#{channel}> gesendet." | "Sent in <#{channel}>.")
            }
            "role-panel" => {
                let form = json!({
                    "title": order.text("title"),
                    "channel": channel,
                    "roles": ROLES.iter().filter_map(|name| order.role(name)).collect::<Vec<_>>(),
                    "menu": order.tick("menu"),
                    "single": order.tick("single"),
                });
                let form = serde_json::from_value(form).map_err(|_| "Ungültige Eingaben.")?;
                super::panels::apply(store, http, guild, form, places).await?;
                say!("In <#{channel}> gesendet." | "Sent in <#{channel}>.")
            }
            "backup" => backup::create(http, store, guild).await?,
            _ => return Err(Refused::Unknown),
        })
    }

    fn message(&self, order: &Order, channel: ChannelId) -> Result<CreateMessage, Refused> {
        let (label, url) = (order.text("label"), order.text("link"));
        let link = Link {
            label: label.into(),
            url: url.into(),
        };
        let has_link = !label.is_empty() || !url.is_empty();
        let draft = Draft {
            text: order.text("text").into(),
            title: order.text("title").into(),
            colour: order.text("colour").into(),
            image: order.text("image").into(),
            links: has_link.then_some(link).into_iter().collect(),
            ..Default::default()
        };
        let draft = draft.checked()?;
        if [&draft.text, &draft.title, &draft.image]
            .iter()
            .all(|t| t.is_empty())
        {
            return Err("Schreib einen Text, eine Überschrift oder nimm ein Bild.".into());
        }
        // Die Zahl der Mitglieder kennt nur ein laufender Bot.
        let ctx = self.bot.store().live();
        let members = ctx.and_then(|c| c.cache.guild(self.guild).map(|g| g.member_count));
        let built = draft.build(&Values {
            server: self.info.name.clone(),
            members: members.unwrap_or(0),
            channel: Some(channel),
            now: now(),
            ..Default::default()
        });
        let everyone = order.tick("everyone");
        if built.embed.is_some() {
            self.check(channel, Kind::Channel, Permissions::EMBED_LINKS)?;
        }
        let mut content = built.content;
        if everyone {
            self.check(channel, Kind::Channel, Permissions::MENTION_EVERYONE)?;
            content = super::shorten(&format!("@everyone {content}"), 2000);
        }
        // Ohne den Haken bleibt auch ein getipptes @everyone nur Text.
        let mentions = CreateAllowedMentions::new().everyone(everyone);
        let mut message = kit::message(content)
            .components(built.rows)
            .allowed_mentions(mentions);
        if let Some(embed) = built.embed {
            message = message.embed(embed);
        }
        Ok(message)
    }

    /// Der Text geht über die Standardeingabe an die Sprachausgabe, nie in einen Befehl.
    async fn speak(
        &self,
        store: &Store,
        channel: ChannelId,
        text: &str,
    ) -> Result<String, Refused> {
        let stopped = || Refused::Stopped("Der Bot läuft gerade nicht. Starte ihn zuerst.".into());
        let ctx = store.live().ok_or_else(stopped)?;
        let (bot, guild, text) = (self.bot.clone(), self.guild, text.to_owned());
        let task = async move { rooms::read_aloud(&ctx, &bot, guild, channel, &text).await };
        let mut task = tokio::spawn(speak_in(spoken(), task));
        match tokio::time::timeout(SPEAK, &mut task).await {
            Ok(Ok(done)) => done?,
            Ok(Err(_)) => return Err("Interner Fehler.".into()),
            // Ein langer Text oder eine Warteschlange läuft weiter.
            Err(_) => {}
        }
        Ok(say!(
            "🔊 Vorgelesen in <#{channel}>." | "🔊 Read aloud in <#{channel}>."
        ))
    }

    async fn role(&self, store: &Store, order: &Order, key: &str) -> Result<String, Refused> {
        let member = self.member(order).await?;
        let (user, role) = (member.user.id, order.role("role").unwrap_or_default());
        self.not_me(user)?;
        let why = Some(self.actor.audit(key, ""));
        let (http, guild, why) = (self.http, self.guild, why.as_deref());
        let gives = key == "role-give";
        let done = match gives {
            true => http.add_member_role(guild, user, role, why).await,
            false => http.remove_member_role(guild, user, role, why).await,
        };
        done.map_err(|e| describe(&e))?;
        // Von Hand vergeben oder genommen gilt vor der Zeit.
        temproles::forget_role(store, guild, user, role);
        Ok(match gives {
            true => say!("<@{user}> hat jetzt <@&{role}>." | "<@{user}> now has <@&{role}>."),
            false => {
                say!("<@{user}> hat <@&{role}> nicht mehr." | "<@{user}> no longer has <@&{role}>.")
            }
        })
    }

    fn not_me(&self, user: UserId) -> Result<(), Refused> {
        match user == self.me {
            true => Err("Den Bot selbst änderst du besser in Discord.".into()),
            false => Ok(()),
        }
    }

    async fn member(&self, order: &Order) -> Result<Member, Refused> {
        let user = self.find(order.text("member")).await?;
        match self.http.get_member(self.guild, user).await {
            Ok(member) => {
                self.remember(&member);
                Ok(member)
            }
            Err(e) if is_missing(&e) => Err("Diese Person ist nicht auf dem Server.".into()),
            Err(e) => Err(describe(&e).into()),
        }
    }

    fn remember(&self, member: &Member) {
        let name = member.display_name().to_owned();
        lock(&self.people).insert(member.user.id, name);
    }

    /// Eine Nummer oder ein Benutzername. Namen gelten nur genau, ähnliche träfen
    /// womöglich die falsche Person.
    async fn find(&self, raw: &str) -> Result<UserId, Refused> {
        let number = raw.trim_start_matches("<@").trim_start_matches('!');
        if let Some(id) = id(number.trim_end_matches('>')) {
            return Ok(UserId::new(id));
        }
        let name = raw.trim_start_matches('@').to_lowercase();
        let found = self.http.search_guild_members(self.guild, &name, Some(10));
        let found = found.await.map_err(|e| describe(&e))?;
        let member = found.into_iter().find(|m| m.user.name == name);
        let member = member.ok_or(
            "Dieses Mitglied gibt es nicht. Nimm die Nutzer-ID oder den genauen Benutzernamen.",
        )?;
        self.remember(&member);
        Ok(member.user.id)
    }

    /// Macht aus Erwähnungen Namen, denn das Dashboard zeigt nur Text.
    fn readable(&self, text: &str) -> String {
        let people = lock(&self.people);
        let name = |inner: &str| -> Option<String> {
            if let Some(role) = inner.strip_prefix("@&") {
                let role = self.info.roles.get(&RoleId::new(id(role)?))?;
                return Some(format!("@{}", role.name));
            }
            if let Some(user) = inner.strip_prefix('@') {
                let known = people.get(&UserId::new(id(user)?)).cloned();
                return Some(known.unwrap_or_else(|| user.to_owned()));
            }
            if let Some(channel) = inner.strip_prefix('#') {
                let channel = id(channel)?;
                let channel = self.channels.iter().find(|c| c.id.get() == channel)?;
                return Some(format!("#{}", channel.name));
            }
            let at = inner.strip_prefix("t:")?.split(':').next()?;
            Some(moment(at.parse().ok()?))
        };
        replace(text, name)
    }
}

fn replace(text: &str, name: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find('>').unwrap_or(0);
        match (end > 0).then(|| name(&rest[1..end])).flatten() {
            Some(name) => {
                out.push_str(&name);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "")
}

/// Zeitpunkt in deutscher Zeit.
fn moment(at: u64) -> String {
    let local = at.min(1 << 40) as i64 + berlin(at.min(1 << 40));
    let (day, month, year) = date(local.div_euclid(DAY));
    let minutes = local.rem_euclid(DAY) / 60;
    let (hour, minute) = (minutes / 60, minutes % 60);
    format!("{day:02}.{month:02}.{year} {hour:02}:{minute:02}")
}

fn is_kind(channel: &GuildChannel, kind: Kind) -> bool {
    match kind {
        Kind::Voice => channel.kind == ChannelType::Voice,
        _ => matches!(channel.kind, ChannelType::Text | ChannelType::News),
    }
}

/// Kleinste Nummer, die Discord zu dieser Sekunde vergibt.
fn snowflake(at: u64) -> u64 {
    ((at * 1000).saturating_sub(EPOCH) << 22).max(1)
}

#[cfg(test)]
mod tests;
