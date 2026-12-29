//! Eigene RSS-Feeds verwalten und der Blick darauf, was Besucher von aussen sehen.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, Path},
    routing::{get, post, put},
    Extension, Json, Router,
};
use serde_json::{json, Value};

use super::{front, parse, Access, ApiResult, Bots};
use crate::{
    auth::Who,
    uptime::{
        feeds::{NewFeed, NewPost},
        Monitor,
    },
};

type Input<T> = Result<Json<T>, JsonRejection>;
type Shared = Extension<Arc<Monitor>>;
type Log = Extension<Arc<Access>>;
type Me = Extension<Who>;

/// Aendern koennen sie nur Admins: Was hier steht, liest das ganze Internet.
pub fn routes() -> Router<Bots> {
    Router::new()
        .route("/api/feeds", get(list).post(add))
        .route("/api/feeds/{feed}", put(change).delete(remove))
        .route("/api/feeds/{feed}/posts", post(write))
        .route(
            "/api/feeds/{feed}/posts/{post}",
            put(rewrite).delete(remove_post),
        )
        .route("/api/outside", get(outside))
        .route("/api/outside/feeds/{feed}", get(read))
}

async fn list(Extension(m): Shared) -> ApiResult<Json<Value>> {
    Ok(Json(json!({
        "feeds": m.feeds().await?,
        "start": format!("{}/feed/", m.home()),
        "local": m.url().is_none(),
    })))
}

async fn add(
    Extension(m): Shared,
    Extension(a): Log,
    Extension(who): Me,
    body: Input<NewFeed>,
) -> ApiResult<Json<Value>> {
    let title = m.save_feed(None, parse(body)?).await?;
    a.auth
        .log(&who, "", format!("Feed „{title}“ angelegt"))
        .await;
    list(Extension(m)).await
}

async fn change(
    Extension(m): Shared,
    Extension(a): Log,
    Extension(who): Me,
    Path(feed): Path<String>,
    body: Input<NewFeed>,
) -> ApiResult<Json<Value>> {
    let title = m.save_feed(Some(feed), parse(body)?).await?;
    a.auth
        .log(&who, "", format!("Feed „{title}“ geändert"))
        .await;
    list(Extension(m)).await
}

async fn remove(
    Extension(m): Shared,
    Extension(a): Log,
    Extension(who): Me,
    Path(feed): Path<String>,
) -> ApiResult<Json<Value>> {
    let title = m.remove_feed(feed).await?;
    a.auth
        .log(&who, "", format!("Feed „{title}“ gelöscht"))
        .await;
    list(Extension(m)).await
}

async fn write(
    Extension(m): Shared,
    Extension(a): Log,
    Extension(who): Me,
    Path(feed): Path<String>,
    body: Input<NewPost>,
) -> ApiResult<Json<Value>> {
    m.save_post(feed, None, parse(body)?).await?;
    a.auth.log(&who, "", "Beitrag im Feed veröffentlicht").await;
    list(Extension(m)).await
}

async fn rewrite(
    Extension(m): Shared,
    Extension(a): Log,
    Extension(who): Me,
    Path((feed, post)): Path<(String, String)>,
    body: Input<NewPost>,
) -> ApiResult<Json<Value>> {
    m.save_post(feed, Some(post), parse(body)?).await?;
    a.auth.log(&who, "", "Beitrag im Feed geändert").await;
    list(Extension(m)).await
}

async fn remove_post(
    Extension(m): Shared,
    Extension(a): Log,
    Extension(who): Me,
    Path((feed, post)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    m.remove_post(feed, post).await?;
    a.auth.log(&who, "", "Beitrag im Feed gelöscht").await;
    list(Extension(m)).await
}

/// Was ohne Anmeldung zu sehen ist.
async fn outside(Extension(m): Shared, Extension(a): Log) -> ApiResult<Json<Value>> {
    let texts = a.texts().await?;
    let bots = m.shown().await?.into_iter();
    let bots: Vec<_> = bots
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();
    let feeds = m.feeds().await?.into_iter().filter(|feed| feed.shown);
    let feeds: Vec<_> = feeds
        .map(|f| json!({ "id": f.id, "title": f.title, "path": format!("/feed/{}.xml", f.slug) }))
        .collect();
    let place = front::place(&a, &m).await?;
    Ok(Json(json!({
        "status": place.all,
        "bot": place.bots,
        "local": place.local,
        "front": place.front,
        // Feeds gibt es nur an der eigenen Adresse der Statusseite.
        "home": m.home(),
        "inside": m.url().is_none(),
        "bots": bots,
        "feeds": feeds,
        "imprint": !texts.imprint.is_empty(),
        "privacy": !texts.privacy.is_empty(),
    })))
}

async fn read(Extension(m): Shared, Path(feed): Path<String>) -> ApiResult<Json<Value>> {
    let (title, posts) = m.read_feed(feed).await?;
    Ok(Json(json!({ "title": title, "posts": posts })))
}
