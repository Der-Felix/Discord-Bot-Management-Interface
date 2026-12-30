//! Einstellungen je Server für die Weboberfläche: Kanäle, Rollen und Formulare.

use crate::discord::{tr, within};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use serenity::all::{
    ChannelId, ChannelType, GuildChannel, GuildId, Http, Member, Permissions, RoleId, UserId,
};

use super::{
    adventure, ai, applications, automod, bump, cases, channels, community, confess, custom, daily,
    describe, economy, feeds, fishing, games, language, levels, logs, modmail, music, panels, pets,
    privacy, protection, rank::Rank, rooms, setup, stats, temproles, tickets, welcome, Store,
};

/// Module mit eigenem Formular. Abos werden einzeln angelegt und entfernt.
pub const FORMS: [&str; 28] = [
    "privacy",
    "ping",
    "applications",
    "modmail",
    "welcome",
    "logs",
    "tickets",
    "levels",
    "automod",
    "protection",
    "moderation",
    "custom",
    "community",
    "economy",
    "games",
    "voice",
    "stats",
    "ai",
    "music",
    "reaction",
    "adventure",
    "pets",
    "fishing",
    "channels",
    "temproles",
    "daily",
    "confess",
    "bump",
];

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Text,
    Voice,
    Category,
}

#[derive(Serialize)]
pub struct Channel {
    id: ChannelId,
    name: String,
    kind: Kind,
}

#[derive(Serialize)]
pub struct Role {
    id: RoleId,
    name: String,
    /// Der Bot darf diese Rolle vergeben und wer das Formular ausfüllt auch.
    assignable: bool,
    #[serde(skip)]
    limit: Limit,
}

/// Warum eine Rolle nicht zur Wahl steht.
#[derive(Clone, Copy, PartialEq)]
enum Limit {
    None,
    Bot,
    Guest,
}

/// Was es auf dem Server gerade gibt.
#[derive(Default, Serialize)]
pub struct Places {
    channels: Vec<Channel>,
    roles: Vec<Role>,
    #[serde(skip)]
    me: Option<UserId>,
    #[serde(skip)]
    guest: Option<Rank>,
    /// Namen der Sounds. Ein eigener Befehl darf nicht genauso heißen.
    #[serde(skip)]
    pub sounds: Vec<String>,
}

impl Places {
    pub async fn fetch(http: &Http, id: UserId, guild: GuildId) -> Result<Self, String> {
        Self::fetch_for(http, id, guild, None).await
    }

    /// `guest`: Ein Gast vergibt nur Rollen, die er auch bei Discord vergeben könnte.
    pub async fn fetch_for(
        http: &Http,
        id: UserId,
        guild: GuildId,
        guest: Option<Rank>,
    ) -> Result<Self, String> {
        let (channels, roles, me) = futures::try_join!(
            http.get_channels(guild),
            http.get_guild_roles(guild),
            http.get_member(guild, id),
        )
        .map_err(|e| describe(&e))?;
        Ok(Self::new(channels, roles, &me, guild, guest))
    }

    /// Aus dem, was Discord geantwortet hat.
    pub(super) fn new(
        mut channels: Vec<GuildChannel>,
        mut roles: Vec<serenity::all::Role>,
        me: &Member,
        guild: GuildId,
        guest: Option<Rank>,
    ) -> Self {
        // Reihenfolge wie in Discord: Kanäle ohne Kategorie zuerst.
        let place = |id: Option<ChannelId>| {
            let found = id.and_then(|id| channels.iter().find(|c| c.id == id));
            found.map_or(-1, |c| i32::from(c.position))
        };
        let order: Vec<_> = channels
            .iter()
            .map(|c| (c.id, place(c.parent_id)))
            .collect();
        channels.sort_by_key(|c| {
            let parent = order.iter().find(|(id, _)| *id == c.id).map(|(_, p)| *p);
            (parent, c.position, c.id)
        });
        let channels = channels.into_iter().filter_map(|c| {
            let kind = match c.kind {
                ChannelType::Text | ChannelType::News => Kind::Text,
                ChannelType::Voice => Kind::Voice,
                ChannelType::Category => Kind::Category,
                _ => return None,
            };
            Some(Channel {
                id: c.id,
                name: c.name,
                kind,
            })
        });

        let own = roles.iter().filter(|r| me.roles.contains(&r.id));
        let top = own.map(|r| r.position).max().unwrap_or(0);
        roles.sort_by_key(|r| (std::cmp::Reverse(r.position), r.id));
        let roles = roles.into_iter().filter(|r| r.id.get() != guild.get());
        let roles = roles.map(|r| {
            let limit = match guest {
                _ if r.managed || r.position >= top => Limit::Bot,
                Some(rank) if !rank.may_give(&r) => Limit::Guest,
                _ => Limit::None,
            };
            Role {
                assignable: limit == Limit::None,
                limit,
                id: r.id,
                name: r.name,
            }
        });
        Self {
            channels: channels.collect(),
            roles: roles.collect(),
            me: Some(me.user.id),
            guest,
            sounds: vec![],
        }
    }

    /// Für alles, was der Bot danach von selbst mit Mitgliedern oder Nachrichten tut. Sonst
    /// bekäme ein Gast über eine Einstellung Rechte, die er in Discord nicht hat.
    pub(super) fn may(&self, need: Permissions) -> Result<(), String> {
        match self.guest {
            Some(rank) if !rank.may(need) => Err(setup::lacking(need)),
            _ => Ok(()),
        }
    }

    pub(super) fn me(&self) -> Option<UserId> {
        self.me
    }

    pub(super) fn role_name(&self, id: RoleId) -> &str {
        let found = self.roles.iter().find(|r| r.id == id);
        found.map_or("", |r| &r.name)
    }

    /// Entfernt Kanäle und Rollen, die es nicht mehr gibt. Sonst ließe sich das
    /// Formular nur dort wieder speichern, wo auch sie zu sehen sind.
    pub(super) fn forget_deleted(&self, form: &mut Value) {
        let known = |id: &Value| {
            let id = id.as_str().unwrap_or_default();
            let channel = |c: &Channel| c.id.to_string() == id;
            self.channels.iter().any(channel) || self.roles.iter().any(|r| r.id.to_string() == id)
        };
        for field in ["channel", "bye_channel", "log", "category", "role", "team"] {
            if form[field].is_string() && !known(&form[field]) {
                form[field] = Value::Null;
            }
        }
        if let Some(all) = form["ignored"].as_array_mut() {
            all.retain(known);
        }
        if let Some(all) = form["rewards"].as_array_mut() {
            all.retain(|r| known(&r["role"]));
        }
    }

    pub(super) fn channel(&self, id: Option<ChannelId>) -> Result<(), String> {
        self.place(id, Kind::Text, tr("Diesen Textkanal gibt es nicht mehr."))
    }

    pub(super) fn category(&self, id: Option<ChannelId>) -> Result<(), String> {
        self.place(
            id,
            Kind::Category,
            tr("Diese Kategorie gibt es nicht mehr."),
        )
    }

    pub(super) fn voice(&self, id: Option<ChannelId>) -> Result<(), String> {
        self.place(
            id,
            Kind::Voice,
            tr("Diesen Sprachkanal gibt es nicht mehr."),
        )
    }

    fn place(&self, id: Option<ChannelId>, kind: Kind, error: &str) -> Result<(), String> {
        let fits = |id| {
            let mut all = self.channels.iter();
            all.any(|c| c.id == id && c.kind == kind)
        };
        match id {
            Some(id) if !fits(id) => Err(error.into()),
            _ => Ok(()),
        }
    }

    pub(super) fn role(&self, id: Option<RoleId>) -> Result<(), String> {
        self.find(id).map(drop)
    }

    /// Für Rollen, die der Bot selbst vergeben soll.
    pub(super) fn assignable(&self, id: Option<RoleId>) -> Result<(), String> {
        match self.find(id)? {
            Some(r) if r.limit == Limit::Guest => Err(say!(
                "Die Rolle „{}“ darfst du nicht vergeben. Sie steht nicht unter deiner eigenen, darf mehr als du, oder dir fehlt „Rollen verwalten“."
                    | "You can't give the role \"{}\". It isn't below yours, has more permissions than you, or you lack \"Manage Roles\".",
                r.name
            )),
            Some(r) if !r.assignable => Err(say!(
                "Die Rolle „{}“ kann ich nicht vergeben. Meine höchste Rolle muss darüber stehen."
                    | "I can't give the role \"{}\". My highest role must be above it.",
                r.name
            )),
            _ => Ok(()),
        }
    }

    fn find(&self, id: Option<RoleId>) -> Result<Option<&Role>, String> {
        let Some(id) = id else {
            return Ok(None);
        };
        let found = self.roles.iter().find(|r| r.id == id);
        found
            .map(Some)
            .ok_or_else(|| tr("Diese Rolle gibt es nicht mehr.").into())
    }

    #[cfg(test)]
    pub(super) fn for_test() -> Self {
        let channel = |id, kind| Channel {
            id: ChannelId::new(id),
            name: format!("kanal-{id}"),
            kind,
        };
        let role = |id, assignable| Role {
            id: RoleId::new(id),
            name: format!("rolle-{id}"),
            assignable,
            limit: match assignable {
                true => Limit::None,
                false => Limit::Bot,
            },
        };
        Self {
            channels: vec![
                channel(1, Kind::Text),
                channel(2, Kind::Text),
                channel(3, Kind::Category),
                channel(4, Kind::Voice),
            ],
            roles: vec![role(10, true), role(11, false)],
            me: Some(UserId::new(99)),
            guest: None,
            sounds: vec!["hupe".into()],
        }
    }
}

pub(super) fn length(text: &str, max: usize) -> Result<(), String> {
    if text.chars().count() > max {
        return Err(say!(
            "Der Text darf höchstens {max} Zeichen haben."
                | "The text may have at most {max} characters."
        ));
    }
    Ok(())
}

/// Was in den Auswahlfeldern der Formulare steht, als Name und Wert.
pub fn choices() -> Value {
    json!({
        "punishments": protection::PUNISHMENTS,
        "languages": rooms::LANGUAGES,
        "counters": stats::COUNTERS,
        "models": ai::MODELS,
    })
}

/// Alle Einstellungen eines Servers. AutoMod fehlt, dessen Regeln stehen bei Discord.
pub fn view(store: &Store, guild: GuildId) -> Value {
    let all = || {
        json!({
            "ping": language::form(store, guild),
            "privacy": privacy::form(store, guild),
            "welcome": store.welcome.form(guild),
            "logs": store.logs.get(guild),
            "tickets": tickets::form(store, guild),
            "levels": levels::form(store, guild),
            "feeds": feeds::list(store, guild),
            "protection": protection::form(store, guild),
            "moderation": cases::form(store, guild),
            "custom": custom::form(store, guild),
            "community": community::form(store, guild),
            "economy": economy::form(store, guild),
            "games": games::form(store, guild),
            "voice": rooms::form(store, guild),
            "stats": stats::form(store, guild),
            "ai": ai::form(store, guild),
            "music": music::form(store, guild),
            "reaction": panels::Form::default(),
            "applications": applications::form(store, guild),
            "modmail": modmail::form(store, guild),
            "adventure": adventure::form(store, guild),
            "pets": pets::form(store, guild),
            "fishing": fishing::form(store, guild),
            "channels": channels::form(store, guild),
            "temproles": temproles::form(store, guild),
            "daily": daily::form(store, guild),
            "confess": confess::form(store, guild),
            "bump": bump::form(store, guild),
        })
    };
    within(store, guild, all)
}

/// Die Regeln von AutoMod für das Formular.
pub async fn rules(http: &Http, guild: GuildId) -> Result<Value, String> {
    Ok(json!(automod::form(http, guild).await?))
}

/// Eingelesenes Formular. So fallen Tippfehler auf, bevor Discord gefragt wird.
pub enum Form {
    /// Die Sprache steht beim Modul mit den Grundbefehlen.
    Ping(language::Form),
    Privacy(privacy::Form),
    Welcome(welcome::Welcome),
    Logs(logs::Logs),
    Tickets(tickets::Form),
    Levels(levels::Form),
    Automod(automod::Form),
    Protection(protection::Form),
    Moderation(cases::Form),
    Custom(custom::Form),
    Community(community::Form),
    Economy(economy::Form),
    Games(games::Form),
    Voice(rooms::Form),
    Stats(stats::Form),
    Ai(ai::Ai),
    Music(music::Form),
    Reaction(panels::Form),
    Applications(applications::Form),
    Modmail(modmail::Form),
    Adventure(adventure::Form),
    Pets(pets::Form),
    Fishing(fishing::Form),
    Channels(channels::Form),
    Temproles(temproles::Form),
    Daily(daily::Form),
    Confess(confess::Form),
    Bump(bump::Form),
}

impl Form {
    /// `None`, wenn die Daten nicht zum Modul passen.
    pub fn parse(module: &str, data: Value) -> Option<Self> {
        fn read<T: DeserializeOwned>(data: Value) -> Option<T> {
            serde_json::from_value(data).ok()
        }
        match module {
            "ping" => read(data).map(Self::Ping),
            "privacy" => read(data).map(Self::Privacy),
            "welcome" => read(data).map(Self::Welcome),
            "logs" => read(data).map(Self::Logs),
            "tickets" => read(data).map(Self::Tickets),
            "levels" => read(data).map(Self::Levels),
            "automod" => read(data).map(Self::Automod),
            "protection" => read(data).map(Self::Protection),
            "moderation" => read(data).map(Self::Moderation),
            "custom" => read(data).map(Self::Custom),
            "community" => read(data).map(Self::Community),
            "economy" => read(data).map(Self::Economy),
            "games" => read(data).map(Self::Games),
            "voice" => read(data).map(Self::Voice),
            "stats" => read(data).map(Self::Stats),
            "ai" => read(data).map(Self::Ai),
            "music" => read(data).map(Self::Music),
            "reaction" => read(data).map(Self::Reaction),
            "applications" => read(data).map(Self::Applications),
            "modmail" => read(data).map(Self::Modmail),
            "adventure" => read(data).map(Self::Adventure),
            "pets" => read(data).map(Self::Pets),
            "fishing" => read(data).map(Self::Fishing),
            "channels" => read(data).map(Self::Channels),
            "temproles" => read(data).map(Self::Temproles),
            "daily" => read(data).map(Self::Daily),
            "confess" => read(data).map(Self::Confess),
            "bump" => read(data).map(Self::Bump),
            _ => None,
        }
    }

    pub async fn apply(
        self,
        store: &Store,
        http: &Http,
        guild: GuildId,
        places: &Places,
    ) -> Result<(), String> {
        match self {
            Self::Ping(form) => {
                language::apply(store, guild, form);
                Ok(())
            }
            Self::Privacy(form) => privacy::apply(store, guild, form),
            Self::Welcome(form) => store.welcome.apply(guild, form, places),
            Self::Logs(form) => logs::apply(store, guild, form, places),
            Self::Tickets(form) => tickets::apply(store, http, guild, form, places).await,
            Self::Levels(form) => levels::apply(store, guild, form, places),
            Self::Automod(form) => automod::apply(http, guild, form, places).await,
            Self::Protection(form) => protection::apply(store, http, guild, form, places).await,
            Self::Moderation(form) => cases::apply(store, guild, form, places),
            Self::Custom(form) => custom::apply(store, guild, form, places),
            Self::Community(form) => community::apply(store, guild, form, places),
            Self::Economy(form) => economy::apply(store, guild, form, places),
            Self::Games(form) => games::apply(store, guild, form, places),
            Self::Voice(form) => rooms::apply(store, http, guild, form, places).await,
            Self::Stats(form) => stats::apply(store, http, guild, form, places).await,
            Self::Ai(form) => ai::apply(store, guild, form, places),
            Self::Music(form) => music::apply(store, guild, form, places),
            Self::Reaction(form) => panels::apply(store, http, guild, form, places).await,
            Self::Applications(form) => applications::apply(store, http, guild, form, places).await,
            Self::Modmail(form) => modmail::apply(store, guild, form, places),
            Self::Adventure(form) => adventure::apply(store, guild, form, places),
            Self::Pets(form) => pets::apply(store, guild, form, places),
            Self::Fishing(form) => fishing::apply(store, guild, form, places),
            Self::Channels(form) => channels::apply(store, guild, form, places),
            Self::Temproles(form) => temproles::apply(store, guild, form, places),
            Self::Daily(form) => daily::apply(store, guild, form, places),
            Self::Confess(form) => confess::apply(store, http, guild, form, places).await,
            Self::Bump(form) => bump::apply(store, guild, form, places),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::kit;

    const GUILD: GuildId = GuildId::new(5);

    async fn put(store: &Store, module: &str, data: Value) -> Result<(), String> {
        let form = Form::parse(module, data).ok_or("Format")?;
        let http = Http::new("");
        form.apply(store, &http, GUILD, &Places::for_test()).await
    }

    #[tokio::test]
    async fn guests_cannot_let_the_bot_do_what_they_may_not() {
        const BASE: Permissions = Permissions::MANAGE_GUILD;
        let channel = |minutes: u32, media: bool| {
            json!({"rules": [{"channel": "1", "thread": true, "emojis": "", "media": media,
                              "publish": false, "minutes": minutes}]})
        };
        let raid = |raid: bool, kind: &str, age: u32| {
            json!({"raid": raid, "joins": 5, "seconds": 10, "punishment": kind, "age": age,
                   "role": null, "panel": null})
        };
        let flow = |off: bool| {
            json!({"commands": [], "replies": [], "planned": [], "sticky": [],
                   "flows": [{"name": "Weg", "channel": "1", "delete": true, "off": off}]})
        };
        let channels = Permissions::MANAGE_CHANNELS;
        let both = channels | Permissions::MANAGE_MESSAGES;
        for (module, data, need) in [
            (
                "moderation",
                json!({"after": 1, "punishment": "ban"}),
                Permissions::BAN_MEMBERS,
            ),
            (
                "moderation",
                json!({"after": 1, "punishment": "kick"}),
                Permissions::KICK_MEMBERS,
            ),
            (
                "moderation",
                json!({"after": 1, "punishment": "timeout"}),
                Permissions::MODERATE_MEMBERS,
            ),
            (
                "moderation",
                json!({"after": 0, "punishment": "ban"}),
                Permissions::empty(),
            ),
            ("protection", raid(true, "ban", 0), Permissions::BAN_MEMBERS),
            (
                "protection",
                raid(false, "ban", 7),
                Permissions::KICK_MEMBERS,
            ),
            ("protection", raid(false, "ban", 0), Permissions::empty()),
            ("channels", channel(0, false), channels),
            ("channels", channel(1, false), both),
            ("channels", channel(0, true), both),
            ("custom", flow(false), Permissions::MANAGE_MESSAGES),
            ("custom", flow(true), Permissions::empty()),
        ] {
            let save = |store: Store, guest: Option<Permissions>| {
                let form = Form::parse(module, data.clone()).unwrap();
                async move {
                    let mut places = Places::for_test();
                    places.guest = guest.map(Rank::with);
                    let done = form.apply(&store, &Http::new(""), GUILD, &places).await;
                    (store, done)
                }
            };
            let (store, done) = save(Store::default(), Some(BASE)).await;
            assert_eq!(done.is_err(), !need.is_empty(), "{module} {data}");
            for one in need.iter() {
                let (_, done) = save(Store::default(), Some(BASE | (need - one))).await;
                assert!(
                    done.unwrap_err().contains("fehlt dir"),
                    "{module} {data} {one}"
                );
            }
            let (_, done) = save(Store::default(), Some(BASE | need)).await;
            assert_eq!(done, Ok(()), "{module} {data}");
            // Was jemand anderes eingestellt hat, steht beim Speichern nicht im Weg.
            let (store, done) = save(store, None).await;
            assert_eq!(done, Ok(()));
            assert_eq!(save(store, Some(BASE)).await.1, Ok(()), "{module} {data}");
        }
    }

    #[tokio::test]
    async fn forms_come_back_as_saved() {
        let store = Store::default();
        for (module, data) in [
            ("ping", json!({"language": "english"})),
            ("privacy", json!({"days": 14, "warnings": 90})),
            (
                "welcome",
                json!({"channel": "1", "text": "Hallo {user}", "role": "10", "picture": true,
                       "private": "Hi", "bye_channel": "2", "bye": "Tschüss"}),
            ),
            ("logs", json!({"channel": "2", "off": ["voice"]})),
            (
                "tickets",
                json!({"team": "11", "category": "3", "log": "1", "panel": null, "text": ""}),
            ),
            (
                "levels",
                json!({"channel": null, "silent": false, "text": "Level {level}", "rate": 150,
                       "ignored": ["1", "2"], "rewards": [{"level": 5, "role": "10"}]}),
            ),
            (
                "protection",
                json!({"raid": true, "joins": 5, "seconds": 10, "punishment": "ban",
                       "age": 7, "role": "10", "panel": null}),
            ),
            ("moderation", json!({"after": 3, "punishment": "kick"})),
            (
                "custom",
                json!({"commands": [{"name": "regeln", "about": "Die Regeln", "text": "Hallo {user}",
                                     "title": "Regeln", "colour": "#5865f2", "image": "",
                                     "footer": "Stand heute",
                                     "links": [{"label": "Mehr", "url": "https://example.org"}],
                                     "private": true, "ask": "optional", "hint": "Welche",
                                     "member": "required", "roles": ["10"], "channels": ["1"],
                                     "pause": 30, "role": "10", "action": "toggle", "to": "2",
                                     "off": false, "used": 0}],
                       "replies": [{"word": "hi", "text": "Hallo", "title": "", "colour": "",
                                    "image": "", "footer": "", "links": [], "exact": true,
                                    "emojis": "👋", "channels": ["1"], "pause": 10, "off": false}],
                       "flows": [{"name": "Willkommen", "when": "gained", "channel": null,
                                  "only": "all", "word": "", "role": "11", "text": "Hallo {user}",
                                  "title": "", "colour": "", "image": "", "footer": "",
                                  "links": [], "to": "1", "private": false, "give": "10",
                                  "take": null, "emojis": "", "thread": "", "delete": false,
                                  "pause": 0, "off": false}],
                       "planned": [{"id": 1, "channel": "1", "text": "Guten Morgen",
                                    "at": kit::now() + 3600, "every": 86400}],
                       "sticky": [{"channel": "2", "text": "Lies die Regeln"}]}),
            ),
            (
                "community",
                json!({"star_channel": "1", "star_count": 5, "birthday_channel": "2",
                       "birthday_role": "10", "idea_channel": null}),
            ),
            (
                "economy",
                json!({"unit": "Taler", "offers": [{"name": "VIP", "price": 50, "role": "10"}]}),
            ),
            ("games", json!({"channel": "1"})),
            (
                "adventure",
                json!({"channel": "1", "minutes": 5, "boss": 150, "duels": false}),
            ),
            (
                "pets",
                json!({"channel": null, "hours": 72, "contests": true}),
            ),
            ("fishing", json!({"channel": "2", "minutes": 3})),
            (
                "modmail",
                json!({"channel": "1", "team": "11", "greeting": "Danke, wir melden uns."}),
            ),
            (
                "applications",
                json!({"sheets": [{"id": 1, "name": "Team", "questions": ["Warum?", "Wie alt?"],
                                  "channel": "1", "team": "11", "role": "10", "open": true}],
                       "panel": null, "text": ""}),
            ),
            (
                "voice",
                json!({"rooms": false, "category": null, "read": "1", "language": "en-US"}),
            ),
            ("stats", json!({"counters": []})),
            (
                "ai",
                json!({"channel": "1", "persona": "Pirat", "model": "claude-haiku-5-5", "limit": 5}),
            ),
            (
                "music",
                json!({"djs": ["11", "10"],
                       "rights": {"add": "everyone", "skip": "dj", "steer": "dj", "queue": "team",
                                  "stop": "team", "sound": "dj", "lists": "everyone", "soundboard": "dj"},
                       "standard": {"volume": 60, "bass": "leicht", "treble": "aus", "effect": "8d"},
                       "autoplay": true, "home": "4", "link": "https://example.org/radio"}),
            ),
            (
                "channels",
                json!({"rules": [{"channel": "1", "thread": true, "emojis": "👍", "media": false,
                                  "publish": false, "minutes": 60}]}),
            ),
            ("temproles", json!({"role": "10", "days": 30})),
            (
                "daily",
                json!({"channel": "1", "hour": 18, "thread": true, "role": "11",
                       "questions": ["Wie geht es euch?"], "list": true}),
            ),
            (
                "confess",
                json!({"channel": "1", "review": "2", "pause": 10, "panel": null}),
            ),
            (
                "bump",
                json!({"on": true, "role": "11", "channel": null, "thanks": false}),
            ),
        ] {
            assert_eq!(put(&store, module, data.clone()).await, Ok(()), "{module}");
            assert_eq!(view(&store, GUILD)[module], data, "{module}");
        }
        let saved = view(&store, GUILD);
        let own = FORMS.iter().filter(|m| **m != "automod");
        for module in own {
            assert!(saved[module].is_object(), "{module}");
        }
        // Dieselben Daten noch einmal zu speichern ändert nichts, auch keine Nummern.
        for module in FORMS
            .iter()
            .filter(|m| **m != "automod" && **m != "reaction")
        {
            let done = put(&store, module, saved[module].clone()).await;
            assert_eq!(done, Ok(()), "{module}");
        }
        assert_eq!(view(&store, GUILD), saved);
    }

    #[test]
    fn deleted_places_are_forgotten() {
        let places = Places::for_test();
        let mut form = json!({"channel": "9", "log": "1", "role": "12", "team": "10", "text": "9",
                              "ignored": ["1", "9"],
                              "rewards": [{"level": 1, "role": "12"}, {"level": 2, "role": "10"}]});
        places.forget_deleted(&mut form);
        assert_eq!(form["channel"], Value::Null);
        assert_eq!(form["log"], "1");
        assert_eq!(form["role"], Value::Null);
        assert_eq!(form["team"], "10");
        assert_eq!(form["text"], "9");
        assert_eq!(form["ignored"], json!(["1"]));
        assert_eq!(form["rewards"], json!([{"level": 2, "role": "10"}]));
    }

    /// `base` mit einzelnen anderen Werten.
    fn changed(mut base: Value, new: Value) -> Value {
        let own = base.as_object_mut().unwrap();
        own.extend(new.as_object().unwrap().clone());
        base
    }

    fn protection(new: Value) -> Value {
        let base = json!({"raid": true, "joins": 5, "seconds": 10, "punishment": "ban", "age": 0});
        changed(base, new)
    }

    fn command(name: &str, text: &str) -> Value {
        json!({"commands": [{"name": name, "text": text}], "replies": [], "planned": [], "sticky": []})
    }

    fn sticky(lines: Value) -> Value {
        json!({"commands": [], "replies": [], "planned": [], "sticky": lines})
    }

    fn sheet(new: Value) -> Value {
        let base = json!({"name": "Team", "questions": ["Warum?"], "channel": "1", "open": true});
        json!({"sheets": [changed(base, new)], "panel": null, "text": ""})
    }

    fn rule(new: Value) -> Value {
        let base = json!({"channel": "1", "thread": true, "emojis": "", "media": false,
                          "publish": false, "minutes": 0});
        json!({"rules": [changed(base, new)]})
    }

    fn daily(new: Value) -> Value {
        let base = json!({"channel": "1", "hour": 9, "thread": false, "role": null,
                          "questions": ["Und?"], "list": true});
        changed(base, new)
    }

    fn music(new: Value) -> Value {
        let base = json!({"djs": ["10"], "rights": {}, "standard": null,
                          "autoplay": true, "home": null, "link": ""});
        changed(base, new)
    }

    fn planned(new: Value) -> Value {
        let base = json!({"channel": "1", "text": "x", "at": kit::now() + 60});
        json!({"commands": [], "replies": [], "planned": [changed(base, new)], "sticky": []})
    }

    #[tokio::test]
    async fn missed_repetitions_move_on_and_new_ones_get_a_number() {
        let store = Store::default();
        let past = kit::now() - 30;
        let data = planned(json!({"at": past, "every": 600, "id": 77}));
        assert_eq!(put(&store, "custom", data).await, Ok(()));
        let saved = view(&store, GUILD)["custom"]["planned"][0].take();
        // Eine fremde Nummer zählt nicht.
        assert_eq!(
            (&saved["id"], &saved["at"]),
            (&json!(1), &json!(past + 600))
        );
    }

    #[tokio::test]
    async fn bad_forms_change_nothing() {
        let store = Store::default();
        let before = view(&store, GUILD);
        for (module, data) in [
            // Kanal weg, Kategorie statt Kanal, fremde und zu hohe Rolle, zu langer Text.
            ("welcome", json!({"channel": "9"})),
            ("welcome", json!({"channel": "3"})),
            ("welcome", json!({"bye_channel": "9"})),
            ("welcome", json!({"role": "12"})),
            ("welcome", json!({"role": "11"})),
            ("welcome", json!({"private": "a".repeat(1001)})),
            ("welcome", json!({"channel": 0})),
            ("logs", json!({"channel": "9"})),
            ("logs", json!({"off": ["alles"]})),
            ("tickets", json!({"team": "10", "category": "1"})),
            ("tickets", json!({"team": "12"})),
            // Ohne Team kann niemand die Tickets sehen.
            ("tickets", json!({"panel": "1"})),
            ("levels", json!({"rate": 5})),
            ("levels", json!({"rate": 100, "ignored": ["9"]})),
            (
                "levels",
                json!({"rate": 100, "rewards": [{"level": 0, "role": "10"}]}),
            ),
            (
                "levels",
                json!({"rate": 100, "rewards": [{"level": 1, "role": "11"}]}),
            ),
            (
                "levels",
                json!({"rate": 100, "rewards": [{"level": 1, "role": "10"}, {"level": 1, "role": "10"}]}),
            ),
            ("feeds", json!({})),
            ("protection", protection(json!({"joins": 2}))),
            ("protection", protection(json!({"seconds": 601}))),
            ("protection", protection(json!({"punishment": "foltern"}))),
            ("protection", protection(json!({"age": 366}))),
            ("protection", protection(json!({"role": "11"}))),
            // Ohne Rolle hätte die Bestätigung keine Folge.
            ("protection", protection(json!({"panel": "1"}))),
            ("privacy", json!({"days": 0, "warnings": 90})),
            ("privacy", json!({"days": 366, "warnings": 90})),
            ("privacy", json!({"days": 30, "warnings": 0})),
            ("moderation", json!({"after": 21, "punishment": "kick"})),
            ("moderation", json!({"after": 3, "punishment": "off"})),
            ("custom", command("Ä b", "x")),
            ("custom", command("play", "x")),
            ("custom", command("hupe", "x")),
            ("custom", command("regeln", " ")),
            ("custom", command("regeln", &"a".repeat(2001))),
            (
                "custom",
                json!({"commands": [{"name": "a", "text": "x"}, {"name": "/A", "text": "y"}],
                       "replies": [], "planned": [], "sticky": []}),
            ),
            (
                "custom",
                json!({"commands": [], "planned": [],
                       "replies": [{"word": " ", "text": "x", "exact": false}], "sticky": []}),
            ),
            ("custom", planned(json!({"at": 1000}))),
            ("custom", planned(json!({"every": 599}))),
            ("custom", planned(json!({"channel": "4"}))),
            ("custom", planned(json!({"at": u64::MAX, "every": 600}))),
            ("custom", sticky(json!([{"channel": "3", "text": "x"}]))),
            ("custom", sticky(json!([{"channel": "1", "text": ""}]))),
            (
                "custom",
                sticky(json!([{"channel": "1", "text": "x"}, {"channel": "1", "text": "y"}])),
            ),
            ("modmail", json!({"channel": "4", "greeting": ""})),
            ("modmail", json!({"team": "12", "greeting": ""})),
            ("modmail", json!({"greeting": "a".repeat(1001)})),
            ("applications", sheet(json!({"name": " "}))),
            ("applications", sheet(json!({"name": "a".repeat(41)}))),
            ("applications", sheet(json!({"questions": []}))),
            (
                "applications",
                sheet(json!({"questions": ["a", "b", "c", "d", "e", "f"]})),
            ),
            (
                "applications",
                sheet(json!({"questions": ["a".repeat(101)]})),
            ),
            ("applications", sheet(json!({"channel": null}))),
            ("applications", sheet(json!({"role": "11"}))),
            ("applications", sheet(json!({"team": "12"}))),
            (
                "applications",
                json!({"sheets": [], "panel": "1", "text": ""}),
            ),
            ("community", json!({"star_count": 0})),
            ("community", json!({"star_count": 3, "birthday_role": "11"})),
            ("community", json!({"star_count": 3, "idea_channel": "3"})),
            (
                "economy",
                json!({"unit": "", "offers": [{"name": "a", "price": 0, "role": null}]}),
            ),
            (
                "economy",
                json!({"unit": "", "offers": [{"name": "a", "price": 1, "role": "11"}]}),
            ),
            (
                "economy",
                json!({"unit": "", "offers": [{"name": "a", "price": 1, "role": null},
                                              {"name": "A", "price": 1, "role": null}]}),
            ),
            ("economy", json!({"unit": "a".repeat(21), "offers": []})),
            ("games", json!({"channel": "4"})),
            ("adventure", json!({"channel": "4"})),
            ("adventure", json!({"minutes": 0})),
            ("adventure", json!({"boss": 301})),
            ("pets", json!({"hours": 11})),
            ("pets", json!({"channel": "9"})),
            ("fishing", json!({"minutes": 61})),
            ("fishing", json!({"channel": "3"})),
            ("voice", json!({"rooms": false, "language": "xx"})),
            (
                "voice",
                json!({"rooms": false, "language": "de-DE", "read": "3"}),
            ),
            ("stats", json!({"counters": ["alles"]})),
            ("ai", json!({"model": "gpt", "limit": 5})),
            ("ai", json!({"model": "claude-haiku-5-5", "limit": 0})),
            (
                "ai",
                json!({"model": "claude-haiku-5-5", "limit": 5, "persona": "a".repeat(1001)}),
            ),
            ("channels", rule(json!({"channel": "3"}))),
            ("channels", rule(json!({"channel": "9"}))),
            ("channels", rule(json!({"minutes": 100_000}))),
            ("channels", rule(json!({"emojis": "kein Emoji"}))),
            ("channels", rule(json!({"thread": false}))),
            ("temproles", json!({"role": "11", "days": 7})),
            ("temproles", json!({"role": "10", "days": 0})),
            ("daily", daily(json!({"hour": 24}))),
            ("daily", daily(json!({"channel": "3"}))),
            ("daily", daily(json!({"questions": [" "]}))),
            ("daily", daily(json!({"questions": ["a".repeat(301)]}))),
            ("daily", daily(json!({"questions": [], "list": false}))),
            (
                "confess",
                json!({"channel": "1", "review": "1", "pause": 5}),
            ),
            ("confess", json!({"channel": "1", "pause": 1441})),
            ("confess", json!({"panel": "1", "pause": 5})),
            ("bump", json!({"on": true, "role": "12", "thanks": true})),
            ("bump", json!({"on": true, "channel": "3", "thanks": true})),
            ("music", music(json!({"home": "1"}))),
            ("music", music(json!({"link": "http://127.0.0.1/"}))),
            ("music", music(json!({"djs": ["12"]}))),
            ("music", music(json!({"djs": ["10", "10"]}))),
            ("music", music(json!({"rights": {"stop": "niemand"}}))),
            ("music", music(json!({"rights": {"leave": "dj"}}))),
            (
                "music",
                music(
                    json!({"standard": {"volume": 201, "bass": "aus", "treble": "aus", "effect": "aus"}}),
                ),
            ),
            (
                "music",
                music(
                    json!({"standard": {"volume": 90, "bass": "aus", "treble": "aus", "effect": "x"}}),
                ),
            ),
            ("reaction", json!({"title": "Rollen", "roles": ["10"]})),
            (
                "reaction",
                json!({"title": "", "channel": "1", "roles": ["10"]}),
            ),
            (
                "reaction",
                json!({"title": "Rollen", "channel": "1", "roles": []}),
            ),
            (
                "reaction",
                json!({"title": "Rollen", "channel": "1", "roles": ["11"]}),
            ),
            (
                "reaction",
                json!({"title": "Rollen", "channel": "1", "roles": ["10", "10"]}),
            ),
        ] {
            assert!(put(&store, module, data.clone()).await.is_err(), "{data}");
        }
        assert_eq!(view(&store, GUILD), before);
    }
}
