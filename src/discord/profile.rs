//! Profil eines Bots bei Discord: Name, Bilder und Beschreibung, dazu eigene Angaben je
//! Server. Gespeichert wird hier nichts, Discord behält alles selbst.

use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Map, Value};
use serenity::{
    all::{CurrentUser, GuildId, Http, HttpError, LightMethod, UserId},
    http::{Request, Route},
};

use super::{describe, net};
use crate::secret::Secret;

const MAX_IMAGE: usize = 8 * 1024 * 1024;
const MAX_ABOUT: usize = 400;
/// Bilder brauchen beim Hochladen etwas Zeit.
const TIME: Duration = Duration::from_secs(45);
const BUSY: &str =
    "Discord nimmt die Änderung gerade nicht an. Das passiert nach mehreren Änderungen kurz hintereinander, versuch es später noch einmal.";

/// Fehlt: bleibt. `null`: wird entfernt. Sonst eine Bilddatei als Data-URL.
type Image = Option<Option<String>>;

fn given<'de, D: Deserializer<'de>>(d: D) -> Result<Image, D::Error> {
    Option::deserialize(d).map(Some)
}

#[derive(Serialize)]
pub struct Profile {
    username: String,
    avatar: Option<String>,
    banner: Option<String>,
    about: String,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Edit {
    username: Option<String>,
    about: Option<String>,
    #[serde(deserialize_with = "given")]
    avatar: Image,
    #[serde(deserialize_with = "given")]
    banner: Image,
}

#[derive(Serialize)]
pub struct Local {
    nick: Option<String>,
    avatar: Option<String>,
    banner: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalEdit {
    /// Leer entfernt den eigenen Namen auf diesem Server.
    nick: Option<String>,
    #[serde(deserialize_with = "given")]
    avatar: Image,
    #[serde(deserialize_with = "given")]
    banner: Image,
}

fn check_image(image: &Image) -> Result<(), String> {
    let Some(Some(data)) = image else {
        return Ok(());
    };
    let body = ["png", "jpeg", "gif"]
        .iter()
        .find_map(|kind| data.strip_prefix(&format!("data:image/{kind};base64,")))
        .ok_or("Bilder müssen PNG, JPEG oder GIF sein.")?;
    let base64 = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=');
    if body.is_empty() || !body.bytes().all(base64) {
        return Err("Das Bild ist beschädigt.".into());
    }
    if body.len() / 4 * 3 > MAX_IMAGE {
        return Err("Ein Bild darf höchstens 8 MiB groß sein.".into());
    }
    Ok(())
}

fn check_name(name: &str, least: usize) -> Result<(), String> {
    let length = name.chars().count();
    if !(least..=32).contains(&length) || name.contains(char::is_control) {
        return Err(format!("Der Name muss {least} bis 32 Zeichen lang sein."));
    }
    Ok(())
}

impl Edit {
    pub fn checked(mut self) -> Result<Self, String> {
        if let Some(name) = &mut self.username {
            *name = name.trim().to_owned();
            check_name(name, 2)?;
            let lower = name.to_lowercase();
            let reserved = ["@", "#", ":", "```", "discord"];
            if reserved.iter().any(|r| lower.contains(r)) || lower == "everyone" || lower == "here"
            {
                return Err(
                    "Discord erlaubt im Namen kein @, #, : und nicht das Wort „discord“.".into(),
                );
            }
        }
        if let Some(about) = &mut self.about {
            *about = about.trim().to_owned();
            if about.chars().count() > MAX_ABOUT {
                return Err(format!(
                    "Die Beschreibung darf höchstens {MAX_ABOUT} Zeichen lang sein."
                ));
            }
        }
        check_image(&self.avatar)?;
        check_image(&self.banner)?;
        Ok(self)
    }
}

impl LocalEdit {
    pub fn checked(mut self) -> Result<Self, String> {
        if let Some(nick) = &mut self.nick {
            *nick = nick.trim().to_owned();
            check_name(nick, 0)?;
        }
        check_image(&self.avatar)?;
        check_image(&self.banner)?;
        Ok(self)
    }
}

/// Discord nennt den Grund oft erst in den Einzelheiten.
fn explain(e: &serenity::Error) -> String {
    if let serenity::Error::Http(HttpError::UnsuccessfulRequest(r)) = e {
        if let Some(detail) = r.error.errors.first() {
            return format!("Discord lehnt das ab: {}", detail.message);
        }
    }
    describe(e)
}

async fn limited<T>(
    action: impl std::future::Future<Output = serenity::Result<T>>,
) -> Result<T, String> {
    match tokio::time::timeout(TIME, action).await {
        Ok(result) => result.map_err(|e| explain(&e)),
        Err(_) => Err(BUSY.into()),
    }
}

fn images(map: &mut Map<String, Value>, avatar: Image, banner: Image) {
    for (key, image) in [("avatar", avatar), ("banner", banner)] {
        if let Some(image) = image {
            map.insert(key.into(), json!(image));
        }
    }
}

pub async fn show(token: &Secret) -> Result<Profile, String> {
    let http = Http::new(token.expose());
    let (me, app) = limited(async {
        tokio::try_join!(http.get_current_user(), http.get_current_application_info())
    })
    .await?;
    Ok(Profile {
        username: me.name.to_string(),
        avatar: me.avatar_url(),
        banner: me.banner_url(),
        about: app.description,
    })
}

/// Liefert den Bot nach der Änderung, falls sich Name oder Bilder ändern sollten.
pub async fn save(token: &Secret, edit: Edit) -> Result<Option<CurrentUser>, String> {
    let mut map = Map::new();
    if let Some(name) = edit.username {
        map.insert("username".into(), json!(name));
    }
    images(&mut map, edit.avatar, edit.banner);
    let mut user = None;
    if !map.is_empty() {
        let http = Http::new(token.expose());
        user = Some(limited(http.edit_profile(&map)).await?);
    }
    if let Some(about) = edit.about {
        let done = describe_app(token, &about).await;
        if let (Err(e), true) = (&done, user.is_some()) {
            return Err(format!(
                "Name und Bilder sind gespeichert, die Beschreibung nicht. {e}"
            ));
        }
        done?;
    }
    Ok(user)
}

/// Die Beschreibung der Anwendung steht im Profil des Bots unter „Über mich“.
async fn describe_app(token: &Secret, about: &str) -> Result<(), String> {
    let url = "https://discord.com/api/v10/applications/@me";
    let bearer = format!("Bot {}", token.expose());
    let headers = [
        ("authorization", bearer.as_str()),
        ("user-agent", net::AGENT),
    ];
    let body = json!({ "description": about });
    match net::send(reqwest::Method::PATCH, url, &headers, &body, TIME).await? {
        (200..=299, _) => Ok(()),
        (429, _) => Err(BUSY.into()),
        (status, answer) => Err(format!(
            "Discord antwortet mit {status}: {}",
            answer["message"].as_str().unwrap_or("Unbekannter Fehler")
        )),
    }
}

fn picture(guild: GuildId, user: UserId, folder: &str, hash: &Value) -> Option<String> {
    let hash = hash.as_str()?;
    let end = if hash.starts_with("a_") { "gif" } else { "png" };
    Some(format!(
        "https://cdn.discordapp.com/guilds/{guild}/users/{user}/{folder}/{hash}.{end}?size=512"
    ))
}

fn local(guild: GuildId, user: UserId, member: &Value) -> Local {
    Local {
        nick: member["nick"].as_str().map(Into::into),
        avatar: picture(guild, user, "avatars", &member["avatar"]),
        banner: picture(guild, user, "banners", &member["banner"]),
    }
}

pub async fn show_local(token: &Secret, guild: GuildId, user: UserId) -> Result<Local, String> {
    let http = Http::new(token.expose());
    let route = Route::GuildMember {
        guild_id: guild,
        user_id: user,
    };
    let member: Value = limited(http.fire(Request::new(route, LightMethod::Get))).await?;
    Ok(local(guild, user, &member))
}

pub async fn save_local(
    token: &Secret,
    guild: GuildId,
    user: UserId,
    edit: LocalEdit,
) -> Result<Local, String> {
    let mut map = Map::new();
    if let Some(nick) = edit.nick {
        map.insert("nick".into(), json!(Some(nick).filter(|n| !n.is_empty())));
    }
    images(&mut map, edit.avatar, edit.banner);
    if map.is_empty() {
        return show_local(token, guild, user).await;
    }
    let http = Http::new(token.expose());
    let route = Route::GuildMemberMe { guild_id: guild };
    let body = Value::Object(map).to_string().into_bytes();
    let request = Request::new(route, LightMethod::Patch).body(Some(body));
    let member: Value = limited(http.fire(request)).await?;
    Ok(local(guild, user, &member))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(value: Value) -> Result<Edit, String> {
        serde_json::from_value::<Edit>(value)
            .map_err(|e| e.to_string())?
            .checked()
    }

    #[test]
    fn missing_fields_stay_and_null_removes() {
        let e = edit(json!({"username": " Nova ", "avatar": null})).unwrap();
        assert_eq!(e.username.as_deref(), Some("Nova"));
        assert_eq!((e.avatar, e.banner), (Some(None), None));
        let mut map = Map::new();
        images(&mut map, Some(None), None);
        assert_eq!(Value::Object(map), json!({"avatar": null}));
    }

    #[test]
    fn names_and_images_are_checked() {
        for ok in [
            json!({"username": "Türsteher"}),
            json!({"about": ""}),
            json!({"banner": "data:image/gif;base64,R0lGODlh"}),
        ] {
            assert!(edit(ok.clone()).is_ok(), "{ok}");
        }
        let large = format!(
            "data:image/png;base64,{}",
            "A".repeat(MAX_IMAGE / 3 * 4 + 8)
        );
        for bad in [
            json!({"username": "A"}),
            json!({"username": "Mein Discord Bot"}),
            json!({"username": "everyone"}),
            json!({"about": "a".repeat(401)}),
            json!({"avatar": "https://example.org/a.png"}),
            json!({"avatar": "data:image/svg+xml;base64,PHN2Zz4="}),
            json!({"avatar": "data:image/png;base64,\"><b>"}),
            json!({"avatar": large}),
            json!({"token": "x"}),
        ] {
            assert!(edit(bad).is_err());
        }
        let nick = |n: &str| {
            LocalEdit {
                nick: Some(n.into()),
                ..Default::default()
            }
            .checked()
        };
        assert!(nick("").is_ok() && nick(&"a".repeat(33)).is_err());
    }

    #[tokio::test]
    #[ignore = "braucht Internet"]
    async fn every_request_reaches_discord() {
        let token = Secret::parse(&format!("{0}.{0}.{0}", "a".repeat(20))).unwrap();
        let (guild, user) = (GuildId::new(5), UserId::new(7));
        let nick = LocalEdit {
            nick: Some("Nova".into()),
            ..Default::default()
        };
        let name = edit(json!({"username": "Nova"})).unwrap();
        let answers = [
            show(&token).await.err(),
            save(&token, name).await.err(),
            describe_app(&token, "Hallo").await.err(),
            show_local(&token, guild, user).await.err(),
            save_local(&token, guild, user, nick).await.err(),
        ];
        for answer in answers {
            let answer = answer.unwrap();
            assert!(answer.contains("401"), "{answer}");
        }
    }

    #[test]
    fn server_pictures_get_their_address() {
        let (guild, user) = (GuildId::new(5), UserId::new(7));
        let member = json!({"nick": null, "avatar": "a_12", "banner": "34"});
        let l = local(guild, user, &member);
        let base = "https://cdn.discordapp.com/guilds/5/users/7";
        assert_eq!(l.nick, None);
        assert_eq!(l.avatar, Some(format!("{base}/avatars/a_12.gif?size=512")));
        assert_eq!(l.banner, Some(format!("{base}/banners/34.png?size=512")));
    }
}
