//! Eigene Playlists und Favoriten der Mitglieder und was zuletzt lief.
//!
//! Getrennt vom Player: Dessen Stand wird alle paar Sekunden ganz verglichen, diese Listen
//! nur, wenn sich etwas geändert hat.

use std::collections::{BTreeMap, HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use serenity::all::UserId;

use super::sources::Entry;
use crate::discord::{kit::Guilds, privacy::Personal, tr};

const MAX_FAVOURITES: usize = 200;
const MAX_LISTS: usize = 20;
const MAX_TRACKS: usize = 200;
/// Alle Titel der Mitglieder eines Servers zusammen.
const MAX_TOTAL: usize = 20_000;
pub(super) const MAX_RECENT: usize = 50;
/// So beginnen eigene Listen in der Auswahl. Ohne Zeichen ist die Liste des Servers gemeint.
const OWN: &str = "🔒";
const STAR: &str = "⭐";

pub type Data = Guilds<Shelves>;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelves {
    people: HashMap<UserId, Shelf>,
    /// Neueste zuerst, ohne den Namen dahinter.
    recent: VecDeque<Entry>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Shelf {
    favourites: Vec<Entry>,
    lists: BTreeMap<String, Vec<Entry>>,
}

impl Shelf {
    fn count(&self) -> usize {
        self.favourites.len() + self.lists.values().map(Vec::len).sum::<usize>()
    }

    fn is_empty(&self) -> bool {
        self.favourites.is_empty() && self.lists.is_empty()
    }
}

/// Welche Liste ein Mitglied meint.
#[derive(Debug, PartialEq)]
pub(super) enum Pick {
    Favourites,
    Own(String),
    Server(String),
}

/// Liest, was in `/playlist` als Name ankommt, aus der Auswahl oder getippt.
pub(super) fn pick(raw: &str) -> Pick {
    let clean = |text: &str| {
        let text = text.trim().to_lowercase();
        text.replace(['`', '\n', '\r', '🔒', '⭐'], "")
            .trim()
            .to_owned()
    };
    let raw = raw.trim();
    if raw.starts_with(STAR) {
        return Pick::Favourites;
    }
    match raw.strip_prefix(OWN) {
        Some(name) => Pick::Own(clean(name)),
        None => Pick::Server(clean(raw)),
    }
}

pub(super) fn own_label(name: &str) -> String {
    format!("{OWN} {name}")
}

pub(super) fn star_label() -> String {
    format!("{STAR} {}", tr("Favoriten"))
}

/// Derselbe Titel, auch wenn er inzwischen anders heißt.
fn same(a: &Entry, b: &Entry) -> bool {
    a.link == b.link && a.item == b.item
}

impl Shelves {
    fn total(&self) -> usize {
        self.people.values().map(Shelf::count).sum()
    }

    pub(super) fn names(&self, user: UserId) -> Vec<String> {
        let own = self.people.get(&user);
        let own = own.into_iter().flat_map(|own| own.lists.keys());
        own.cloned().collect()
    }

    pub(super) fn favourites(&self, user: UserId) -> &[Entry] {
        self.people
            .get(&user)
            .map_or(&[], |own| &own.favourites[..])
    }

    pub(super) fn list(&self, user: UserId, name: &str) -> Option<&Vec<Entry>> {
        self.people.get(&user)?.lists.get(name)
    }

    /// Liefert, wie viele Titel gespeichert sind.
    pub(super) fn save(
        &mut self,
        user: UserId,
        name: &str,
        mut tracks: Vec<Entry>,
    ) -> Result<usize, String> {
        tracks.truncate(MAX_TRACKS);
        let total = self.total();
        let own = self.people.get(&user);
        let old = own.and_then(|own| own.lists.get(name)).map(Vec::len);
        if old.is_none() && own.is_some_and(|own| own.lists.len() >= MAX_LISTS) {
            return Err(say!(
                "Du kannst höchstens {MAX_LISTS} eigene Playlists speichern."
                    | "You can save at most {MAX_LISTS} playlists of your own."
            ));
        }
        if total - old.unwrap_or(0) + tracks.len() > MAX_TOTAL {
            return Err(tr(FULL).into());
        }
        let count = tracks.len();
        let own = self.people.entry(user).or_default();
        own.lists.insert(name.to_owned(), tracks);
        Ok(count)
    }

    pub(super) fn delete(&mut self, user: UserId, name: &str) -> bool {
        let Some(own) = self.people.get_mut(&user) else {
            return false;
        };
        let gone = own.lists.remove(name).is_some();
        if own.is_empty() {
            self.people.remove(&user);
        }
        gone
    }

    /// Merkt einen Titel. `false`: Er stand schon in der Liste.
    pub(super) fn like(&mut self, user: UserId, entry: Entry) -> Result<bool, String> {
        let total = self.total();
        let old = self.favourites(user);
        if old.iter().any(|e| same(e, &entry)) {
            return Ok(false);
        }
        if old.len() >= MAX_FAVOURITES {
            return Err(say!(
                "Mehr als {MAX_FAVOURITES} Favoriten gehen nicht."
                    | "You can't have more than {MAX_FAVOURITES} favorites."
            ));
        }
        if total >= MAX_TOTAL {
            return Err(tr(FULL).into());
        }
        self.people.entry(user).or_default().favourites.push(entry);
        Ok(true)
    }

    /// `number` zählt ab 1, wie die Liste sie zeigt.
    pub(super) fn unlike(&mut self, user: UserId, number: usize) -> Option<Entry> {
        let own = self.people.get_mut(&user)?;
        let index = number
            .checked_sub(1)
            .filter(|i| *i < own.favourites.len())?;
        let gone = own.favourites.remove(index);
        if own.is_empty() {
            self.people.remove(&user);
        }
        Some(gone)
    }

    /// Hält fest, was gerade begonnen hat. Ein Titel steht nur einmal in der Liste.
    pub(super) fn heard(&mut self, entry: Entry) {
        self.recent.retain(|e| !same(e, &entry));
        self.recent.push_front(entry);
        self.recent.truncate(MAX_RECENT);
    }

    pub(super) fn recent(&self) -> &VecDeque<Entry> {
        &self.recent
    }

    pub(super) fn forget_recent(&mut self) {
        self.recent.clear();
    }
}

const FULL: &str = "Auf diesem Server ist kein Platz mehr für eigene Listen.";

impl Personal for Shelves {
    fn about(&self, user: UserId) -> Vec<String> {
        let Some(own) = self.people.get(&user) else {
            return vec![];
        };
        let mut all = vec![];
        if !own.favourites.is_empty() {
            all.push(say!(
                "Favoriten: {} Titel" | "Favorites: {} titles",
                own.favourites.len()
            ));
        }
        for (name, tracks) in &own.lists {
            all.push(say!(
                "Eigene Playlist „{name}“ mit {} Titeln"
                    | "Playlist of your own \"{name}\" with {} titles",
                tracks.len()
            ));
        }
        all
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.people.remove(&user);
    }

    fn people(&self) -> Vec<UserId> {
        self.people.keys().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: UserId = UserId::new(1);
    const OTHER: UserId = UserId::new(2);

    fn tracks(count: usize) -> Vec<Entry> {
        let link = |i| Entry::new(format!("https://a.example/{i}"));
        (0..count).map(link).collect()
    }

    #[test]
    fn lists_are_only_for_their_owner() {
        let mut all = Shelves::default();
        assert_eq!(all.save(ME, "party", tracks(3)), Ok(3));
        assert_eq!(all.save(ME, "party", tracks(2)), Ok(2));
        assert_eq!(all.list(ME, "party").unwrap().len(), 2);
        assert!(all.list(OTHER, "party").is_none() && all.names(OTHER).is_empty());
        assert!(!all.delete(OTHER, "party"));
        assert!(all.delete(ME, "party"));
        assert!(all.people().is_empty());
    }

    #[test]
    fn a_member_cannot_fill_the_server() {
        let mut all = Shelves::default();
        assert_eq!(
            all.save(ME, "lang", tracks(MAX_TRACKS + 50)),
            Ok(MAX_TRACKS)
        );
        for i in 1..MAX_LISTS {
            all.save(ME, &i.to_string(), tracks(1)).unwrap();
        }
        assert!(all.save(ME, "zu viel", tracks(1)).is_err());
        // Eine vorhandene Liste darf weiter wechseln.
        assert_eq!(all.save(ME, "1", tracks(2)), Ok(2));
        for i in 10..10 + (MAX_TOTAL / MAX_TRACKS) as u64 {
            let _ = all.save(UserId::new(i), "x", tracks(MAX_TRACKS));
        }
        assert!(all.total() <= MAX_TOTAL);
        assert!(all.save(OTHER, "x", tracks(MAX_TRACKS)).is_err());
    }

    #[test]
    fn favourites_hold_each_title_once() {
        let mut all = Shelves::default();
        let mut entry = Entry::new("https://a.example/1");
        assert_eq!(all.like(ME, entry.clone()), Ok(true));
        entry.title = "Neuer Name".into();
        assert_eq!(all.like(ME, entry.clone()), Ok(false));
        assert_eq!(all.like(OTHER, entry), Ok(true));
        assert!(all.unlike(ME, 0).is_none() && all.unlike(ME, 2).is_none());
        assert!(all.unlike(ME, 1).is_some());
        assert_eq!(all.people(), [OTHER]);
        for entry in tracks(MAX_FAVOURITES + 1) {
            let _ = all.like(ME, entry);
        }
        assert_eq!(all.favourites(ME).len(), MAX_FAVOURITES);
        assert!(all.like(ME, Entry::new("https://a.example/x")).is_err());
    }

    #[test]
    fn the_latest_title_comes_first_and_only_once() {
        let mut all = Shelves::default();
        for entry in tracks(MAX_RECENT + 5) {
            all.heard(entry);
        }
        assert_eq!(all.recent().len(), MAX_RECENT);
        let again = all.recent()[7].clone();
        all.heard(again.clone());
        assert_eq!(all.recent()[0], again);
        assert_eq!(all.recent().iter().filter(|e| **e == again).count(), 1);
        all.forget_recent();
        assert!(all.recent().is_empty());
    }

    #[test]
    fn names_tell_whose_list_is_meant() {
        assert_eq!(pick("⭐ Favoriten"), Pick::Favourites);
        assert_eq!(pick("⭐ Favorites"), Pick::Favourites);
        assert_eq!(pick(&own_label("party")), Pick::Own("party".into()));
        assert_eq!(pick(" Party\n"), Pick::Server("party".into()));
        // Niemand gibt seine Liste als Liste des Servers aus oder umgekehrt.
        assert_eq!(pick("x🔒`y"), Pick::Server("xy".into()));
    }
}
