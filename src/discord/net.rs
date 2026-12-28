//! Abrufe aus dem Netz mit Größenlimit und Schutz vor internen Adressen.

use crate::discord::tr;
use std::time::Duration;

use reqwest::{
    header::{HeaderMap, HeaderValue, USER_AGENT},
    Method,
};
use serde_json::Value;

use super::music;

/// Größer ist kein Feed und keine Antwort eines Dienstes.
const MAX_BODY: usize = 4 * 1024 * 1024;
const TIME: Duration = Duration::from_secs(20);
pub const AGENT: &str = concat!(
    "DiscordBot (https://github.com/Der-Felix/Discord-Bot-Management-Interface, ",
    env!("CARGO_PKG_VERSION"),
    ")"
);
const UNREACHABLE: &str = "Der Dienst ist gerade nicht erreichbar.";

pub async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let url = music::parse_url(url).ok_or(tr("Diese Adresse ist nicht erlaubt."))?;
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(AGENT));
    let run = async {
        let client = music::client().map_err(|_| tr(UNREACHABLE))?;
        let request = client.get(url).headers(headers).send();
        let mut response = request.await.map_err(|_| tr(UNREACHABLE))?;
        let status = response.status();
        if !status.is_success() {
            return Err(say!(
                "Die Adresse antwortet mit Fehler {}." | "The address answers with error {}.",
                status.as_u16()
            ));
        }
        let mut body = vec![];
        while let Some(part) = response.chunk().await.map_err(|_| tr(UNREACHABLE))? {
            body.extend_from_slice(&part);
            if body.len() > MAX_BODY {
                return Err(tr("Die Antwort ist zu groß.").into());
            }
        }
        Ok(body)
    };
    let done = tokio::time::timeout(TIME, run).await;
    done.unwrap_or_else(|_| Err(tr(UNREACHABLE).into()))
}

/// Sendet JSON und liefert Status und Antwort. Weiterleitungen gibt es nicht, damit
/// ein Schlüssel im Kopf der Anfrage nie woanders landet.
pub async fn post(
    url: &str,
    headers: &[(&'static str, &str)],
    body: &Value,
    time: Duration,
) -> Result<(u16, Value), String> {
    send(Method::POST, url, headers, body, time).await
}

pub async fn send(
    method: Method,
    url: &str,
    headers: &[(&'static str, &str)],
    body: &Value,
    time: Duration,
) -> Result<(u16, Value), String> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(time)
        .build()
        .map_err(|_| tr(UNREACHABLE))?;
    let mut request = client
        .request(method, url)
        .header("content-type", "application/json")
        .body(body.to_string());
    for (name, value) in headers {
        let mut value = HeaderValue::from_str(value).map_err(|_| tr(UNREACHABLE))?;
        value.set_sensitive(true);
        request = request.header(*name, value);
    }
    let response = request.send().await.map_err(|_| tr(UNREACHABLE))?;
    let status = response.status().as_u16();
    let bytes = response.bytes().await.map_err(|_| tr(UNREACHABLE))?;
    Ok((status, serde_json::from_slice(&bytes).unwrap_or_default()))
}

/// Adresse mit angehängten Suchwerten, richtig kodiert.
pub fn link(base: &str, query: &[(&str, &str)]) -> String {
    let url = reqwest::Url::parse_with_params(base, query);
    url.map_or_else(|_| base.to_owned(), Into::into)
}

pub async fn json(url: &str) -> Result<Value, String> {
    let body = fetch(url).await?;
    serde_json::from_slice(&body)
        .map_err(|_| tr("Der Dienst hat unverständlich geantwortet.").into())
}
