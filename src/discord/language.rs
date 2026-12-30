//! Sprache je Server. Deutsch steht im Quelltext, Englisch daneben (`say!`) oder in der
//! Liste `english::WORDS` (`tr`), alle anderen Sprachen in `words/`.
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
    Spanish,
    French,
    Portuguese,
    Russian,
    Chinese,
    Hindi,
    Arabic,
    Bengali,
    Indonesian,
}

impl Language {
    pub const ALL: [Self; 11] = [
        Self::German,
        Self::English,
        Self::Spanish,
        Self::French,
        Self::Portuguese,
        Self::Russian,
        Self::Chinese,
        Self::Hindi,
        Self::Arabic,
        Self::Bengali,
        Self::Indonesian,
    ];

    /// Der eigene Name, wie ihn jede Person in ihrer Sprache erkennt.
    pub fn label(self) -> &'static str {
        match self {
            Self::German => "Deutsch",
            Self::English => "English",
            Self::Spanish => "Español",
            Self::French => "Français",
            Self::Portuguese => "Português (Brasil)",
            Self::Russian => "Русский",
            Self::Chinese => "简体中文",
            Self::Hindi => "हिन्दी",
            Self::Arabic => "العربية",
            Self::Bengali => "বাংলা",
            Self::Indonesian => "Bahasa Indonesia",
        }
    }

    /// Wie die Sprache bei Discord heisst. Arabisch und Bengalisch gibt es dort nicht, die
    /// Befehle heissen dann, wie sie fuer das eingestellte Discord heissen.
    fn locales(self) -> &'static [&'static str] {
        match self {
            Self::German | Self::Arabic | Self::Bengali => &[],
            Self::English => &["en-US", "en-GB"],
            Self::Spanish => &["es-ES", "es-419"],
            Self::French => &["fr"],
            Self::Portuguese => &["pt-BR"],
            Self::Russian => &["ru"],
            Self::Chinese => &["zh-CN"],
            Self::Hindi => &["hi"],
            Self::Indonesian => &["id"],
        }
    }

    /// Zeilen aus deutschem Text, Tabulator und Uebersetzung. `say!` liest dieselben Dateien.
    fn list(self) -> &'static str {
        match self {
            Self::German | Self::English => "",
            Self::Spanish => include_str!("words/es.txt"),
            Self::French => include_str!("words/fr.txt"),
            Self::Portuguese => include_str!("words/pt.txt"),
            Self::Russian => include_str!("words/ru.txt"),
            Self::Chinese => include_str!("words/zh.txt"),
            Self::Hindi => include_str!("words/hi.txt"),
            Self::Arabic => include_str!("words/ar.txt"),
            Self::Bengali => include_str!("words/bn.txt"),
            Self::Indonesian => include_str!("words/id.txt"),
        }
    }

    fn own(self, german: &str) -> Option<&'static str> {
        match self {
            Self::German => None,
            Self::English => ENGLISH.get(german).copied(),
            _ => WORLD[self as usize].get(german).map(String::as_str),
        }
    }

    fn word(self, german: &str) -> Option<&'static str> {
        match self {
            Self::German => None,
            _ => self.own(german).or_else(|| Self::English.own(german)),
        }
    }
}

pub type Data = Guilds<Language>;

tokio::task_local! {
    static SPOKEN: Language;
}

static ENGLISH: LazyLock<HashMap<&'static str, &'static str>> =
    LazyLock::new(|| WORDS.iter().copied().collect());

/// Die Sprachen aus Dateien, in der Reihenfolge von `Language`.
static WORLD: LazyLock<Vec<HashMap<String, String>>> = LazyLock::new(|| {
    let plain = |text: &str| {
        let kept = text.replace("\\\\", "\0").replace("\\n", "\n");
        kept.replace('\0', "\\")
    };
    let read = |language: Language| {
        let lines = language.list().lines().filter_map(|l| l.split_once('\t'));
        lines.map(|(de, own)| (plain(de), plain(own))).collect()
    };
    Language::ALL.map(read).into()
});

/// Sprache der laufenden Aufgabe.
pub fn spoken() -> Language {
    SPOKEN.try_with(|l| *l).unwrap_or_default()
}

pub fn is_german() -> bool {
    spoken() == Language::German
}

/// Ein fester Text in der Sprache des Servers.
pub fn tr(text: &'static str) -> &'static str {
    spoken().word(text).unwrap_or(text)
}

/// Ein Text aus einer Liste, die Deutsch und Englisch selbst enthaelt.
pub fn local(german: &'static str, english: &'static str) -> &'static str {
    match spoken() {
        Language::German => german,
        Language::English => english,
        other => other.own(german).unwrap_or(english),
    }
}

/// Ein eigener Text oder der Vorschlag in der Sprache des Servers. Auch ein gespeicherter
/// Vorschlag wechselt die Sprache mit.
pub fn or_default<'a>(own: &'a str, default: &'static str) -> &'a str {
    let text = own.trim();
    let known = |l: &Language| l.own(default) == Some(text);
    let same = text.is_empty() || text == default || Language::ALL.iter().any(known);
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
    ("ankuendigen", "publish"),
    ("antwort", "answer"),
    ("anzahl", "count"),
    ("art", "kind"),
    ("ausloeser", "trigger"),
    ("beitritte", "joins"),
    ("bekommst", "get"),
    ("beschreibung", "description"),
    ("bild", "image"),
    ("bilder", "pictures"),
    ("danke", "thanks"),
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
    ("standard", "default"),
    ("entfernen", "remove"),
    ("pruefkanal", "review_channel"),
    ("quelle", "source"),
    ("rolle", "role"),
    ("seite", "side"),
    ("seiten", "sides"),
    ("sekunden", "seconds"),
    ("sprache", "language"),
    ("stelle", "position"),
    ("sterne", "stars"),
    ("strafe", "penalty"),
    ("stunde", "hour"),
    ("stunden", "hours"),
    ("tag", "day"),
    ("tage", "days"),
    ("thema", "topic"),
    ("verwerfen", "discard"),
    ("wann", "when"),
    ("minen", "mines"),
    ("ziel", "goal"),
    ("stufe", "difficulty"),
    ("klasse", "class"),
    ("tier", "pet"),
    ("uebung", "exercise"),
    ("wonach", "by"),
    // Im Shop ist es ein Preis, beim Gewinnspiel der Gewinn.
    ("kosten", "price"),
];

/// Fassung in einer anderen Sprache. Eine Zahl am Ende bleibt stehen: `rolle2` wird `role2`.
fn named(language: Language, text: &str) -> Option<String> {
    let known = |text: &str| {
        let name = || NAMES.iter().find(|(de, _)| *de == text).map(|(_, en)| *en);
        language.word(text).or_else(name)
    };
    let base = text.trim_end_matches(|c: char| c.is_ascii_digit());
    let numbered = || {
        let stem = base.trim_end();
        Some(format!("{}{}", known(stem)?, &text[stem.len()..]))
    };
    known(text).map(str::to_owned).or_else(numbered)
}

/// Befehle zum Anmelden bei Discord, mit den Fassungen in anderen Sprachen.
pub fn localized(commands: &[CreateCommand]) -> Value {
    let mut all = serde_json::json!(commands);
    all.as_array_mut().into_iter().flatten().for_each(localize);
    all
}

/// Ergaenzt die anderen Sprachen in Befehlen. Discord zeigt jedem die, auf die das eigene
/// Discord eingestellt ist.
fn localize(command: &mut Value) {
    let price = command["description"] == "Was es kostet";
    let Value::Object(own) = command else {
        return;
    };
    for key in ["name", "description"] {
        let Some(text) = own.get(key).and_then(Value::as_str) else {
            continue;
        };
        let text = match price && key == "name" {
            true => "kosten",
            false => text,
        };
        let mut all = serde_json::Map::new();
        for language in Language::ALL {
            for locale in language.locales() {
                let found = named(language, text).map(Value::from);
                all.extend(found.map(|found| (locale.to_string(), found)));
            }
        }
        if !all.is_empty() {
            own.insert(format!("{key}_localizations"), all.into());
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
                        slowed nightcore timeout 8d private rolepanel titel 256 512 1024 2048 \
                        thread emojis";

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

    /// Zeichen, die Discord zaehlt: je Name, Beschreibung und Wert die laengste Sprache.
    fn weight(value: &Value) -> usize {
        let long = |v: &Value| v.as_str().map_or(0, |t| t.chars().count());
        let longest = |key: &str| {
            let others = value[format!("{key}_localizations")].as_object();
            let others = others.into_iter().flat_map(|all| all.values());
            others.map(long).chain([long(&value[key])]).max().unwrap()
        };
        let inner = ["options", "choices"].iter();
        let inner = inner.flat_map(|key| value[key].as_array().into_iter().flatten());
        longest("name")
            + longest("description")
            + long(&value["value"])
            + inner.map(weight).sum::<usize>()
    }

    #[test]
    fn commands_respect_discord_limits_in_every_language() {
        for command in all_commands().as_array().unwrap() {
            for locale in Language::ALL.iter().flat_map(|l| l.locales()) {
                each(command, &mut |v| {
                    let text = v["description_localizations"][locale].as_str();
                    let fits = text.is_none_or(|t| (1..=100).contains(&t.chars().count()));
                    assert!(fits, "{locale}: {text:?}");
                    if let Some(name) = v["name_localizations"][locale].as_str() {
                        assert!(name.chars().count() <= 100, "{locale}: {name}");
                        // Vokalzeichen in Hindi sind keine Buchstaben im engeren Sinn.
                        let simple = |c: char| {
                            c.is_alphanumeric() || matches!(c, '_' | '-' | '\u{900}'..='\u{97f}')
                        };
                        let is_option = v["value"].is_null() && v["type"].as_u64() != Some(3)
                            || !v["description"].is_null();
                        let fits = name.chars().count() <= 32
                            && name.chars().all(simple)
                            && name.to_lowercase() == name;
                        assert!(!is_option || fits, "{locale}: {name}");
                    }
                    // Zwei Angaben eines Befehls dürfen nicht gleich heißen.
                    let mut names = HashSet::new();
                    for option in v["options"].as_array().into_iter().flatten() {
                        let name = option["name_localizations"][locale].as_str();
                        let name = name.or(option["name"].as_str()).unwrap();
                        assert!(names.insert(name.to_owned()), "{locale}: {name}");
                    }
                });
            }
            let size = weight(command);
            assert!(size <= 8000, "{}: {size}", command["name"]);
        }
    }

    /// Dateien und Listen, deren Texte erst zur Laufzeit zu `tr` kommen.
    const LISTS: [(&str, &str); 36] = [
        ("basic.rs", "HELP"),
        ("menu.rs", "AREAS"),
        ("cards.rs", "RARITIES"),
        ("community.rs", "MONTHS"),
        ("economy.rs", "JOBS"),
        ("games.rs", "ANSWERS"),
        ("games.rs", "GONE"),
        ("games.rs", "TITLES"),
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
        ("music/sources/ytdlp.rs", "SIGN_IN"),
        ("music/sources/ytdlp.rs", "AGE"),
        ("music/sources/ytdlp.rs", "MEMBERS"),
        ("music/shelves.rs", "FULL"),
        ("music/playlists.rs", "NO_FAVOURITES"),
        ("music/playlists.rs", "NO_NUMBER"),
        ("protection.rs", "PUNISHMENTS"),
        ("fishing.rs", "RARITIES"),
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
                if Language::ALL[1..].iter().any(|l| l.own(&text).is_none()) {
                    missing.push(text);
                }
            }
            for part in code.split("say!(").skip(1) {
                let text = literal(part.trim_start().strip_prefix('"').unwrap());
                seen += 1;
                if Language::ALL[2..].iter().any(|l| l.own(&text).is_none()) {
                    missing.push(text);
                }
            }
        }
        assert!(seen > 1000, "{seen}");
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
                    key || !words || Language::ALL[1..].iter().all(|l| l.own(&text).is_some()),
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
            // In einer anderen Reihenfolge haben leere Klammern eine Nummer.
            let mut at = 0;
            for p in &mut found {
                p.truncate(p.find('}').unwrap_or(0));
                if p.is_empty() {
                    *p = at.to_string();
                    at += 1;
                }
            }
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
        // Feste Texte prueft dieser Test, die Platzhalter in `say!` der Compiler.
        for (language, words) in Language::ALL.iter().zip(&*WORLD) {
            for (german, own) in words {
                assert!(!own.is_empty(), "{german}");
                if ENGLISH.contains_key(german.as_str()) {
                    assert_eq!(marks(german), marks(own), "{language:?}: {german}");
                }
            }
        }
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
        let say = || async { (tr("Regeln"), say!("{} ist satt." | "{} is full.", 3)) };
        assert_eq!(
            speak(&store, Some(a), say()).await,
            ("Regeln", "3 ist satt.".into())
        );
        assert_eq!(
            speak(&store, Some(b), say()).await,
            ("Rules", "3 is full.".into())
        );
        assert_eq!(speak(&store, None, say()).await.0, "Regeln");
        assert_eq!(within(&store, b, || tr("Regeln")), "Rules");
        // Auch ein Vorschlag, der in einer anderen Sprache gespeichert ist, wechselt mit.
        for language in &Language::ALL[2..] {
            let language = *language;
            apply(&store, a, Form { language });
            let (rules, full) = speak(&store, Some(a), say()).await;
            assert!(rules != "Regeln" && rules != "Rules", "{language:?}");
            assert!(full.contains('3') && full != "3 is full.", "{language:?}");
            assert_eq!(within(&store, b, || or_default(rules, "Regeln")), "Rules");
        }
        assert_eq!(tr("Regeln"), "Regeln");
        // Ein gespeicherter Vorschlag wechselt mit, ein eigener Text nicht.
        let shown = |text: &'static str| within(&store, b, || or_default(text, "Regeln"));
        assert_eq!(
            (shown(""), shown("Regeln"), shown("Meine")),
            ("Rules", "Rules", "Meine")
        );
    }
}
