//! Gaeste: Leute, die auf Discord einen Server verwalten und sich mit ihrem Discord-Konto
//! anmelden. Sie haben kein Konto im Dashboard und sehen nur ihre eigenen Server bei Bots,
//! die der Besitzer dafuer freigegeben hat.
//!
//! Von Discord bleiben nur Nummer, Name und die passenden Server. Das Zugangstoken wird
//! sofort wieder ungueltig gemacht und nie gespeichert.

use std::{collections::HashSet, time::Duration};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{redirect::Policy, Client, RequestBuilder, StatusCode, Url};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use super::{hex, id, invalid, random, Auth, Denied, Result};
use crate::{discord::kit::now, secret::Secret};

pub const DISCORD: &str = "https://discord.com";
/// Danach fragt Discord neu, wer man ist und was man verwaltet.
pub const GUEST: Duration = Duration::from_secs(12 * 3600);
/// So lange darf der Weg zu Discord und zurueck dauern.
pub const AWAY: Duration = Duration::from_secs(600);
/// Je Discord-Konto.
const MAX_SESSIONS: i64 = 5;
/// Mehr Server hat bei Discord niemand.
const MAX_SERVERS: usize = 200;
const MAX_ANSWER: usize = 1024 * 1024;
const SLOW: Duration = Duration::from_secs(10);
/// Rechte bei Discord: Administrator oder „Server verwalten“.
const MANAGES: u64 = 1 << 3 | 1 << 5;
const UNREACHABLE: &str = "Discord antwortet gerade nicht. Versuche es gleich noch einmal.";

/// Die Anwendung bei Discord. Ihr Geheimnis verlaesst den Server nie.
#[derive(Debug, PartialEq, Serialize)]
pub struct Application {
    pub client: String,
    /// Nur Discord-Konten mit Zwei-Faktor-Anmeldung.
    pub second: bool,
}

// Absichtlich kein `Debug`: enthaelt das Geheimnis im Klartext.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewApplication {
    pub client: String,
    /// Fehlt, wenn das gespeicherte bleiben soll.
    pub secret: Option<String>,
    pub second: bool,
}

/// Ein angemeldeter Gast. Kein `Who`: Was fuer Konten gilt, gilt fuer ihn nie.
#[derive(Clone, Debug, PartialEq)]
pub struct Guest {
    pub user: u64,
    pub name: String,
    pub servers: HashSet<String>,
    /// Von wo die Anfrage kommt. Das weiss nur `web`.
    pub source: String,
}

impl Guest {
    /// So steht er im Verlauf.
    pub fn label(&self) -> String {
        format!("Discord: {} ({})", self.name, self.user)
    }
}

/// Wen Discord bestaetigt hat.
#[derive(Debug, PartialEq)]
pub struct Visitor {
    user: String,
    name: String,
    /// Server, die er gerade verwaltet.
    pub manages: HashSet<String>,
}

pub(super) struct Door {
    /// Im Test ein nachgemachtes Discord.
    base: String,
    client: Client,
    /// Fremde sollen nicht beliebig viele Anfragen an Discord ausloesen.
    places: Semaphore,
}

impl Door {
    pub fn new(base: &str) -> Self {
        let client = Client::builder()
            .https_only(base.starts_with("https://"))
            .redirect(Policy::none())
            .timeout(SLOW)
            .user_agent("discord-bmi")
            .build();
        Self {
            base: base.to_owned(),
            client: client.unwrap_or_default(),
            places: Semaphore::new(4),
        }
    }

    fn url(&self, end: &str) -> String {
        format!("{}/api/v10/{end}", self.base)
    }

    /// Antwort von Discord. Der Text im Fehler enthielte Geheimnisse, deshalb nur der Status.
    async fn ask(&self, req: RequestBuilder) -> Result<(StatusCode, Vec<u8>)> {
        let failed = |_| Denied::Unavailable(UNREACHABLE);
        let mut res = req.send().await.map_err(failed)?;
        let mut body = vec![];
        while let Some(part) = res.chunk().await.map_err(failed)? {
            body.extend_from_slice(&part);
            if body.len() > MAX_ANSWER {
                return Err(Denied::Unavailable(UNREACHABLE));
            }
        }
        Ok((res.status(), body))
    }

    async fn read<T: serde::de::DeserializeOwned>(&self, end: &str, token: &str) -> Result<T> {
        let req = self.client.get(self.url(end)).bearer_auth(token);
        let (status, body) = self.ask(req).await?;
        let read = serde_json::from_slice(&body).ok();
        read.filter(|_| status.is_success())
            .ok_or(Denied::Unavailable(UNREACHABLE))
    }

    async fn token(&self, app: &Stored, form: &[(&str, &str)]) -> Result<Option<Token>> {
        let req = self.client.post(self.url("oauth2/token"));
        let req = req.basic_auth(&app.client, Some(app.secret.expose()));
        let (status, body) = self.ask(req.form(form)).await?;
        match status.as_u16() {
            200..=299 => Ok(serde_json::from_slice(&body).ok()),
            // Falscher Code oder falsches Geheimnis.
            400 | 401 => Ok(None),
            _ => Err(Denied::Unavailable(UNREACHABLE)),
        }
    }

    /// Macht ein Zugangstoken ungueltig. Es laeuft sonst erst nach einer Woche ab.
    async fn revoke(&self, app: &Stored, token: &str) {
        let req = self.client.post(self.url("oauth2/token/revoke"));
        let req = req.basic_auth(&app.client, Some(app.secret.expose()));
        let done = self.ask(req.form(&[("token", token)])).await;
        if !done.is_ok_and(|(status, _)| status.is_success()) {
            tracing::warn!("Discord hat ein Zugangstoken nicht zurückgenommen");
        }
    }
}

// Absichtlich kein `Debug`.
struct Stored {
    client: String,
    secret: Secret,
    second: bool,
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

#[derive(Deserialize)]
struct User {
    id: String,
    username: String,
    #[serde(default)]
    mfa_enabled: bool,
}

#[derive(Deserialize)]
struct Server {
    id: String,
    #[serde(default)]
    owner: bool,
    permissions: String,
}

impl Server {
    fn is_managed(&self) -> bool {
        let rights = self.permissions.parse::<u64>().unwrap_or(0);
        self.owner || rights & MANAGES != 0
    }
}

fn is_number(id: &str) -> bool {
    id.len() <= 20 && id.parse::<u64>().is_ok_and(|id| id > 0)
}

fn stored(db: &Connection) -> Result<Option<Stored>> {
    let query = "SELECT client, secret, second FROM discord";
    let row = db.query_row(query, [], |r| {
        Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?))
    });
    let Some((client, secret, second)) = row.optional()? else {
        return Ok(None);
    };
    let Some(secret) = Secret::unseal_password(&secret) else {
        tracing::error!("Das Geheimnis für die Anmeldung mit Discord ist nicht lesbar");
        return Err(Denied::Failed);
    };
    Ok(Some(Stored {
        client,
        secret,
        second,
    }))
}

/// Was Discord zurueckschicken muss. Aus dem Cookie abgeleitet, damit die Adresszeile den
/// Wert des Cookies nicht verraet.
fn state(verifier: &str) -> String {
    hex(&Sha256::digest(format!("state:{verifier}")))
}

impl Auth {
    /// Nur fuer Tests: ein nachgemachtes Discord.
    pub fn with_discord(mut self, base: &str) -> Self {
        self.door = Door::new(base);
        self
    }

    async fn application(&self) -> Result<Stored> {
        let found = self.db(|db| stored(db)).await?;
        found.ok_or(Denied::Missing)
    }

    pub async fn discord(&self) -> Result<Option<Application>> {
        self.db(|db| {
            let query = "SELECT client, second FROM discord";
            let row = db.query_row(query, [], |r| {
                Ok(Application {
                    client: r.get(0)?,
                    second: r.get(1)?,
                })
            });
            Ok(row.optional()?)
        })
        .await
    }

    /// Prueft Nummer und Geheimnis bei Discord, bevor beides gespeichert wird.
    pub async fn set_discord(&self, new: NewApplication) -> Result<()> {
        let client = new.client.trim().to_owned();
        if !is_number(&client) {
            return invalid("Die Client-ID besteht nur aus Ziffern.");
        }
        let secret = match new.secret.filter(|s| !s.trim().is_empty()) {
            Some(secret) => Secret::parse_password(secret.trim()),
            None => {
                let old = self.db(|db| stored(db)).await?;
                old.filter(|old| old.client == client).map(|old| old.secret)
            }
        };
        let Some(secret) = secret else {
            return invalid("Trag auch das Client-Secret ein.");
        };
        let app = Stored {
            client,
            secret,
            second: new.second,
        };
        let form = [("grant_type", "client_credentials"), ("scope", "identify")];
        let Some(token) = self.door.token(&app, &form).await? else {
            return invalid("Discord nimmt diese Client-ID mit diesem Client-Secret nicht an.");
        };
        self.door.revoke(&app, &token.access_token).await;
        let Some(sealed) = app.secret.seal() else {
            return Err(Denied::Failed);
        };
        self.change(move |tx| {
            tx.execute("DELETE FROM discord", [])?;
            // Wer sich unter den alten Regeln angemeldet hat, tut es noch einmal.
            tx.execute("DELETE FROM guests", [])?;
            tx.execute(
                "INSERT INTO discord VALUES (?1, ?2, ?3)",
                (app.client, sealed, app.second),
            )?;
            Ok(())
        })
        .await
    }

    pub async fn drop_discord(&self) -> Result<()> {
        self.change(|tx| {
            tx.execute("DELETE FROM guests", [])?;
            tx.execute("DELETE FROM discord", [])?;
            Ok(())
        })
        .await
    }

    /// Wert fuer das Cookie und die Adresse bei Discord. `home` ist dort eingetragen.
    pub async fn begin_discord(&self, home: &str) -> Result<(String, String)> {
        let app = self.application().await?;
        let verifier = random()?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let mut url = Url::parse(&format!("{}/oauth2/authorize", self.door.base))
            .map_err(|_| Denied::Failed)?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &app.client)
            .append_pair("scope", "identify guilds")
            .append_pair("redirect_uri", home)
            .append_pair("state", &state(&verifier))
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("prompt", "none");
        Ok((verifier, url.into()))
    }

    /// Loest den Code ein, den Discord dem Browser mitgegeben hat.
    pub async fn finish_discord(
        &self,
        verifier: &str,
        given: &str,
        code: &str,
        home: &str,
    ) -> Result<Visitor> {
        const AGAIN: &str = "Diese Anmeldung gilt nicht mehr. Versuche es noch einmal.";
        // Sonst koennte eine fremde Seite jemanden mit einem fremden Discord-Konto anmelden.
        if verifier.len() != 64 || state(verifier) != given || !(1..=200).contains(&code.len()) {
            return invalid(AGAIN);
        }
        let place = tokio::time::timeout(SLOW, self.door.places.acquire()).await;
        let Ok(Ok(_place)) = place else {
            return Err(Denied::Unavailable(UNREACHABLE));
        };
        let app = self.application().await?;
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", home),
            ("code_verifier", verifier),
        ];
        let Some(Token { access_token }) = self.door.token(&app, &form).await? else {
            return invalid(AGAIN);
        };
        let found = tokio::try_join!(
            self.door.read::<User>("users/@me", &access_token),
            self.door
                .read::<Vec<Server>>("users/@me/guilds", &access_token),
        );
        self.door.revoke(&app, &access_token).await;
        let (user, servers) = found?;
        if !is_number(&user.id) {
            return Err(Denied::Unavailable(UNREACHABLE));
        }
        if app.second && !user.mfa_enabled {
            return Err(Denied::Forbidden(
                "Schalte zuerst bei Discord die Zwei-Faktor-Anmeldung ein: Einstellungen → Mein Account.",
            ));
        }
        let servers = servers.into_iter().take(MAX_SERVERS);
        let manages = servers.filter(|s| is_number(&s.id) && s.is_managed());
        let allowed = |c: &char| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '#');
        Ok(Visitor {
            name: user.username.chars().filter(allowed).take(32).collect(),
            user: user.id,
            manages: manages.map(|s| s.id).collect(),
        })
    }

    /// `servers` sind die Server, auf denen auch ein freigegebener Bot ist.
    pub async fn admit_guest(&self, visitor: Visitor, servers: Vec<String>) -> Result<String> {
        let token = random()?;
        let session = id(&token);
        let servers = serde_json::to_string(&servers).map_err(|_| Denied::Failed)?;
        self.change(move |tx| {
            tx.execute("DELETE FROM guests WHERE created <= ?1", [oldest()])?;
            tx.execute(
                "DELETE FROM guests WHERE user = ?1 AND id NOT IN (SELECT id FROM guests
                 WHERE user = ?1 ORDER BY created DESC, rowid DESC LIMIT ?2)",
                (&visitor.user, MAX_SESSIONS - 1),
            )?;
            tx.execute(
                "INSERT INTO guests VALUES (?1, ?2, ?3, ?4, ?5)",
                (session, visitor.user, visitor.name, servers, now() as i64),
            )?;
            Ok(token)
        })
        .await
    }

    pub async fn guest(&self, token: String) -> Result<Option<Guest>> {
        self.db(move |db| {
            let mut query = db.prepare_cached(
                "SELECT user, name, servers FROM guests WHERE id = ?1 AND created > ?2
                 AND EXISTS (SELECT 1 FROM discord)",
            )?;
            let row = query.query_row((id(&token), oldest()), |r| {
                Ok((r.get::<_, String>(0)?, r.get(1)?, r.get::<_, String>(2)?))
            });
            let Some((user, name, servers)) = row.optional()? else {
                return Ok(None);
            };
            let user = user.parse().map_err(|_| Denied::Failed)?;
            let servers = serde_json::from_str(&servers).map_err(|_| Denied::Failed)?;
            Ok(Some(Guest {
                user,
                name,
                servers,
                source: String::new(),
            }))
        })
        .await
    }

    pub async fn sign_out_guest(&self, token: String) -> Result<()> {
        self.db(move |db| {
            db.execute("DELETE FROM guests WHERE id = ?1", [id(&token)])?;
            Ok(())
        })
        .await
    }

    /// Bots, deren Server ihre Verwalter selbst einstellen duerfen.
    pub async fn open_bots(&self) -> Result<HashSet<String>> {
        self.db(|db| {
            let mut query = db.prepare_cached("SELECT bot FROM open_bots")?;
            let all = query.query_map([], |r| r.get(0))?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    pub async fn open_bot(&self, bot: String, open: bool) -> Result<()> {
        self.db(move |db| {
            let query = match open {
                true => "INSERT INTO open_bots VALUES (?1) ON CONFLICT DO NOTHING",
                false => "DELETE FROM open_bots WHERE bot = ?1",
            };
            db.execute(query, [bot])?;
            Ok(())
        })
        .await
    }
}

fn oldest() -> i64 {
    now() as i64 - GUEST.as_secs() as i64
}
