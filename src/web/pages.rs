//! Fehlerseiten fuer Browser. Alle anderen bekommen dieselbe Antwort als JSON.

use std::{panic::AssertUnwindSafe, sync::LazyLock};

use axum::{
    body::to_bytes,
    extract::Request,
    http::{header, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures::FutureExt;
use sha2::{Digest, Sha256};

use super::ApiError;
use crate::legal::escape;

const PAGE: &str = include_str!("../../web/error.html");

/// Die Seite bringt alles mit, damit sie auch erscheint, wenn sonst nichts geht. Erlaubt ist nur
/// genau diese Gestaltung.
static CSP: LazyLock<HeaderValue> = LazyLock::new(|| {
    let style = PAGE
        .split_once("<style>")
        .and_then(|(_, rest)| rest.split_once("</style>"));
    let print = STANDARD.encode(Sha256::digest(style.map_or("", |(style, _)| style)));
    let csp = format!(
        "default-src 'none'; style-src 'sha256-{print}'; base-uri 'none'; form-action 'none'; \
         frame-ancestors 'none'"
    );
    HeaderValue::try_from(csp).unwrap_or(HeaderValue::from_static("default-src 'none'"))
});

fn words(status: StatusCode) -> (&'static str, &'static str) {
    match status.as_u16() {
        400 => ("Damit kann der Server nichts anfangen", "Die Adresse oder die Anfrage ist nicht richtig aufgebaut."),
        401 => ("Bitte melde dich an", "Diese Seite gibt es nur mit einem Konto."),
        403 => ("Hier geht es nicht weiter", "Diese Adresse ist gesperrt, oder dir fehlt das Recht dafür."),
        404 => ("Diese Seite gibt es nicht", "Vielleicht ist sie umgezogen, oder in der Adresse steckt ein Tippfehler."),
        405 => ("So geht es nicht", "Diese Adresse lässt sich nicht auf diese Weise aufrufen."),
        413 => ("Das ist zu groß", "So viel nimmt der Server auf einmal nicht an."),
        429 => ("Kurz durchatmen", "Von deinem Anschluss kamen sehr viele Anfragen. Warte eine Minute und versuche es noch einmal."),
        502 => ("Discord antwortet nicht", "Der Server ist erreichbar, bekommt aber selbst gerade keine Antwort."),
        503 | 504 => ("Gerade nicht verfügbar", "Der Server startet neu oder ist überlastet. Versuche es gleich noch einmal."),
        _ if status.is_client_error() => ("Das hat nicht geklappt", "Der Server konnte mit dieser Anfrage nichts anfangen."),
        _ => ("Da ist etwas schiefgegangen", "Der Fehler liegt beim Server, nicht bei dir. Was genau war, steht in seinem Protokoll."),
    }
}

/// `text` ersetzt die allgemeine Erklaerung.
pub fn error_page(status: StatusCode, text: &str) -> Response {
    let (title, usual) = words(status);
    // Steht dasselbe schon in der Ueberschrift, sagt der uebliche Text mehr.
    let text = match text.trim_end_matches('.') {
        "" => usual,
        same if same == title => usual,
        _ => text,
    };
    let page = PAGE
        .replace("{{code}}", status.as_str())
        .replace("{{title}}", title)
        .replace("{{text}}", &escape(text));
    let mut res = (status, page).into_response();
    let h = res.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
    ] {
        h.insert(name, HeaderValue::from_static(value));
    }
    h.insert(header::CONTENT_SECURITY_POLICY, CSP.clone());
    res
}

/// Ob ein Mensch die Antwort als Seite sieht. Skripte der Seite fragen nach JSON oder allem.
fn is_visit(req: &Request) -> bool {
    let accept = req.headers().get(header::ACCEPT);
    let html = accept.is_some_and(|v| v.to_str().is_ok_and(|v| v.contains("text/html")));
    html && matches!(*req.method(), Method::GET | Method::HEAD)
        && !req.uri().path().starts_with("/api/")
}

/// Ganz aussen: macht aus Fehlern Seiten und faengt Abstuerze ab, damit niemand vor einer
/// abgerissenen Verbindung sitzt.
pub async fn dress(req: Request, next: Next) -> Response {
    let visit = is_visit(&req);
    let res = AssertUnwindSafe(next.run(req)).catch_unwind().await;
    let res = res.unwrap_or_else(|_| {
        let text = "Auf dem Server ist ein Fehler passiert. Näheres steht in seinem Protokoll.";
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, text).into_response()
    });
    let status = res.status();
    if !visit || !status.is_client_error() && !status.is_server_error() {
        return res;
    }
    let (parts, body) = res.into_parts();
    let body = to_bytes(body, 16 * 1024).await.unwrap_or_default();
    let said = serde_json::from_slice::<serde_json::Value>(&body).ok();
    let said = said.as_ref().and_then(|said| said["error"].as_str());
    let mut page = error_page(status, said.unwrap_or(""));
    // Was die Antwort sonst mitbrachte, etwa HSTS, gilt auch fuer die Seite.
    for (name, value) in &parts.headers {
        if !page.headers().contains_key(name) && *name != header::CONTENT_LENGTH {
            page.headers_mut().insert(name, value.clone());
        }
    }
    page
}
