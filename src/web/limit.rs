//! Bremse gegen Programme, die das Dashboard mit Anfragen ueberschuetten.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use crate::{auth::wider, manager::lock};

const WINDOW: Duration = Duration::from_secs(60);
/// Ein offenes Dashboard braucht etwa 30 Anfragen in der Minute.
const MAX_ALL: u32 = 600;
/// Anmelden, Links einloesen und Aehnliches, ohne schon angemeldet zu sein.
const MAX_COSTLY: u32 = 30;
/// Ein ganzes /48-Netz darf so viel mehr. Das bekommt bei IPv6 jeder geschenkt.
const WIDE: u32 = 5;
const MAX_SOURCES: usize = 20_000;

struct Seen {
    since: Instant,
    all: u32,
    costly: u32,
}

#[derive(Default)]
pub struct Limits(Mutex<HashMap<String, Seen>>);

impl Limits {
    pub fn allow(&self, source: &str, costly: bool) -> bool {
        self.allow_at(source, costly, Instant::now())
    }

    /// Eigene Grenze je Minute, zum Beispiel fuer alle Gaeste eines Bots zusammen.
    pub fn allow_up_to(&self, name: &str, most: u32) -> bool {
        let mut map = lock(&self.0);
        Self::add(&mut map, name.to_owned(), false, Instant::now()).0 <= most
    }

    fn allow_at(&self, source: &str, costly: bool, now: Instant) -> bool {
        let mut map = lock(&self.0);
        let wide = wider(source).map(|wide| Self::add(&mut map, wide, costly, now));
        let (all, some) = Self::add(&mut map, source.to_owned(), costly, now);
        let (all_wide, some_wide) = wide.unwrap_or_default();
        all <= MAX_ALL
            && some <= MAX_COSTLY
            && all_wide <= WIDE * MAX_ALL
            && some_wide <= WIDE * MAX_COSTLY
    }

    fn add(
        map: &mut HashMap<String, Seen>,
        source: String,
        costly: bool,
        now: Instant,
    ) -> (u32, u32) {
        if map.len() >= MAX_SOURCES && !map.contains_key(&source) {
            map.retain(|_, seen| now.duration_since(seen.since) < WINDOW);
            // Ein Angriff von sehr vielen Adressen. Wer am wenigsten tat, faellt heraus.
            // Neue abzulehnen hiesse, alle anderen auszusperren.
            let least = map.iter().min_by_key(|(_, seen)| (seen.all, seen.since));
            if let Some(place) = least.map(|(place, _)| place.clone()) {
                map.remove(&place);
            }
        }
        let new = || Seen {
            since: now,
            all: 0,
            costly: 0,
        };
        let seen = map.entry(source).or_insert_with(new);
        if now.duration_since(seen.since) >= WINDOW {
            *seen = new();
        }
        seen.all = seen.all.saturating_add(1);
        seen.costly = seen.costly.saturating_add(costly.into());
        (seen.all, seen.costly)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_address_cannot_flood_the_others() {
        let (limits, now) = (Limits::default(), Instant::now());
        let count = |source, costly, at| {
            let all = (0..2 * MAX_ALL).filter(|_| limits.allow_at(source, costly, at));
            all.count() as u32
        };
        assert_eq!(count("a", true, now), MAX_COSTLY);
        assert!(
            !limits.allow_at("a", false, now),
            "auch Lesen ist aufgebraucht"
        );
        assert_eq!(count("b", false, now), MAX_ALL);
        assert_eq!(count("a", true, now + WINDOW), MAX_COSTLY);
    }

    #[test]
    fn a_whole_network_counts_as_well() {
        let (limits, now) = (Limits::default(), Instant::now());
        let tries =
            (0..500).filter(|n| limits.allow_at(&format!("2001:db8:1:{n:x}::/64"), true, now));
        assert_eq!(tries.count() as u32, WIDE * MAX_COSTLY);
        assert!(limits.allow_at("2001:db8:2:1::/64", true, now));
    }

    #[test]
    fn many_addresses_do_not_fill_the_memory() {
        let (limits, now) = (Limits::default(), Instant::now());
        for n in 0..MAX_SOURCES + 100 {
            limits.allow_at(&n.to_string(), false, now);
        }
        assert_eq!(lock(&limits.0).len(), MAX_SOURCES);
        assert!(
            limits.allow_at("neu", true, now),
            "niemand sperrt andere aus"
        );
        assert_eq!(lock(&limits.0).len(), MAX_SOURCES);
        assert!(limits.allow_at("spaeter", true, now + WINDOW));
        assert_eq!(lock(&limits.0).len(), 1);
    }
}
