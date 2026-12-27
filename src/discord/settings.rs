//! Einstellungen je Server für die Weboberfläche: Kanäle, Rollen und Formulare.

use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use serenity::all::{ChannelId, ChannelType, GuildId, Http, RoleId, UserId};

use super::{describe, feeds, levels, logs, tickets, welcome, Store};

/// Module mit eigenem Formular. Abos werden einzeln angelegt und entfernt.
pub const FORMS: [&str; 4] = ["welcome", "logs", "tickets", "levels"];

#[derive(Serialize)]
pub struct Channel {
    id: ChannelId,
    name: String,
    category: bool,
}

#[derive(Serialize)]
pub struct Role {
    id: RoleId,
    name: String,
    /// Der Bot darf diese Rolle vergeben.
    assignable: bool,
}

/// Was es auf dem Server gerade gibt.
#[derive(Default, Serialize)]
pub struct Places {
    channels: Vec<Channel>,
    roles: Vec<Role>,
}

impl Places {
    pub async fn fetch(http: &Http, me: UserId, guild: GuildId) -> Result<Self, String> {
        let (mut channels, mut roles, me) = futures::try_join!(
            http.get_channels(guild),
            http.get_guild_roles(guild),
            http.get_member(guild, me),
        )
        .map_err(|e| describe(&e))?;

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
            let category = match c.kind {
                ChannelType::Text | ChannelType::News => false,
                ChannelType::Category => true,
                _ => return None,
            };
            Some(Channel {
                id: c.id,
                name: c.name,
                category,
            })
        });

        let own = roles.iter().filter(|r| me.roles.contains(&r.id));
        let top = own.map(|r| r.position).max().unwrap_or(0);
        roles.sort_by_key(|r| (std::cmp::Reverse(r.position), r.id));
        let roles = roles.into_iter().filter(|r| r.id.get() != guild.get());
        let roles = roles.map(|r| Role {
            assignable: !r.managed && r.position < top,
            id: r.id,
            name: r.name,
        });
        Ok(Self {
            channels: channels.collect(),
            roles: roles.collect(),
        })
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
        self.place(id, false, "Diesen Textkanal gibt es nicht mehr.")
    }

    pub(super) fn category(&self, id: Option<ChannelId>) -> Result<(), String> {
        self.place(id, true, "Diese Kategorie gibt es nicht mehr.")
    }

    fn place(&self, id: Option<ChannelId>, category: bool, error: &str) -> Result<(), String> {
        let fits = |id| {
            let mut all = self.channels.iter();
            all.any(|c| c.id == id && c.category == category)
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
            Some(r) if !r.assignable => Err(format!(
                "Die Rolle „{}“ kann ich nicht vergeben. Meine höchste Rolle muss darüber stehen.",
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
            .ok_or_else(|| "Diese Rolle gibt es nicht mehr.".into())
    }

    #[cfg(test)]
    pub(super) fn for_test() -> Self {
        let channel = |id, category| Channel {
            id: ChannelId::new(id),
            name: format!("kanal-{id}"),
            category,
        };
        let role = |id, assignable| Role {
            id: RoleId::new(id),
            name: format!("rolle-{id}"),
            assignable,
        };
        Self {
            channels: vec![channel(1, false), channel(2, false), channel(3, true)],
            roles: vec![role(10, true), role(11, false)],
        }
    }
}

pub(super) fn length(text: &str, max: usize) -> Result<(), String> {
    if text.chars().count() > max {
        return Err(format!("Der Text darf höchstens {max} Zeichen haben."));
    }
    Ok(())
}

/// Alle Einstellungen eines Servers.
pub fn view(store: &Store, guild: GuildId) -> Value {
    json!({
        "welcome": store.welcome.form(guild),
        "logs": store.logs.get(guild),
        "tickets": tickets::form(store, guild),
        "levels": levels::form(store, guild),
        "feeds": feeds::list(store, guild),
    })
}

/// Eingelesenes Formular. So fallen Tippfehler auf, bevor Discord gefragt wird.
pub enum Form {
    Welcome(welcome::Welcome),
    Logs(logs::Logs),
    Tickets(tickets::Form),
    Levels(levels::Form),
}

impl Form {
    /// `None`, wenn die Daten nicht zum Modul passen.
    pub fn parse(module: &str, data: Value) -> Option<Self> {
        fn read<T: DeserializeOwned>(data: Value) -> Option<T> {
            serde_json::from_value(data).ok()
        }
        match module {
            "welcome" => read(data).map(Self::Welcome),
            "logs" => read(data).map(Self::Logs),
            "tickets" => read(data).map(Self::Tickets),
            "levels" => read(data).map(Self::Levels),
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
            Self::Welcome(form) => store.welcome.apply(guild, form, places),
            Self::Logs(form) => logs::apply(store, guild, form, places),
            Self::Tickets(form) => tickets::apply(store, http, guild, form, places).await,
            Self::Levels(form) => levels::apply(store, guild, form, places),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUILD: GuildId = GuildId::new(5);

    async fn put(store: &Store, module: &str, data: Value) -> Result<(), String> {
        let form = Form::parse(module, data).ok_or("Format")?;
        let http = Http::new("");
        form.apply(store, &http, GUILD, &Places::for_test()).await
    }

    #[tokio::test]
    async fn forms_come_back_as_saved() {
        let store = Store::default();
        for (module, data) in [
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
        ] {
            assert_eq!(put(&store, module, data.clone()).await, Ok(()), "{module}");
            assert_eq!(view(&store, GUILD)[module], data, "{module}");
        }
        assert!(FORMS.iter().all(|m| view(&store, GUILD)[m].is_object()));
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
        ] {
            assert!(put(&store, module, data.clone()).await.is_err(), "{data}");
        }
        assert_eq!(view(&store, GUILD), before);
    }
}
