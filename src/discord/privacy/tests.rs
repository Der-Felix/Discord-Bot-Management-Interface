use serde_json::{json, Value};

use super::*;
use crate::discord::StoreData;

const ME: u64 = 987_654_321;
const OTHER: u64 = 123_123_123;

fn guild() -> GuildId {
    GuildId::new(7)
}

/// Beide Mitglieder stehen an jeder Stelle, an der ein Modul jemanden speichert.
fn filled() -> Store {
    let me = ME.to_string();
    let both = json!([ME.to_string(), OTHER.to_string()]);
    let each = |value: Value| json!({ me.clone(): value.clone(), OTHER.to_string(): value });
    let idea = |user: u64| json!({"user": user.to_string(), "text": "x", "yes": both, "no": both, "decided": null});
    let sent = |user: u64| json!({"sheet": 1, "user": user.to_string(), "at": 5, "accepted": null});
    let reminder = |user: u64| json!({"id": 1, "user": user.to_string(), "channel": "4", "text": "x", "at": 5});
    let ticket = |user: u64, other: u64| json!({"user": user.to_string(), "number": 1, "at": 5, "claimed": other.to_string()});
    let meeting = |by: u64| {
        json!({"channel": "4", "by": by.to_string(), "title": "x", "text": "", "at": 5, "max": null,
            "yes": both, "maybe": both, "no": both, "reminded": false, "cancelled": false})
    };
    let parts = [
        (
            "levels",
            json!({"users": each(json!({"xp": 5, "messages": 2}))}),
        ),
        ("economy", json!({"users": each(json!({"coins": 5}))})),
        ("cards", json!({"albums": each(json!({"cards": {"1": 2}}))})),
        (
            "games",
            json!({"count": 3, "counted_by": me, "quiz": each(json!(4)),
                "scores": each(json!({"games": {"mines": {"played": 2, "won": 1}}}))}),
        ),
        (
            "community",
            json!({"birthdays": each(json!([1, 2])), "celebrating": both,
                "ideas": {"1": idea(ME), "2": idea(OTHER)},
                "reminders": [reminder(ME), reminder(OTHER)], "away": each(json!(["x", 5]))}),
        ),
        ("events", json!({"1": meeting(ME), "2": meeting(OTHER)})),
        (
            "stats",
            json!({"invited": each(json!([3, 1])),
                "by": {me.clone(): OTHER.to_string(), OTHER.to_string(): me.clone()}}),
        ),
        (
            "applications",
            json!({"sheets": [{"id": 1, "name": "Team"}], "sent": {"1": sent(ME), "2": sent(OTHER)}}),
        ),
        (
            "cases",
            json!({"warnings": {me.clone(): [{"by": OTHER.to_string(), "at": 5, "reason": "x"}],
                OTHER.to_string(): [{"by": me.clone(), "at": 5, "reason": "x"}]}}),
        ),
        (
            "tickets",
            json!({"count": 2, "open": {"1": ticket(ME, OTHER), "2": ticket(OTHER, ME)}}),
        ),
        (
            "modmail",
            json!({"open": {"1": me.clone(), "2": OTHER.to_string()}, "blocked": both}),
        ),
        (
            "music",
            json!({"settings": {"intros": each(json!("hupe")),
                "playlists": {"a": {"owner": me.clone(), "tracks": []}, "b": {"owner": OTHER.to_string(), "tracks": []}}}}),
        ),
        (
            "privacy",
            json!({"gone": each(json!(5)), "agreed": each(json!({"ai": 5}))}),
        ),
        ("adventure", json!({"heroes": each(json!({"xp": 5}))})),
        ("pets", json!({"pets": each(json!({"name": "Bello"}))})),
        ("fishing", json!({"anglers": each(json!({"points": 5}))})),
        (
            "temproles",
            json!({"all": each(json!([{"role": "8", "until": 5}]))}),
        ),
        ("bump", json!({"counts": each(json!(3))})),
        (
            "shelves",
            json!({"people": each(json!({"lists": {"party": []}}))}),
        ),
    ];
    let mut parts: BTreeMap<_, _> = parts
        .into_iter()
        .map(|(module, value)| ((module.to_owned(), 7), value))
        .collect();
    let giveaway = json!({"guild": "7", "channel": "4", "prize": "Preis", "winners": 1, "ends_at": 5,
        "entrants": both, "lucky": both, "drawn": both, "announced": false, "attempts": 0});
    parts.insert(("giveaways".into(), 0), json!({"all": {"1": giveaway}}));
    Store::load(StoreData::from_parts(parts).unwrap())
}

/// Alles, was von einem Server auf der Platte landet, je Modul.
fn stored(store: &Store) -> BTreeMap<&'static str, String> {
    store.save_again();
    let parts = store.changes().unwrap().parts.into_iter();
    parts.map(|p| (p.module, p.value.to_string())).collect()
}

fn with(store: &Store, user: u64) -> Vec<&'static str> {
    let user = user.to_string();
    let all = stored(store).into_iter();
    all.filter(|(_, text)| text.contains(&user))
        .map(|(module, _)| module)
        .collect()
}

#[test]
fn a_forgotten_member_is_nowhere_and_all_others_stay() {
    let store = filled();
    let me = UserId::new(ME);
    let modules = with(&store, ME);
    assert_eq!(modules.len(), 20, "{modules:?}");
    assert_eq!(store.people(guild()).len(), 2);
    let others = store.about_member(guild(), UserId::new(OTHER)).len();

    store.forget_member(guild(), me, true);
    assert_eq!(with(&store, ME), [""; 0]);
    assert!(store.about_member(guild(), me).is_empty());
    assert_eq!(with(&store, OTHER).len(), 20);
    // Wer von wem eingeladen wurde, gehört zu beiden.
    assert!(store.about_member(guild(), UserId::new(OTHER)).len() >= others - 2);
    assert_eq!(store.people(guild()).len(), 1);
}

#[test]
fn members_cannot_get_rid_of_their_warnings_themselves() {
    let store = filled();
    let me = UserId::new(ME);
    let before = store.about_member(guild(), me);
    // Aus jedem Modul mit eigenen Daten steht etwas in der Auskunft.
    assert!(before.len() >= 20, "{before:0?}");
    store.forget_member(guild(), me, false);
    let left = with(&store, ME);
    assert_eq!(left, ["cases", "modmail", "temproles", "tickets"]);
    let after = store.about_member(guild(), me);
    assert!(!after.is_empty() && after.len() < before.len());
}

#[test]
fn a_left_server_disappears_completely() {
    let store = filled();
    assert!(store.guilds().contains(&guild()));
    store.forget_guild(guild());
    assert!(!store.guilds().contains(&guild()));
    assert!(with(&store, ME).is_empty() && with(&store, OTHER).is_empty());
}

#[test]
fn leaving_starts_the_period_and_returning_stops_it() {
    let bot = Bot::for_test(&["levels"]);
    let store = bot.store();
    let (known, unknown) = (UserId::new(ME), UserId::new(OTHER));
    store.privacy.with(guild(), |p| {
        p.agreed.entry(known).or_default().insert(Purpose::Ai, 5)
    });
    on_leave(&bot, guild(), known);
    on_leave(&bot, guild(), unknown);
    let gone = || store.privacy.read(guild(), |p| p.gone.clone());
    // Über jemanden ohne Daten wird auch beim Gehen nichts gespeichert.
    assert_eq!(gone().keys().collect::<Vec<_>>(), [&known]);
    on_return(&bot, guild(), known);
    assert!(gone().is_empty());

    let day = |days: u64| store.privacy.read(guild(), |p| p.is_due(0, days * DAY));
    assert!(!day(29) && day(30));
    let form = |days, warnings| Form { days, warnings };
    apply(&store, guild(), form(3, 10)).unwrap();
    assert!(!day(2) && day(3));
    for (days, warnings) in [(0, 10), (366, 10), (3, 0), (3, 1826)] {
        assert!(apply(&store, guild(), form(days, warnings)).is_err());
    }
}

#[test]
fn warnings_expire() {
    let store = filled();
    store.cases.expire(guild(), 5);
    assert!(with(&store, ME).contains(&"cases"));
    store.cases.expire(guild(), 6);
    assert!(!with(&store, ME).contains(&"cases"));
}

#[test]
fn consent_is_asked_once_and_only_for_its_purpose() {
    let store = filled();
    let me = UserId::new(ME);
    assert!(has_agreed(&store, guild(), me, Purpose::Ai));
    assert!(!has_agreed(&store, guild(), me, Purpose::Translate));
    assert!(!has_agreed(&store, GuildId::new(8), me, Purpose::Ai));
    let key = (guild(), me);
    assert!(store.asked.may(key));
    assert!(!store.asked.may(key));
    assert!(store.asked.may((guild(), UserId::new(OTHER))));
    for purpose in [Purpose::Ai, Purpose::Translate] {
        assert_eq!(Purpose::parse(purpose.key()), Some(purpose));
        // So lang darf eine Nachricht höchstens sein.
        assert!(purpose.notice().chars().count() < 2000);
    }
}

#[test]
fn only_a_clear_answer_from_discord_deletes_anything() {
    assert!(!is_missing(&serenity::Error::Other("Netz weg"), &[10_007]));
    let round = &mut Round::default();
    let store = filled();
    store
        .privacy
        .with(guild(), |p| p.gone.remove(&UserId::new(ME)));
    // Wer schon als gegangen gilt, wird nicht noch einmal gesucht.
    assert_eq!(round.next(&store), Some((guild(), UserId::new(ME))));
    assert_eq!(round.next(&store), None);
}
