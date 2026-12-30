//! Anmeldungen für Musikquellen, die zu einem Konto des Dashboards gehören.
//!
//! Jemand lädt seine Cookies einmal hoch, gibt ihnen einen Namen und weist sie danach Bots oder
//! einzelnen Servern zu. Dort liegt nur ein Verweis, siehe `cookies::link`. Eine neue Datei gilt
//! deshalb sofort überall, und nach dem Löschen bleibt nirgends eine Kopie zurück.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::cookies;
use crate::discord::kit::now;

/// Darin je Anmeldung ein Ordner.
pub(super) const FOLDER: &str = ".logins";
const ABOUT: &str = "about.json";
/// So viele Anmeldungen darf ein Konto haben.
const MOST: usize = 20;
const LONGEST: usize = 80;
const FAILED: &str = "Die Anmeldung konnte nicht gespeichert werden. Prüfe den Musikordner.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct About {
    /// Das Konto, dem sie gehört.
    pub owner: String,
    /// Frei gewählt, zum Beispiel die E-Mail-Adresse. In den Cookies steht sie nicht.
    pub name: String,
    pub created: u64,
}

/// Wo eine Anmeldung gelten kann. Ganz ohne Angaben für alle Bots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub bot: Option<Uuid>,
    pub guild: Option<u64>,
}

impl Place {
    pub fn folder(self, root: &Path) -> PathBuf {
        match self.bot {
            Some(bot) => cookies::scoped(root, bot, self.guild),
            None => root.to_owned(),
        }
    }
}

pub(super) fn folder(root: &Path, login: Uuid) -> PathBuf {
    root.join(FOLDER).join(login.to_string())
}

/// Der Ordner einer Anmeldung, um sie zu prüfen.
pub(crate) fn home(root: &Path, login: Uuid) -> PathBuf {
    folder(root, login)
}

fn failed(e: io::Error) -> String {
    tracing::warn!("Anmeldung nicht gespeichert: {e}");
    FAILED.into()
}

pub(crate) fn about(root: &Path, login: Uuid) -> Option<About> {
    let text = fs::read(folder(root, login).join(ABOUT)).ok()?;
    serde_json::from_slice(&text).ok()
}

/// Alle Anmeldungen, die älteste zuerst.
pub(crate) fn all(root: &Path) -> Vec<(Uuid, About)> {
    let ids = cookies::folders(&root.join(FOLDER)).into_iter();
    let ids = ids.filter_map(|dir| Uuid::parse_str(dir.file_name()?.to_str()?).ok());
    let mut all: Vec<_> = ids.filter_map(|id| Some((id, about(root, id)?))).collect();
    all.sort_by(|(a, one), (b, two)| (one.created, a).cmp(&(two.created, b)));
    all
}

/// Alle Stellen, an denen etwas hinterlegt ist, mit der Anmeldung, auf die sie verweisen.
pub(crate) fn places(root: &Path) -> Vec<(Place, Option<Uuid>)> {
    let everywhere = Place {
        bot: None,
        guild: None,
    };
    let scopes = cookies::scopes(root).into_iter().map(|(bot, guild)| Place {
        bot: Some(bot),
        guild,
    });
    let all = [everywhere].into_iter().chain(scopes);
    all.filter_map(|place| {
        let dir = place.folder(root);
        cookies::saved(&dir)?;
        Some((place, cookies::linked(&dir)))
    })
    .collect()
}

fn title(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > LONGEST || name.contains(char::is_control) {
        return Err(format!(
            "Gib der Anmeldung einen Namen mit höchstens {LONGEST} Zeichen."
        ));
    }
    Ok(name.to_owned())
}

pub(crate) fn create(root: &Path, owner: &str, name: &str, raw: &str) -> Result<Uuid, String> {
    let name = title(name)?;
    let own = all(root).into_iter();
    if own.filter(|(_, about)| about.owner == owner).count() >= MOST {
        return Err(format!(
            "Mehr als {MOST} Anmeldungen gehen nicht. Lösche zuerst eine alte."
        ));
    }
    let id = Uuid::new_v4();
    let dir = folder(root, id);
    // Die Cookies zuerst: Ohne Angaben zum Besitzer taucht der Ordner nirgends auf.
    cookies::save(&dir, raw)?;
    let about = About {
        owner: owner.into(),
        name,
        created: now(),
    };
    write(&dir, &about).inspect_err(|_| {
        let _ = fs::remove_dir_all(&dir);
    })?;
    Ok(id)
}

fn write(dir: &Path, about: &About) -> Result<(), String> {
    let text = serde_json::to_vec(about).map_err(|_| FAILED)?;
    cookies::replace(dir, ABOUT, &text).map_err(failed)
}

pub(crate) fn rename(root: &Path, login: Uuid, name: &str) -> Result<(), String> {
    let name = title(name)?;
    let old = about(root, login).ok_or(FAILED)?;
    write(&folder(root, login), &About { name, ..old })
}

/// Neue Cookies für dieselbe Anmeldung. Sie gelten sofort überall, wo sie zugewiesen ist.
pub(crate) fn renew(root: &Path, login: Uuid, raw: &str) -> Result<(), String> {
    cookies::save(&folder(root, login), raw)
}

pub(crate) fn assign(root: &Path, login: Uuid, place: Place) -> Result<(), String> {
    cookies::link(&place.folder(root), login).map_err(failed)
}

/// Nimmt nur diese Anmeldung weg. Gilt dort inzwischen eine andere, bleibt sie.
pub(crate) fn release(root: &Path, login: Uuid, place: Place) -> Result<(), String> {
    let dir = place.folder(root);
    match cookies::linked(&dir) == Some(login) {
        true => cookies::remove(&dir),
        false => Ok(()),
    }
}

/// Löscht eine Anmeldung und alles, was damit geladen wurde.
pub(crate) fn delete(root: &Path, login: Uuid) -> Result<(), String> {
    let dir = folder(root, login);
    // Zuerst die Cookies selbst. Bleibt danach etwas hängen, gilt sie trotzdem nirgends mehr.
    let gone = cookies::remove(&dir);
    let used = places(root).into_iter();
    let used = used.filter(|(_, linked)| *linked == Some(login));
    let freed: Vec<_> = used.map(|(place, _)| release(root, login, place)).collect();
    gone?;
    freed.into_iter().collect::<Result<(), _>>()?;
    match fs::remove_dir_all(&dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(failed(e)),
        _ => Ok(()),
    }
}

/// Löscht, was zu Konten gehört, die `keep` nicht kennt.
pub(crate) fn forget(root: &Path, keep: impl Fn(&str) -> bool) -> Result<(), String> {
    let lost = all(root).into_iter();
    let lost = lost.filter(|(_, about)| !keep(&about.owner));
    // Alle versuchen, auch wenn eine Datei klemmt.
    let done: Vec<_> = lost.map(|(id, _)| delete(root, id)).collect();
    done.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use serenity::all::GuildId;

    use super::*;
    use crate::discord::music::cookies::{Health, Jar, Login, Owner, Why};

    const BOT: Uuid = Uuid::from_u128(1);
    const EVERYWHERE: Place = Place {
        bot: None,
        guild: None,
    };

    fn at(guild: Option<u64>) -> Place {
        Place {
            bot: Some(BOT),
            guild,
        }
    }

    fn file(value: &str) -> String {
        format!(".youtube.com\tTRUE\t/\tTRUE\t1893456000\tLOGIN_INFO\t{value}")
    }

    fn used(root: &Path, guild: u64) -> (Login, Option<String>) {
        let owner = Owner::new(&BOT.to_string(), GuildId::new(guild));
        let home = owner.home(root);
        let text = Jar::open(&home).map(|jar| fs::read_to_string(&jar.path).unwrap());
        let value = text.map(|text| text.trim_end().rsplit('\t').next().unwrap().to_owned());
        (owner.login(root, &home), value)
    }

    #[test]
    fn one_login_serves_many_places() {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        assert!(create(&root, "ich", " ", &file("a")).is_err());
        assert!(create(&root, "ich", "x\ny", &file("a")).is_err());
        assert!(create(&root, "ich", "Musik", "kaputt").is_err());
        assert!(all(&root).is_empty() && places(&root).is_empty());

        let one = create(&root, "ich", " musik@example.org ", &file("eins")).unwrap();
        let two = create(&root, "du", "Zweite", &file("zwei")).unwrap();
        assert_eq!(about(&root, one).unwrap().name, "musik@example.org");
        assert_eq!(
            used(&root, 5),
            (Login::None, None),
            "noch nirgends zugewiesen"
        );

        // Ersetzt auch, was dort direkt hinterlegt war.
        cookies::save(&at(Some(5)).folder(&root), &file("direkt")).unwrap();
        assign(&root, one, at(None)).unwrap();
        assign(&root, one, at(Some(5))).unwrap();
        assign(&root, two, at(Some(6))).unwrap();
        let expect = |level, value: &str| (level, Some(value.to_owned()));
        assert_eq!(used(&root, 5), expect(Login::Server, "eins"));
        assert_eq!(used(&root, 6), expect(Login::Server, "zwei"));
        assert_eq!(used(&root, 7), expect(Login::Bot, "eins"));
        let mut found = places(&root);
        found.sort_by_key(|(place, _)| place.guild);
        let wanted = [(None, one), (Some(5), one), (Some(6), two)];
        assert_eq!(found, wanted.map(|(guild, id)| (at(guild), Some(id))));

        // Der Stand gehört zur Anmeldung und steht deshalb überall gleich.
        let home = at(Some(5)).folder(&root);
        assert!(Jar::open(&home).unwrap().judge(Some(Why::Expired)));
        assert!(cookies::health(&at(None).folder(&root)).bad.is_some());
        assert!(cookies::health(&at(Some(6)).folder(&root)).bad.is_none());

        renew(&root, one, &file("neu")).unwrap();
        rename(&root, one, "Neuer Name").unwrap();
        assert_eq!(about(&root, one).unwrap().name, "Neuer Name");
        assert_eq!(used(&root, 5), expect(Login::Server, "neu"));
        assert_eq!(cookies::health(&home), Health::default());

        // Wegnehmen kann man nur, was dort noch gilt.
        release(&root, one, at(Some(6))).unwrap();
        assert_eq!(used(&root, 6), expect(Login::Server, "zwei"));
        release(&root, one, at(Some(5))).unwrap();
        assert_eq!(used(&root, 5), expect(Login::Bot, "neu"));

        // Mit dem Bot verschwindet nur der Verweis.
        cookies::remove_bot(&root, BOT).unwrap();
        assert!(places(&root).is_empty() && all(&root).len() == 2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn deleting_leaves_nothing_behind_and_gives_no_one_a_stranger() {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let one = create(&root, "ich", "Eins", &file("eins")).unwrap();
        let two = create(&root, "du", "Zwei", &file("zwei")).unwrap();
        assign(&root, two, EVERYWHERE).unwrap();
        assign(&root, one, at(Some(5))).unwrap();
        let songs = at(Some(5)).folder(&root).join(super::super::sources::DIR);
        fs::create_dir_all(&songs).unwrap();

        // Fehlt die Anmeldung zu einem Verweis, springt keine andere ein.
        let kept = folder(&root, one).with_extension("weg");
        fs::rename(folder(&root, one), &kept).unwrap();
        assert_eq!(used(&root, 5).1, None);
        fs::rename(&kept, folder(&root, one)).unwrap();
        let link = at(Some(5)).folder(&root).join("cookies.login");
        let good = fs::read_to_string(&link).unwrap();
        fs::write(&link, "../../kaputt").unwrap();
        assert_eq!(used(&root, 5).1, None);
        fs::write(&link, good).unwrap();

        delete(&root, one).unwrap();
        assert!(!songs.exists() && !folder(&root, one).exists());
        assert_eq!(used(&root, 5), (Login::Global, Some("zwei".into())));
        delete(&root, one).unwrap();

        forget(&root, |owner| owner == "ich").unwrap();
        assert!(all(&root).is_empty() && places(&root).is_empty());
        assert_eq!(used(&root, 5), (Login::None, None));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_account_cannot_fill_the_disk() {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        for n in 0..MOST {
            create(&root, "ich", &n.to_string(), &file("x")).unwrap();
        }
        assert!(create(&root, "ich", "mehr", &file("x")).is_err());
        assert!(create(&root, "du", "eine", &file("x")).is_ok());
        fs::remove_dir_all(root).unwrap();
    }
}
