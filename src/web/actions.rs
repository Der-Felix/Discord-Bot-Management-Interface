//! Aktionen je Server: die Liste für die Formulare und das Auslösen.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, FromRequestParts, Path, State},
    http::{request::Parts, Extensions, HeaderValue, StatusCode},
    Json,
};
use serde_json::{json, Map, Value};
use serenity::all::{Http, UserId};

use super::{
    guests::Acting,
    parse,
    settings::finish,
    sounds::{place, Place},
    ApiError, ApiResult, Manager,
};
use crate::{
    auth::{Guest, Who},
    discord::{
        actions::{Caller, Order, Refused, Site},
        Rank,
    },
};

/// Der Name, unter dem der Arbeiter handelt. Der Hauptprozess hat ihn geprüft.
#[derive(Clone)]
pub struct Named(pub String);

impl Named {
    /// Wer hinter einer Anfrage steht, so wie im Verlauf.
    pub fn of(all: &Extensions) -> Option<String> {
        let named = all.get::<Self>().map(|n| n.0.clone());
        named
            .or_else(|| all.get::<Who>().map(|who| who.name.clone()))
            .or_else(|| all.get::<Guest>().map(Guest::label))
    }

    /// Als Kopfzeile. Namen enthalten auch Zeichen, die dort nicht erlaubt sind.
    pub fn pack(name: &str) -> String {
        name.bytes().map(|b| format!("{b:02x}")).collect()
    }

    pub fn unpack(line: &HeaderValue) -> Option<Self> {
        let is_hex =
            |l: &&str| l.len().is_multiple_of(2) && l.bytes().all(|b| b.is_ascii_hexdigit());
        let line = line.to_str().ok().filter(is_hex)?;
        let pairs = line.as_bytes().chunks(2);
        let byte = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
        let bytes: Option<Vec<u8>> = pairs.map(byte).collect();
        let name = String::from_utf8(bytes?).ok()?;
        (!name.is_empty()).then_some(Self(name))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> ApiResult<Self> {
        let all = &parts.extensions;
        let unknown = || ApiError::new(StatusCode::FORBIDDEN, "Unbekanntes Konto.");
        let guest = match all.get::<Acting>() {
            // Ohne den Rang hat niemand geprüft, ob der Gast den Server verwaltet.
            Some(Acting(user)) if *user > 0 && all.get::<Rank>().is_some() => {
                Some(UserId::new(*user))
            }
            Some(_) => return Err(unknown()),
            None => None,
        };
        let name = Named::of(all).ok_or_else(unknown)?;
        Ok(Self { name, guest })
    }
}

impl From<Refused> for ApiError {
    fn from(refused: Refused) -> Self {
        let (status, text) = match refused {
            Refused::Unknown => (StatusCode::NOT_FOUND, "Diese Aktion gibt es nicht.".into()),
            Refused::Bad(text) => (StatusCode::BAD_REQUEST, text),
            Refused::Forbidden(text) => (StatusCode::FORBIDDEN, text),
            Refused::Stopped(text) => (StatusCode::CONFLICT, text),
            Refused::Away(text) => (StatusCode::BAD_GATEWAY, text),
        };
        Self::new(status, text)
    }
}

fn http(m: &Manager, (bot, ..): &Place) -> ApiResult<Http> {
    let missing = "Für diesen Bot ist kein Token hinterlegt.";
    let token = bot.token();
    let token = token.ok_or_else(|| ApiError::new(StatusCode::CONFLICT, missing))?;
    Ok(m.http(&token))
}

pub(super) async fn list(
    State(m): State<Arc<Manager>>,
    caller: Caller,
    Path((id, server)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let place = place(&m, &id, &server)?;
    let http = http(&m, &place)?;
    let (bot, me, guild, _) = place;
    let site = Site::fetch(&http, &bot, me, guild, caller).await?;
    Ok(Json(site.list()))
}

pub(super) async fn run(
    State(m): State<Arc<Manager>>,
    caller: Caller,
    Path((id, server, key)): Path<(String, String, String)>,
    body: Result<Json<Map<String, Value>>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let place = place(&m, &id, &server)?;
    let order = Order::read(&place.0, &key, parse(body)?)?;
    let http = http(&m, &place)?;
    let (bot, me, guild, _) = place;
    finish(async move {
        let site = Site::fetch(&http, &bot, me, guild, caller).await?;
        let text = site.run(order).await?;
        Ok(Json(json!({ "text": text })))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_survive_the_way_to_the_worker() {
        for name in ["felix", "Zoë 🎉", "a\r\nx-bmi-worker: 1"] {
            let line = HeaderValue::try_from(Named::pack(name)).unwrap();
            assert_eq!(Named::unpack(&line).unwrap().0, name);
        }
        for bad in ["", "f", "zz", "ff", "+1"] {
            let line = HeaderValue::from_static(bad);
            assert!(Named::unpack(&line).is_none(), "{bad}");
        }
    }
}
