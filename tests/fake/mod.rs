//! Nachgemachtes Discord: gerade so viel REST und Gateway, dass ein Bot online geht.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex,
    },
};

use axum::{
    http::{Method, StatusCode},
    response::IntoResponse,
    Json, Router,
};
use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::{net::TcpListener, sync::broadcast};
use tokio_tungstenite::tungstenite::Message;

pub struct Discord {
    /// Fuer `DiscordConnector::api`.
    pub url: String,
    pub shards: AtomicU32,
    /// Server insgesamt, verteilt auf die Verbindungen.
    pub guilds: u64,
    pub members: u64,
    /// Methode und Pfad jeder Anfrage.
    pub calls: Mutex<Vec<String>>,
    /// Nummern der Verbindungen in der Reihenfolge ihrer Anmeldung.
    pub identified: Mutex<Vec<(u64, u64)>>,
    /// Trennt die Verbindung mit dieser Nummer.
    pub cut: broadcast::Sender<u64>,
    /// Nimmt keine neuen Verbindungen an.
    pub closed: AtomicBool,
    /// Neue Verbindungen enden spaeter hart (RST), wie bei einem Ausfall des Netzes.
    pub hard: AtomicBool,
    /// Ereignisse fuer alle verbundenen Bots, etwa eine Nachricht.
    pub events: broadcast::Sender<(&'static str, Value)>,
    /// Eigene Antworten je Pfad, etwa für Mitglieder, oder je Methode und Pfad.
    pub answers: Mutex<HashMap<String, (u16, Value)>>,
}

pub fn guild_id(n: u64) -> u64 {
    (n + 1) << 22
}

pub async fn start(shards: u32, guilds: u64, members: u64) -> Arc<Discord> {
    let rest = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gateway = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ws = format!("ws://{}", gateway.local_addr().unwrap());
    let discord = Arc::new(Discord {
        url: format!("http://{}", rest.local_addr().unwrap()),
        shards: AtomicU32::new(shards),
        guilds,
        members,
        calls: Mutex::default(),
        identified: Mutex::default(),
        cut: broadcast::channel(16).0,
        events: broadcast::channel(256).0,
        closed: AtomicBool::new(false),
        hard: AtomicBool::new(false),
        answers: Mutex::default(),
    });

    let own = discord.clone();
    let answer = move |method: Method, uri: axum::http::Uri| {
        let own = own.clone();
        let ws = ws.clone();
        async move {
            let path = uri.path().rsplit_once("/v10").map_or("", |(_, end)| end);
            own.calls.lock().unwrap().push(format!("{method} {path}"));
            let set = {
                let all = own.answers.lock().unwrap();
                let exact = all.get(&format!("{method} {path}"));
                exact.or_else(|| all.get(path)).cloned()
            };
            if let Some((status, body)) = set {
                return (StatusCode::from_u16(status).unwrap(), Json(body)).into_response();
            }
            let shards = own.shards.load(Ordering::Relaxed);
            let limit =
                json!({"total": 1000, "remaining": 1000, "reset_after": 0, "max_concurrency": 1});
            Json(match path {
                "/users/@me" => user(),
                "/gateway" => json!({ "url": ws }),
                "/gateway/bot" => {
                    json!({"url": ws, "shards": shards, "session_start_limit": limit})
                }
                _ => json!([]),
            })
            .into_response()
        }
    };
    let app = Router::new().fallback(answer);
    tokio::spawn(async move { axum::serve(rest, app).await });
    let own = discord.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = gateway.accept().await {
            if !own.closed.load(Ordering::Relaxed) {
                if own.hard.load(Ordering::Relaxed) {
                    stream.set_zero_linger().unwrap();
                }
                tokio::spawn(talk(own.clone(), stream));
            }
        }
    });
    discord
}

fn user() -> Value {
    json!({"id": "99", "username": "Nova", "discriminator": "0", "avatar": null, "bot": true})
}

async fn talk(discord: Arc<Discord>, stream: tokio::net::TcpStream) {
    let Ok(ws) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    let (mut out, mut input) = ws.split();
    let mut cut = discord.cut.subscribe();
    let mut events = discord.events.subscribe();
    // `ready` vergibt 1 und 2.
    let mut number = 2;
    let mut shard = u64::MAX;
    let hello = json!({"op": 10, "d": {"heartbeat_interval": 41250}});
    if out.send(Message::Text(hello.to_string())).await.is_err() {
        return;
    }
    loop {
        let message = tokio::select! {
            message = input.next() => message,
            Ok(n) = cut.recv() => {
                if n == shard {
                    return;
                }
                continue;
            }
            event = events.recv() => {
                // Vor der Anmeldung bekommt niemand etwas, und wer nicht nachkommt, verpasst es.
                if let (Ok((name, data)), true) = (event, shard != u64::MAX) {
                    number += 1;
                    let event = json!({"op": 0, "s": number, "t": name, "d": data});
                    if out.send(Message::Text(event.to_string())).await.is_err() {
                        return;
                    }
                }
                continue;
            }
        };
        let text = match message {
            Some(Ok(Message::Text(text))) => text,
            Some(Ok(Message::Binary(raw))) => String::from_utf8(raw).unwrap(),
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
            _ => continue,
        };
        let v: Value = serde_json::from_str(&text).unwrap();
        let answers = match v["op"].as_u64() {
            Some(1) => vec![json!({"op": 11})],
            // Fortsetzen: Es ging nichts verloren.
            Some(6) => vec![json!({"op": 0, "s": 2, "t": "RESUMED", "d": {}})],
            Some(2) => {
                let at = |i: usize| v["d"]["shard"][i].as_u64().unwrap();
                let shards = at(1);
                shard = at(0);
                discord.identified.lock().unwrap().push((shard, shards));
                ready(&discord, shard, shards)
            }
            _ => vec![],
        };
        for answer in answers {
            if out.send(Message::Text(answer.to_string())).await.is_err() {
                return;
            }
        }
    }
}

fn ready(discord: &Discord, shard: u64, shards: u64) -> Vec<Value> {
    let own = (0..discord.guilds).map(guild_id);
    let own: Vec<_> = own.filter(|id| (id >> 22) % shards == shard).collect();
    let waiting: Vec<_> = own
        .iter()
        .map(|id| json!({"id": id.to_string(), "unavailable": true}))
        .collect();
    let ready = json!({"op": 0, "s": 1, "t": "READY", "d": {
        "v": 10, "user": user(), "guilds": waiting, "session_id": format!("s{shard}"),
        "resume_gateway_url": "ws://127.0.0.1:1", "shard": [shard, shards],
        "application": {"id": "77", "flags": 0}}});
    let guilds = own
        .iter()
        .map(|id| json!({"op": 0, "s": 2, "t": "GUILD_CREATE", "d": guild(*id, discord.members)}));
    std::iter::once(ready).chain(guilds).collect()
}

pub fn guild(id: u64, members: u64) -> Value {
    let channels: Vec<_> = (1..=20)
        .map(|n| {
            json!({"id": (id + n).to_string(), "type": 0, "name": format!("kanal-{n}"), "position": n,
                "permission_overwrites": [], "nsfw": false})
        })
        .collect();
    let role = json!({"id": id.to_string(), "name": "@everyone", "color": 0, "colors": {"primary_color": 0}, "hoist": false,
        "managed": false, "mentionable": false, "permissions": "1024", "position": 0, "flags": 0});
    json!({"id": id.to_string(), "name": format!("Server {}", id >> 22), "icon": null,
        "owner_id": "5", "afk_timeout": 300, "verification_level": 0,
        "default_message_notifications": 0, "explicit_content_filter": 0, "roles": [role],
        "emojis": [], "features": [], "mfa_level": 0, "system_channel_flags": 0,
        "joined_at": "2026-01-01T00:00:00Z", "large": false, "unavailable": false,
        "member_count": members, "voice_states": [], "members": [], "channels": channels,
        "threads": [], "presences": [], "premium_tier": 0, "preferred_locale": "de",
        "nsfw_level": 0, "stage_instances": [], "guild_scheduled_events": [], "stickers": [],
        "premium_progress_bar_enabled": false})
}
