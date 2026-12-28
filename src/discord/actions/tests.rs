use std::collections::HashSet;

use super::*;
use crate::manager::MODULES;

const BOT: u64 = 99;
const GUEST: u64 = 42;

fn read(key: &str, body: Value) -> Result<Order, Refused> {
    let Value::Object(body) = body else {
        panic!("kein Objekt");
    };
    Order::read(&Bot::for_test(&MODULES), key, body)
}

fn action(key: &str) -> &'static Action {
    ACTIONS.iter().find(|a| a.key == key).expect(key)
}

#[test]
fn every_action_is_complete() {
    let mut keys = HashSet::new();
    for action in ACTIONS {
        let key = action.key;
        assert!(keys.insert(key), "{key} doppelt");
        assert!(key.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'));
        for text in [action.name, action.text, action.group] {
            assert!(!text.is_empty() && !text.contains('—'), "{key}: {text}");
        }
        assert!(action.module.is_none_or(|m| MODULES.contains(&m)), "{key}");
        let mut names = HashSet::new();
        for field in action.fields {
            let name = field.name;
            assert!(names.insert(name), "{key}.{name} doppelt");
            assert!(!field.label.is_empty(), "{key}.{name}");
            let is_text = matches!(field.kind, Kind::Text | Kind::Area);
            assert_eq!(field.most.is_some(), is_text, "{key}.{name}");
            let has_range = matches!(field.kind, Kind::Number | Kind::Duration);
            assert_eq!(field.max.is_some(), has_range, "{key}.{name}");
            let fixed = field.kind == Kind::Choice && field.source == Source::Fixed;
            assert_eq!(!field.options.is_empty(), fixed, "{key}.{name}");
            // Was vorausgefüllt ist, muss auch durchgehen.
            let value = field.read(&json!(field.value));
            assert!(value.is_ok(), "{key}.{name}: {value:?}");
        }
        // Wer Rollen vergibt, braucht das Recht dazu.
        let gives = action.fields.iter().any(|f| f.assign);
        assert!(!gives || action.server.manage_roles(), "{key}");
    }
}

#[test]
fn inputs_are_checked_before_discord_hears_of_them() {
    let long = "a".repeat(2001);
    for (key, body, expected) in [
        ("rules", json!({}), "„Kanal“ fehlt."),
        ("rules", json!({"channel": "  "}), "„Kanal“ fehlt."),
        ("rules", json!({"channel": 5}), "„Kanal“ ist ungültig."),
        ("rules", json!({"channel": "0"}), "„Kanal“ ist ungültig."),
        ("rules", json!({"channel": "-5"}), "„Kanal“ ist ungültig."),
        (
            "rules",
            json!({"channel": "18446744073709551615"}),
            "„Kanal“ ist ungültig.",
        ),
        (
            "rules",
            json!({"channel": "5", "x": 1}),
            "Unbekanntes Feld.",
        ),
        (
            "message",
            json!({"channel": "5", "text": long}),
            "„Text“ darf höchstens 2000 Zeichen lang sein.",
        ),
        (
            "message",
            json!({"channel": "5", "everyone": "ja"}),
            "„@everyone erwähnen“ ist ungültig.",
        ),
        (
            "message",
            json!({"channel": "5", "text": ["a"]}),
            "„Text“ ist ungültig.",
        ),
        (
            "clear",
            json!({"channel": "5", "count": 101}),
            "„Anzahl“ muss zwischen 1 und 100 liegen.",
        ),
        (
            "clear",
            json!({"channel": "5", "count": 1.5}),
            "„Anzahl“ ist ungültig.",
        ),
        (
            "money",
            json!({"member": "5", "how": "steal", "amount": 1}),
            "„Was“ ist ungültig.",
        ),
        (
            "timeout",
            json!({"member": "5", "length": "29d"}),
            "„Dauer“: Schreib 30m, 2h, 3d oder 1w, höchstens 28 Tage.",
        ),
    ] {
        let refused = read(key, body.clone()).err().expect(key);
        assert_eq!(refused, Refused::Bad(expected.into()), "{key} {body}");
    }
    assert_eq!(read("eval", json!({})).err(), Some(Refused::Unknown));
    let body = json!({"channel": "5", "count": "7", "member": null});
    let Ok(order) = read("clear", body) else {
        panic!("gültig");
    };
    assert_eq!(order.number("count"), Some(7));
    assert_eq!(order.channel(), Some(ChannelId::new(5)));
    assert_eq!(order.text("member"), "");
}

#[test]
fn some_actions_need_the_module_or_a_running_bot() {
    let body = || json!({"channel": "5"}).as_object().unwrap().clone();
    let without = Order::read(&Bot::for_test(&["ping"]), "quiz", body());
    assert!(matches!(without, Err(Refused::Stopped(text)) if text.contains("Modul")));
    let stopped = Order::read(&Bot::for_test(&["games"]), "quiz", body());
    assert!(matches!(stopped, Err(Refused::Stopped(text)) if text.contains("läuft")));
    assert!(Order::read(&Bot::for_test(&["rules"]), "rules", body()).is_ok());
}

#[test]
fn control_characters_never_get_through() {
    assert_eq!(clean(" a\0b\r\nc\td\u{1b} ", true), "ab\nc d");
    assert_eq!(clean("a\nb", false), "a b");
}

#[test]
fn answers_become_plain_text() {
    let name = |inner: &str| match inner {
        "@1" => Some("Ada".to_owned()),
        "#2" => Some("#allgemein".to_owned()),
        _ => None,
    };
    let text = "**<@1>** in <#2> `x` <@3> 1 < 2 <";
    assert_eq!(replace(text, name), "Ada in #allgemein x <@3> 1 < 2 <");
    assert_eq!(moment(1_735_059_600), "24.12.2024 18:00");
    let id = MessageId::new(snowflake(1_735_059_600));
    assert_eq!(id.created_at().unix_timestamp(), 1_735_059_600);
}

fn role(id: u64, position: u16, rights: Permissions) -> Value {
    json!({"id": id.to_string(), "name": format!("rolle-{id}"), "position": position,
           "permissions": rights.bits().to_string(), "color": 0, "colors": {"primary_color": 0},
           "hoist": false, "managed": false, "mentionable": false, "flags": 0})
}

fn member(user: u64, role: u64) -> Member {
    let member = json!({"guild_id": "1", "roles": [role.to_string()],
        "user": {"id": user.to_string(), "username": "x", "discriminator": "0"},
        "joined_at": "2024-01-01T00:00:00Z", "deaf": false, "mute": false, "flags": 0});
    serde_json::from_value(member).unwrap()
}

/// Ein Server mit einem offenen und einem versteckten Kanal. Der Gast hat Rolle 12.
fn site<'a>(http: &'a Http, bot: &'a Arc<Bot>, rights: Option<Permissions>) -> Site<'a> {
    let view = Permissions::VIEW_CHANNEL;
    let write = view | Permissions::SEND_MESSAGES;
    let hidden = json!([{"id": "1", "type": 0, "allow": "0", "deny": view.bits().to_string()}]);
    let channel = |id: u64, kind: u8, hidden: &Value| {
        json!({"id": id.to_string(), "guild_id": "1", "type": kind, "name": format!("kanal-{id}"),
               "position": 0, "permission_overwrites": hidden, "nsfw": false})
    };
    let guest = rights.unwrap_or_default() | Permissions::MANAGE_GUILD;
    let info = json!({"id": "1", "name": "Server", "owner_id": "5", "afk_timeout": 300,
        "verification_level": 0, "default_message_notifications": 0,
        "explicit_content_filter": 0, "emojis": [], "features": [], "mfa_level": 0,
        "system_channel_flags": 0, "premium_tier": 0, "preferred_locale": "de",
        "nsfw_level": 0, "stickers": [], "premium_progress_bar_enabled": false,
        "roles": [role(1, 0, write), role(11, 3, Permissions::empty()), role(12, 5, guest),
                  role(13, 7, Permissions::empty()), role(15, 9, Permissions::ADMINISTRATOR)]});
    let info: PartialGuild = serde_json::from_value(info).unwrap();
    let channels = json!([
        channel(20, 0, &json!([])),
        channel(21, 0, &hidden),
        channel(22, 2, &json!([]))
    ]);
    let person = member(GUEST, 12);
    let rank = Rank::of(&info, &person).unwrap();
    let id = UserId::new(GUEST);
    let (guest, actor) = match rights {
        Some(_) => (Some((person, rank)), Actor::guest(id, "Gast", rank)),
        None => (None, Actor::account("Anna")),
    };
    Site {
        http,
        bot,
        me: UserId::new(BOT),
        guild: GuildId::new(1),
        info,
        channels: serde_json::from_value(channels).unwrap(),
        own: member(BOT, 15),
        guest,
        actor,
        name: "Gast".into(),
        people: Mutex::default(),
    }
}

fn keys(site: &Site<'_>) -> Vec<String> {
    let v = site.list();
    let each = v["actions"].as_array().unwrap().iter();
    each.map(|a| a["key"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn guests_only_see_what_their_rights_allow() {
    let (http, bot) = (Http::new(""), Arc::new(Bot::for_test(&MODULES)));
    let all = keys(&site(&http, &bot, None));
    // Ohne laufende Gewinnspiele gibt es nichts auszulosen.
    assert_eq!(all.len(), ACTIONS.len() - 2);
    let few = keys(&site(&http, &bot, Some(Permissions::empty())));
    for (right, key) in [
        (Permissions::KICK_MEMBERS, "kick"),
        (Permissions::BAN_MEMBERS, "ban"),
        (Permissions::BAN_MEMBERS, "unban"),
        (Permissions::MODERATE_MEMBERS, "timeout"),
        (Permissions::MODERATE_MEMBERS, "warn"),
        (Permissions::MANAGE_NICKNAMES, "nick"),
        (Permissions::MANAGE_ROLES, "role-give"),
        (Permissions::MANAGE_ROLES, "temprole"),
        (Permissions::MANAGE_ROLES, "role-panel"),
        (Permissions::MANAGE_EVENTS, "event"),
        (Permissions::MANAGE_CHANNELS, "lock"),
        (Permissions::SEND_POLLS, "poll"),
        (Permissions::ADMINISTRATOR, "backup"),
    ] {
        assert!(!few.contains(&key.to_owned()), "{key} ohne Recht");
        let more = keys(&site(&http, &bot, Some(right)));
        assert!(more.contains(&key.to_owned()), "{key} mit Recht");
    }
    assert!(few.contains(&"message".to_owned()));
}

#[test]
fn hidden_channels_stay_hidden() {
    let (http, bot) = (Http::new(""), Arc::new(Bot::for_test(&MODULES)));
    let guest = site(&http, &bot, Some(Permissions::empty()));
    let check = |site: &Site<'_>, id, kind| site.check(ChannelId::new(id), kind, POST);
    assert_eq!(check(&guest, 20, Kind::Channel), Ok(()));
    let missing = Err(Refused::Bad("Diesen Kanal gibt es nicht.".into()));
    // Ein versteckter Kanal klingt genau wie einer, den es nicht gibt.
    assert_eq!(check(&guest, 21, Kind::Channel), missing);
    assert_eq!(check(&guest, 77, Kind::Channel), missing);
    assert_eq!(check(&guest, 20, Kind::Voice), missing);
    let places = guest.list()["places"].to_string();
    assert!(places.contains("kanal-20") && !places.contains("kanal-21"));
    let account = site(&http, &bot, None);
    assert_eq!(check(&account, 21, Kind::Channel), Ok(()));
    let need = Permissions::MENTION_EVERYONE;
    let refused = guest.check(ChannelId::new(20), Kind::Channel, need);
    assert!(matches!(refused, Err(Refused::Forbidden(_))));
}

#[tokio::test]
async fn forbidden_things_never_reach_discord() {
    // Unter dieser Adresse antwortet niemand. Ein Versuch gäbe einen anderen Fehler.
    let http = serenity::all::HttpBuilder::new("x").proxy("http://127.0.0.1:1");
    let http = http.ratelimiter_disabled(true).build();
    let bot = Arc::new(Bot::for_test(&MODULES));
    let order = |key: &str, body: Value| Order {
        action: action(key),
        given: read_fields(action(key), &body),
    };
    let roles = Permissions::MANAGE_ROLES;
    for (rights, key, body) in [
        (Permissions::empty(), "kick", json!({"member": "7"})),
        (
            Permissions::empty(),
            "role-give",
            json!({"member": "7", "role": "11"}),
        ),
        (Permissions::empty(), "lock", json!({"channel": "20"})),
        (
            Permissions::empty(),
            "message",
            json!({"channel": "20", "text": "a", "everyone": true}),
        ),
        // Rolle 13 steht über dem Gast.
        (roles, "role-give", json!({"member": "7", "role": "13"})),
        (
            roles,
            "role-panel",
            json!({"channel": "20", "title": "a", "role1": "13"}),
        ),
    ] {
        let site = site(&http, &bot, Some(rights));
        let done = site.run(order(key, body)).await;
        assert!(matches!(done, Err(Refused::Forbidden(_))), "{key} {done:?}");
    }
    // Der eingestellte Kanal der Tagesfrage kann einer sein, den der Gast nicht sieht.
    let guest = site(&http, &bot, Some(Permissions::empty()));
    let done = guest.run(order("question", json!({}))).await;
    assert!(matches!(done, Err(Refused::Bad(_))), "{done:?}");
}

fn read_fields(action: &'static Action, body: &Value) -> HashMap<&'static str, Given> {
    let each = action.fields.iter();
    each.filter_map(|f| Some((f.name, f.read(&body[f.name]).unwrap()?)))
        .collect()
}

#[test]
fn everyone_is_only_mentioned_with_the_tick() {
    let (http, bot) = (Http::new(""), Arc::new(Bot::for_test(&MODULES)));
    let site = site(&http, &bot, None);
    let channel = ChannelId::new(20);
    let send = |body: Value| {
        let action = action("message");
        let given = read_fields(action, &body);
        site.message(&Order { action, given }, channel)
    };
    let sent = |body| json!(send(body).unwrap());
    let quiet = sent(json!({"text": "@everyone <@&11> hallo"}));
    assert_eq!(quiet["allowed_mentions"]["parse"], json!([]));
    let loud = sent(json!({"text": "hallo <@&11>", "everyone": true}));
    assert_eq!(loud["allowed_mentions"]["parse"], json!(["everyone"]));
    assert_eq!(loud["content"], "@everyone hallo <@&11>");
    for bad in [
        json!({}),
        json!({"text": "a", "image": "http://a.de/b.png"}),
        json!({"text": "a", "label": "Klick", "link": "javascript:alert(1)"}),
        json!({"text": "a", "link": "https://a.de"}),
        json!({"text": "a", "colour": "rot"}),
    ] {
        assert!(matches!(send(bad), Err(Refused::Bad(_))));
    }
}
