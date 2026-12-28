//! Sprache je Server. Deutsch steht im Quelltext, Englisch daneben (`say!`) oder in der
//! Liste `english::WORDS` (`tr`).
//!
//! Welche gilt, haengt an der laufenden Aufgabe: Jedes Ereignis eines Servers laeuft in
//! `speak`. Ausserhalb davon, etwa im Dashboard, bleibt es bei Deutsch.

use std::{collections::HashMap, future::Future, sync::LazyLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use serenity::all::GuildId;

use serenity::all::CreateCommand;

use super::{english::WORDS, kit::Guilds, Store};
use crate::journal;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    German,
    English,
}

impl Language {
    pub fn other(self) -> Self {
        match self {
            Self::German => Self::English,
            Self::English => Self::German,
        }
    }
}

pub type Data = Guilds<Language>;

tokio::task_local! {
    static SPOKEN: Language;
}

static ENGLISH: LazyLock<HashMap<&'static str, &'static str>> =
    LazyLock::new(|| WORDS.iter().copied().collect());

/// Sprache der laufenden Aufgabe.
pub fn spoken() -> Language {
    SPOKEN.try_with(|l| *l).unwrap_or_default()
}

pub fn is_english() -> bool {
    spoken() == Language::English
}

/// Ein fester Text in der Sprache des Servers.
pub fn tr(text: &'static str) -> &'static str {
    match is_english() {
        true => ENGLISH.get(text).copied().unwrap_or(text),
        false => text,
    }
}

/// Ein eigener Text oder der Vorschlag in der Sprache des Servers. Auch ein gespeicherter
/// Vorschlag wechselt die Sprache mit.
pub fn or_default<'a>(own: &'a str, default: &'static str) -> &'a str {
    let text = own.trim();
    let same = text.is_empty() || text == default || ENGLISH.get(default) == Some(&text);
    match same {
        true => tr(default),
        false => own,
    }
}

/// Fuehrt eine Aufgabe in der Sprache dieses Servers aus. Ohne Server auf Deutsch.
pub async fn speak<T>(store: &Store, guild: Option<GuildId>, task: impl Future<Output = T>) -> T {
    let language = guild.map_or(Language::German, |g| store.language.get(g));
    let here = journal::here().map(|here| here.on(guild));
    SPOKEN.scope(language, journal::within(here, task)).await
}

/// Fuer eine Aufgabe, die eigenstaendig weiterlaeuft. Sie gehoert weiter zu demselben Bot.
pub fn speak_in<T>(language: Language, task: impl Future<Output = T>) -> impl Future<Output = T> {
    SPOKEN.scope(language, journal::within(journal::here(), task))
}

/// Das Dashboard ist immer deutsch, gleich, wer den Text ausgeloest hat.
pub fn in_german<T>(make: impl FnOnce() -> T) -> T {
    SPOKEN.sync_scope(Language::German, make)
}

/// Baut etwas in der Sprache dieses Servers, etwa eine Nachricht aus dem Dashboard.
pub fn within<T>(store: &Store, guild: GuildId, make: impl FnOnce() -> T) -> T {
    SPOKEN.sync_scope(store.language.get(guild), make)
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    language: Language,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    Form {
        language: store.language.get(guild),
    }
}

pub fn apply(store: &Store, guild: GuildId, form: Form) {
    store.language.with(guild, |own| *own = form.language);
}

/// Namen von Angaben und Auswahlwerten, die auf Deutsch in den Befehlen stehen.
const NAMES: &[(&str, &str)] = &[
    ("0 = unbegrenzt", "0 = unlimited"),
    ("Antwort", "Answer"),
    ("Einschalten?", "Turn on?"),
    ("KI-Chat", "AI chat"),
    (
        "Meldung beim Aufstieg (Server verwalten)",
        "Message on level-up (Manage Server)",
    ),
    ("Protokollieren?", "Log it?"),
    ("Support-Tickets", "Support tickets"),
    ("Twitch-Kanal", "Twitch channel"),
    ("YouTube-Kanal", "YouTube channel"),
    ("alle", "every"),
    ("an", "on"),
    ("antwort", "answer"),
    ("anzahl", "count"),
    ("art", "kind"),
    ("ausloeser", "trigger"),
    ("beitritte", "joins"),
    ("bekommst", "get"),
    ("beschreibung", "description"),
    ("bild", "image"),
    ("farbe", "colour"),
    ("pause", "pause"),
    ("privat", "private"),
    ("bereich", "area"),
    ("betrag", "amount"),
    ("bis", "up_to"),
    ("bonusrolle", "bonus_role"),
    ("datei", "file"),
    ("dauer", "duration"),
    ("effekt", "effect"),
    ("einsatz", "bet"),
    ("einzeln", "single"),
    ("erlaubt", "allowed"),
    ("feld", "field"),
    ("frage", "question"),
    ("genau", "exact"),
    ("gewinner", "winners"),
    ("gibst", "give"),
    ("grund", "reason"),
    ("hoehen", "treble"),
    ("kanal", "channel"),
    ("karte", "card"),
    ("kategorie", "category"),
    ("kontoalter", "account_age"),
    ("liste", "words"),
    ("loeschen", "delete"),
    ("mehrfach", "multiple"),
    ("minuten", "minutes"),
    ("mitglied", "member"),
    ("modell", "model"),
    ("modus", "mode"),
    ("monat", "month"),
    ("nachricht_id", "message_id"),
    ("nummer", "number"),
    ("plaetze", "seats"),
    ("preis", "prize"),
    ("protokoll", "log"),
    ("prozent", "percent"),
    ("quelle", "source"),
    ("rolle", "role"),
    ("seite", "side"),
    ("seiten", "sides"),
    ("sekunden", "seconds"),
    ("sprache", "language"),
    ("stelle", "position"),
    ("sterne", "stars"),
    ("strafe", "penalty"),
    ("stunden", "hours"),
    ("tag", "day"),
    ("tage", "days"),
    ("thema", "topic"),
    ("verwerfen", "discard"),
    ("wann", "when"),
];

/// Englische Fassung. Eine Zahl am Ende bleibt stehen: `rolle2` wird `role2`.
fn english(text: &str) -> Option<String> {
    let known = |text: &str| {
        let name = || NAMES.iter().find(|(de, _)| *de == text).map(|(_, en)| *en);
        ENGLISH.get(text).copied().or_else(name)
    };
    let base = text.trim_end_matches(|c: char| c.is_ascii_digit());
    let numbered = || {
        let stem = base.trim_end();
        Some(format!("{}{}", known(stem)?, &text[stem.len()..]))
    };
    known(text).map(str::to_owned).or_else(numbered)
}

/// Befehle zum Anmelden bei Discord, mit englischen Fassungen.
pub fn localized(commands: &[CreateCommand]) -> Value {
    let mut all = serde_json::json!(commands);
    all.as_array_mut().into_iter().flatten().for_each(localize);
    all
}

/// Ergaenzt die englischen Fassungen in Befehlen. Discord zeigt sie allen, die ihr Discord
/// auf Englisch gestellt haben.
fn localize(command: &mut Value) {
    // Im Shop ist es ein Preis, beim Gewinnspiel der Gewinn.
    let price = command["description"] == "Was es kostet";
    let Value::Object(own) = command else {
        return;
    };
    for key in ["name", "description"] {
        let found = own.get(key).and_then(Value::as_str).and_then(english);
        let found = found.map(|text| match price && key == "name" {
            true => "price".into(),
            false => text,
        });
        if let Some(text) = found {
            let both = serde_json::json!({"en-US": text, "en-GB": text});
            own.insert(format!("{key}_localizations"), both);
        }
    }
    for key in ["options", "choices"] {
        if let Some(Value::Array(all)) = own.get_mut(key) {
            all.iter_mut().for_each(localize);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, fs, path::Path};

    use super::*;
    use crate::{
        discord::commands,
        manager::{Bot, MODULES},
    };

    /// Angaben, die auf Englisch genauso heißen.
    const SAME: &str = "text name link start bass level role url id album emoji filter hangman \
                        slowed nightcore timeout 8d private rolepanel titel";

    fn all_commands() -> Value {
        localized(&commands(&Bot::for_test(&MODULES)))
    }

    /// Alle Befehle, Unterbefehle, Angaben und Auswahlwerte.
    fn each(value: &Value, f: &mut impl FnMut(&Value)) {
        f(value);
        for key in ["options", "choices"] {
            for inner in value[key].as_array().into_iter().flatten() {
                each(inner, f);
            }
        }
    }

    #[test]
    fn every_command_is_described_in_english() {
        let same: HashSet<_> = SAME.split_whitespace().collect();
        let mut missing = vec![];
        for command in all_commands().as_array().unwrap() {
            each(command, &mut |v| {
                let text = v["description"].as_str().unwrap_or_default();
                if !text.is_empty() && v["description_localizations"]["en-US"].is_null() {
                    missing.push(text.to_owned());
                }
                // Befehle und Unterbefehle heißen auf Deutsch schon englisch.
                let is_command = v["type"].is_null() && v["value"].is_null()
                    || v["type"].as_u64().is_some_and(|t| t <= 2);
                let name = v["name"].as_str().unwrap();
                if !is_command && !same.contains(name) && v["name_localizations"].is_null() {
                    missing.push(name.to_owned());
                }
            });
        }
        assert!(missing.is_empty(), "{missing:#?}");
    }

    #[test]
    fn english_commands_respect_discord_limits() {
        for command in all_commands().as_array().unwrap() {
            each(command, &mut |v| {
                let text = v["description_localizations"]["en-US"].as_str();
                assert!(text.is_none_or(|t| (1..=100).contains(&t.chars().count())));
                if let Some(name) = v["name_localizations"]["en-US"].as_str() {
                    assert!(name.chars().count() <= 100);
                    let simple = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
                    let is_option = v["value"].is_null() && v["type"].as_u64() != Some(3)
                        || !v["description"].is_null();
                    assert!(
                        !is_option || name.len() <= 32 && name.chars().all(simple),
                        "{name}"
                    );
                }
                // Zwei Angaben eines Befehls dürfen auf Englisch nicht gleich heißen.
                let options = v["options"].as_array().into_iter().flatten();
                let mut names = HashSet::new();
                for option in options {
                    let name = option["name_localizations"]["en-US"].as_str();
                    let name = name.or(option["name"].as_str()).unwrap();
                    assert!(names.insert(name.to_owned()), "{name}");
                }
            });
            assert!(command.to_string().len() < 60_000);
        }
    }

    /// Dateien und Listen, deren Texte erst zur Laufzeit zu `tr` kommen.
    const LISTS: [(&str, &str); 28] = [
        ("basic.rs", "HELP"),
        ("menu.rs", "AREAS"),
        ("cards.rs", "RARITIES"),
        ("community.rs", "MONTHS"),
        ("economy.rs", "JOBS"),
        ("games.rs", "ANSWERS"),
        ("games.rs", "GONE"),
        ("logs.rs", "KINDS"),
        ("protection.rs", "ANIMALS"),
        ("setup.rs", "STEPS"),
        ("setup.rs", "NAMES"),
        ("setup.rs", "DENIED"),
        ("stats.rs", "COUNTERS"),
        ("welcome.rs", "DEFAULT"),
        ("welcome.rs", "BYE"),
        ("levels.rs", "DEFAULT"),
        ("net.rs", "UNREACHABLE"),
        ("music.rs", "NOTHING_PLAYS"),
        ("music.rs", "NOT_DJ"),
        ("music/audio.rs", "LEVELS"),
        ("music/audio.rs", "EFFECTS"),
        ("music/player.rs", "NAMES"),
        ("music/sources.rs", "UNWRITABLE"),
        ("music/sources.rs", "NOTHING"),
        ("music/sources/ytdlp.rs", "MISSING"),
        ("music/sources/ytdlp.rs", "FAILED"),
        ("protection.rs", "PUNISHMENTS"),
        ("automod.rs", "KINDS"),
    ];

    fn sources(dir: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(fs::read_to_string(path).unwrap());
            }
        }
    }

    /// Text ab dem Anführungszeichen, wie der Compiler ihn liest.
    fn literal(code: &str) -> String {
        let mut out = String::new();
        let mut rest = code.chars().peekable();
        while let Some(c) = rest.next() {
            match c {
                '"' => break,
                '\\' => match rest.next() {
                    Some('n') => out.push('\n'),
                    Some('\n') => while rest.next_if(|c| c.is_whitespace()).is_some() {},
                    Some(c) => out.push(c),
                    None => {}
                },
                c => out.push(c),
            }
        }
        out
    }

    #[test]
    fn every_text_in_the_code_has_a_translation() {
        let mut all = vec![];
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        sources(&root.join("src/discord"), &mut all);
        let mut seen = 0;
        let mut missing = vec![];
        for code in &all {
            let code = code.split("#[cfg(test)]\nmod tests").next().unwrap();
            let parts: Vec<_> = code.split("tr(").collect();
            for pair in parts.windows(2) {
                // `push_str(` und Ähnliches sind andere Aufrufe.
                let own = |c: char| c.is_alphanumeric() || c == '_';
                if pair[0].ends_with(own) {
                    continue;
                }
                let part = pair[1];
                let Some(start) = part.trim_start().strip_prefix('"') else {
                    continue;
                };
                seen += 1;
                let text = literal(start);
                if !ENGLISH.contains_key(text.as_str()) {
                    missing.push(text);
                }
            }
        }
        assert!(seen > 500, "{seen}");
        assert!(missing.is_empty(), "{missing:#?}");
    }

    #[test]
    fn help_menu_and_lists_have_a_translation() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/discord");
        for (file, list) in LISTS {
            let code = fs::read_to_string(root.join(file))
                .unwrap()
                .replace("\r\n", "\n");
            let start = code.find(&format!("const {list}: ")).expect(list);
            let mut rest = &code[start..];
            rest = &rest[..=rest.find(";\n").unwrap()];
            let mut count = 0;
            while let Some(at) = rest.find('"') {
                let text = literal(&rest[at + 1..]);
                let raw = rest[at + 1..].replace("\\\"", "__");
                rest = &rest[at + 1 + raw.find('"').unwrap() + 1..];
                count += 1;
                // Kennungen und Symbole brauchen keine Übersetzung.
                let key = text
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
                let words = text.chars().any(char::is_alphabetic);
                assert!(
                    key || !words || ENGLISH.contains_key(text.as_str()),
                    "{file}: {text}"
                );
            }
            assert!(count > 0, "{file}: {list}");
        }
    }

    #[test]
    fn translations_keep_placeholders_and_formatting() {
        let marks = |text: &str| {
            let text = text
                .replace("{random:", "{zufall:")
                .replace("{count}", "{anzahl}");
            let mut found: Vec<_> = text.split('{').skip(1).map(str::to_owned).collect();
            found
                .iter_mut()
                .for_each(|p| p.truncate(p.find('}').unwrap_or(0)));
            found.sort();
            (
                found,
                text.matches("**").count(),
                text.matches('\n').count(),
            )
        };
        for (german, english) in WORDS {
            assert_eq!(marks(german), marks(english), "{german}");
            assert!(!english.is_empty());
        }
        assert_eq!(ENGLISH.len(), WORDS.len(), "doppelter Eintrag");
    }

    #[tokio::test]
    async fn each_server_has_its_own_language() {
        let bot = Bot::for_test(&[]);
        let store = bot.store();
        let (a, b) = (GuildId::new(1), GuildId::new(2));
        apply(
            &store,
            b,
            Form {
                language: Language::English,
            },
        );
        let say = || async { (tr("Regeln"), say!("{} Titel" | "{} titles", 3)) };
        assert_eq!(
            speak(&store, Some(a), say()).await,
            ("Regeln", "3 Titel".into())
        );
        assert_eq!(
            speak(&store, Some(b), say()).await,
            ("Rules", "3 titles".into())
        );
        assert_eq!(speak(&store, None, say()).await.0, "Regeln");
        assert_eq!(within(&store, b, || tr("Regeln")), "Rules");
        assert_eq!(tr("Regeln"), "Regeln");
        // Ein gespeicherter Vorschlag wechselt mit, ein eigener Text nicht.
        let shown = |text: &'static str| within(&store, b, || or_default(text, "Regeln"));
        assert_eq!(
            (shown(""), shown("Regeln"), shown("Meine")),
            ("Rules", "Rules", "Meine")
        );
    }
}
