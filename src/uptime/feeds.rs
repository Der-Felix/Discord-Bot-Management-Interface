//! Eigene RSS-Feeds: Beitraege aus dem Dashboard und auf Wunsch die Stoerungen der
//! oeffentlichen Bots.
//!
//! Jeder Feed liegt fertig im Speicher. Wer ihn abruft, erreicht nie die Datenbank.

use std::{collections::HashMap, fmt::Write};

use axum::body::Bytes;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use super::{invalid, length, Error, Monitor, Result, SHORT};
use crate::{
    auth,
    discord::kit::{date, now},
    manager::{lock, Watch},
};

const MAX_FEEDS: i64 = 20;
const MAX_POSTS: i64 = 100;
/// So viele Eintraege stehen hoechstens in einem Feed.
const SHOWN: usize = 50;
const MAX_TITLE: usize = 120;
const MAX_ABOUT: usize = 500;
const MAX_TEXT: usize = 4000;
const MAX_LINK: usize = 1000;
const MAX_SLUG: usize = 40;

/// Neu in Fassung 9.
pub const SCHEMA: &str = "
CREATE TABLE feeds (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    about TEXT NOT NULL,
    link TEXT NOT NULL,
    shown INTEGER NOT NULL,
    incidents INTEGER NOT NULL,
    created INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE posts (
    id TEXT PRIMARY KEY,
    feed TEXT NOT NULL REFERENCES feeds (id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    text TEXT NOT NULL,
    link TEXT NOT NULL,
    at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX posts_of_feed ON posts (feed, at);
";

#[derive(Debug, Serialize)]
pub struct Feed {
    pub id: String,
    /// Steht in der Adresse.
    pub slug: String,
    pub title: String,
    pub about: String,
    pub link: String,
    /// Die Statusseite nennt ihn. Sonst findet ihn nur, wer die Adresse kennt.
    pub shown: bool,
    /// Meldungen und Ausfaelle der Bots auf der Statusseite gehoeren dazu.
    pub incidents: bool,
    pub posts: Vec<Post>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Post {
    pub id: String,
    pub title: String,
    pub text: String,
    pub link: String,
    pub at: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewFeed {
    pub slug: String,
    pub title: String,
    pub about: String,
    pub link: String,
    pub shown: bool,
    pub incidents: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPost {
    pub title: String,
    pub text: String,
    pub link: String,
}

/// Was jeder Besucher ueber einen Feed wissen darf.
#[derive(Clone, Serialize)]
pub struct Listed {
    pub title: String,
    pub path: String,
}

/// Fertige Dateien nach Namen, dazu die Liste fuer die Statusseite.
#[derive(Default)]
pub(super) struct Ready {
    files: HashMap<String, Bytes>,
    pub listed: Vec<Listed>,
}

#[cfg(test)]
impl Ready {
    pub fn file(&self, slug: &str) -> Bytes {
        self.files[slug].clone()
    }
}

pub(super) fn tidy(text: &str, what: &str, least: usize, most: usize) -> Result<String> {
    // Andere Steuerzeichen sind in XML verboten und machten den ganzen Feed unlesbar.
    let allowed = |c: &char| !c.is_control() && !matches!(c, '\u{fffe}' | '\u{ffff}') || *c == '\n';
    let text: String = text.replace("\r\n", "\n").chars().filter(allowed).collect();
    let text = text.trim();
    match (least..=most).contains(&text.chars().count()) {
        true => Ok(text.to_owned()),
        false if least > 0 => invalid(format!("{what} braucht {least} bis {most} Zeichen.")),
        false => invalid(format!("{what} darf höchstens {most} Zeichen haben.")),
    }
}

/// Leer oder eine Adresse im Web.
fn web(raw: &str) -> Result<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    let url = reqwest::Url::parse(raw).ok().filter(|url| {
        matches!(url.scheme(), "https" | "http")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.as_str().len() <= MAX_LINK
    });
    match url {
        Some(url) => Ok(url.into()),
        None => invalid("Ein Link muss mit https:// oder http:// beginnen."),
    }
}

impl NewFeed {
    fn check(self) -> Result<Self> {
        let slug = self.slug.trim().to_ascii_lowercase();
        let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if !(2..=MAX_SLUG).contains(&slug.len())
            || !slug.bytes().all(allowed)
            || slug.starts_with('-')
            || slug.ends_with('-')
        {
            return invalid(format!(
                "Die Adresse braucht 2 bis {MAX_SLUG} Zeichen: Kleinbuchstaben ohne Umlaute, \
                 Ziffern und Bindestriche."
            ));
        }
        Ok(Self {
            slug,
            title: tidy(&self.title, "Der Titel", 1, MAX_TITLE)?,
            about: tidy(&self.about, "Die Beschreibung", 0, MAX_ABOUT)?,
            link: web(&self.link)?,
            ..self
        })
    }
}

impl NewPost {
    fn check(self) -> Result<Self> {
        Ok(Self {
            title: tidy(&self.title, "Der Titel", 1, MAX_TITLE)?,
            text: tidy(&self.text, "Der Text", 0, MAX_TEXT)?,
            link: web(&self.link)?,
        })
    }
}

fn posts(tx: &Transaction, feed: &str) -> Result<Vec<Post>> {
    let mut query = tx.prepare_cached(
        "SELECT id, title, text, link, at FROM posts WHERE feed = ?1 ORDER BY at DESC, id",
    )?;
    let all = query.query_map([feed], |r| {
        Ok(Post {
            id: r.get(0)?,
            title: r.get(1)?,
            text: r.get(2)?,
            link: r.get(3)?,
            at: r.get(4)?,
        })
    })?;
    Ok(all.collect::<rusqlite::Result<_>>()?)
}

fn all(tx: &Transaction) -> Result<Vec<Feed>> {
    let mut query = tx.prepare_cached(
        "SELECT id, slug, title, about, link, shown, incidents FROM feeds ORDER BY title, slug",
    )?;
    let found = query.query_map([], |r| {
        Ok(Feed {
            id: r.get(0)?,
            slug: r.get(1)?,
            title: r.get(2)?,
            about: r.get(3)?,
            link: r.get(4)?,
            shown: r.get(5)?,
            incidents: r.get(6)?,
            posts: vec![],
        })
    })?;
    let mut feeds: Vec<Feed> = found.collect::<rusqlite::Result<_>>()?;
    for feed in &mut feeds {
        feed.posts = posts(tx, &feed.id)?;
    }
    Ok(feeds)
}

/// Stoerungen der Bots, die auf der Statusseite stehen. Beginn und Ende sind zwei
/// Eintraege, sonst erfaehrt ein Leser nie vom Ende.
fn incidents(tx: &Transaction, bots: &[Watch], page: &str, now: u64) -> Result<Vec<Post>> {
    let at = now as i64;
    let mut found = vec![];
    for bot in bots {
        let shown = "SELECT shown FROM status WHERE bot = ?1";
        let shown = tx.query_row(shown, [&bot.id], |r| r.get(0)).optional()?;
        if shown != Some(true) {
            continue;
        }
        let link = format!("{page}/{}", bot.id);
        let mut add = |id: String, at: i64, title: String, text: String| {
            found.push(Post {
                id,
                title,
                text,
                link: link.clone(),
                at,
            });
        };
        let mut query = tx.prepare_cached(
            // Eine geplante Wartung kommt erst mit ihrem Beginn dazu, sie laesst sich noch absagen.
            "SELECT id, title, text, started, iif(ended <= ?2, ended, NULL) FROM incidents
             WHERE bot = ?1 AND (ended IS NULL OR started <= ?2)",
        )?;
        let mut rows = query.query(params![bot.id, at])?;
        while let Some(r) = rows.next()? {
            let (id, title): (i64, String) = (r.get(0)?, r.get(1)?);
            let title = format!("{}: {title}", bot.name);
            if let Some(ended) = r.get(4)? {
                let text = "Diese Meldung ist beendet.".to_owned();
                let title = format!("Beendet – {title}");
                add(format!("meldung-{id}-ende"), ended, title, text);
            }
            add(format!("meldung-{id}"), r.get(3)?, title, r.get(2)?);
        }
        let mut query = tx.prepare_cached(
            "SELECT id, started, ended FROM outages
             WHERE bot = ?1 AND coalesce(ended, ?2) - started >= ?3",
        )?;
        let mut rows = query.query(params![bot.id, at, SHORT as i64])?;
        while let Some(r) = rows.next()? {
            let (id, started, ended): (i64, i64, Option<i64>) = (r.get(0)?, r.get(1)?, r.get(2)?);
            if let Some(ended) = ended {
                let text = format!("Der Ausfall dauerte {}.", length(ended - started));
                let title = format!("{} ist wieder online", bot.name);
                add(format!("ausfall-{id}-ende"), ended, title, text);
            }
            let title = format!("{} ist nicht erreichbar", bot.name);
            add(format!("ausfall-{id}"), started, title, String::new());
        }
    }
    Ok(found)
}

/// Fuer XML. In `description` steht HTML, dort also doppelt.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// Zeit, wie RSS sie verlangt, in UTC.
fn moment(at: i64) -> String {
    let (days, time) = (at.div_euclid(86_400), at.rem_euclid(86_400));
    let (day, month, year) = date(days);
    // Der 1.1.1970 war ein Donnerstag.
    let weekday = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][days.rem_euclid(7) as usize];
    let months = "JanFebMarAprMayJunJulAugSepOctNovDec";
    let start = (month as usize - 1) * 3;
    format!(
        "{weekday}, {day:02} {} {year:04} {:02}:{:02}:{:02} GMT",
        &months[start..start + 3],
        time / 3600,
        time / 60 % 60,
        time % 60,
    )
}

fn write(feed: &Feed, posts: &[Post], page: &str) -> String {
    let home = match feed.link.as_str() {
        "" => page,
        link => link,
    };
    let about = match feed.about.as_str() {
        "" => &feed.title,
        about => about,
    };
    let own = format!("{page}/feed/{}.xml", feed.slug);
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n<channel>\n\
         <title>{}</title>\n<link>{}</link>\n<description>{}</description>\n\
         <language>de</language>\n\
         <atom:link href=\"{}\" rel=\"self\" type=\"application/rss+xml\"/>\n",
        escape(&feed.title),
        escape(home),
        escape(about),
        escape(&own),
    );
    if let Some(newest) = posts.first() {
        let _ = writeln!(out, "<lastBuildDate>{}</lastBuildDate>", moment(newest.at));
    }
    for post in posts {
        let link = match post.link.as_str() {
            "" => home,
            link => link,
        };
        let text = escape(&post.text).replace('\n', "<br>");
        let _ = writeln!(
            out,
            "<item>\n<title>{}</title>\n<link>{}</link>\n<description>{}</description>\n\
             <guid isPermaLink=\"false\">{}</guid>\n<pubDate>{}</pubDate>\n</item>",
            escape(&post.title),
            escape(link),
            escape(&text),
            escape(&post.id),
            moment(post.at),
        );
    }
    out + "</channel>\n</rss>\n"
}

/// Baut alle Feeds neu. `page` ist die Adresse der Statusseite.
pub(super) fn ready(tx: &Transaction, bots: &[Watch], page: &str, now: u64) -> Result<Ready> {
    let mut ready = Ready::default();
    let mut events = None;
    for feed in all(tx)? {
        let mut posts = feed.posts.clone();
        if feed.incidents {
            if events.is_none() {
                events = Some(incidents(tx, bots, page, now)?);
            }
            posts.extend(events.iter().flatten().cloned());
        }
        posts.sort_by_key(|post| std::cmp::Reverse(post.at));
        posts.truncate(SHOWN);
        let file = write(&feed, &posts, page).into();
        if feed.shown {
            ready.listed.push(Listed {
                title: feed.title,
                path: format!("/feed/{}.xml", feed.slug),
            });
        }
        ready.files.insert(feed.slug, file);
    }
    Ok(ready)
}

impl Monitor {
    /// Die fertige Datei fuer Besucher.
    pub fn feed(&self, slug: &str) -> Option<Bytes> {
        lock(&self.feeds).files.get(slug).cloned()
    }

    pub fn listed_feeds(&self) -> Vec<Listed> {
        lock(&self.feeds).listed.clone()
    }

    pub async fn feeds(&self) -> Result<Vec<Feed>> {
        self.change(all).await
    }

    /// Die neuesten Beitraege eines Feeds, den die Statusseite nennt.
    pub async fn read_feed(&self, feed: String) -> Result<(String, Vec<Post>)> {
        self.change(move |tx| {
            let query = "SELECT title FROM feeds WHERE id = ?1 AND shown = 1";
            let title = tx.query_row(query, [&feed], |r| r.get(0)).optional()?;
            let title = title.ok_or(Error::Missing)?;
            let mut all = posts(tx, &feed)?;
            all.truncate(10);
            Ok((title, all))
        })
        .await
    }

    /// Legt einen Feed an oder aendert ihn. Liefert seinen Titel.
    pub async fn save_feed(&self, id: Option<String>, new: NewFeed) -> Result<String> {
        let new = new.check()?;
        let title = new.title.clone();
        self.change(move |tx| {
            let own = id.clone().unwrap_or_default();
            let query = "SELECT 1 FROM feeds WHERE slug = ?1 AND id <> ?2";
            if tx.prepare_cached(query)?.exists([&new.slug, &own])? {
                return invalid("Unter dieser Adresse gibt es schon einen Feed.");
            }
            let done = match id {
                Some(id) => tx.execute(
                    "UPDATE feeds SET slug = ?2, title = ?3, about = ?4, link = ?5, shown = ?6,
                     incidents = ?7 WHERE id = ?1",
                    params![
                        id,
                        new.slug,
                        new.title,
                        new.about,
                        new.link,
                        new.shown,
                        new.incidents
                    ],
                )?,
                None => {
                    let query = "SELECT count(*) FROM feeds";
                    if tx.query_row(query, [], |r| r.get::<_, i64>(0))? >= MAX_FEEDS {
                        return invalid(format!("Es sind höchstens {MAX_FEEDS} Feeds möglich."));
                    }
                    tx.execute(
                        "INSERT INTO feeds VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        params![
                            new_id()?,
                            new.slug,
                            new.title,
                            new.about,
                            new.link,
                            new.shown,
                            new.incidents,
                            now() as i64
                        ],
                    )?
                }
            };
            match done {
                0 => Err(Error::Missing),
                _ => Ok(()),
            }
        })
        .await?;
        self.refresh(now()).await;
        Ok(title)
    }

    pub async fn remove_feed(&self, id: String) -> Result<String> {
        let title = self.change(move |tx| {
            tx.execute("DELETE FROM posts WHERE feed = ?1", [&id])?;
            let query = "DELETE FROM feeds WHERE id = ?1 RETURNING title";
            let title = tx.query_row(query, [&id], |r| r.get(0)).optional()?;
            title.ok_or(Error::Missing)
        });
        let title = title.await?;
        self.refresh(now()).await;
        Ok(title)
    }

    /// Schreibt einen Beitrag oder aendert ihn. Die Zeit bleibt beim Aendern gleich.
    pub async fn save_post(&self, feed: String, id: Option<String>, new: NewPost) -> Result<()> {
        let new = new.check()?;
        self.change(move |tx| {
            let done = match id {
                Some(id) => tx.execute(
                    "UPDATE posts SET title = ?3, text = ?4, link = ?5
                     WHERE feed = ?1 AND id = ?2",
                    params![feed, id, new.title, new.text, new.link],
                )?,
                None => {
                    let known = "SELECT 1 FROM feeds WHERE id = ?1";
                    if !tx.prepare_cached(known)?.exists([&feed])? {
                        return Err(Error::Missing);
                    }
                    tx.execute(
                        "INSERT INTO posts VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![new_id()?, feed, new.title, new.text, new.link, now() as i64],
                    )?;
                    // Aeltere stehen ohnehin nicht mehr im Feed.
                    tx.execute(
                        "DELETE FROM posts WHERE feed = ?1 AND id NOT IN
                         (SELECT id FROM posts WHERE feed = ?1 ORDER BY at DESC LIMIT ?2)",
                        params![feed, MAX_POSTS],
                    )?;
                    1
                }
            };
            match done {
                0 => Err(Error::Missing),
                _ => Ok(()),
            }
        })
        .await?;
        self.refresh(now()).await;
        Ok(())
    }

    pub async fn remove_post(&self, feed: String, id: String) -> Result<()> {
        self.change(move |tx| {
            let query = "DELETE FROM posts WHERE feed = ?1 AND id = ?2";
            match tx.execute(query, [feed, id])? {
                0 => Err(Error::Missing),
                _ => Ok(()),
            }
        })
        .await?;
        self.refresh(now()).await;
        Ok(())
    }
}

fn new_id() -> Result<String> {
    let id = auth::random().map_err(|_| Error::Failed)?;
    Ok(id[..16].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_follow_the_standard() {
        assert_eq!(moment(0), "Thu, 01 Jan 1970 00:00:00 GMT");
        assert_eq!(moment(1_798_502_399), "Mon, 28 Dec 2026 23:59:59 GMT");
    }

    #[test]
    fn a_feed_stays_valid_whatever_someone_writes() {
        let new = NewFeed {
            slug: " Neues ".into(),
            title: "A & <B>\u{1}\u{ffff}".into(),
            about: String::new(),
            link: "https://example.org/?a=1&b=\"2\"".into(),
            shown: true,
            incidents: false,
        };
        let new = new.check().ok().unwrap();
        assert_eq!(
            (new.slug.as_str(), new.title.as_str()),
            ("neues", "A & <B>")
        );
        let feed = Feed {
            id: "1".into(),
            slug: new.slug,
            title: new.title,
            about: new.about,
            link: new.link,
            shown: true,
            incidents: false,
            posts: vec![],
        };
        let post = Post {
            id: "p".into(),
            title: "]]> </title>".into(),
            text: "<script>alert(1)</script>\nZeile".into(),
            link: String::new(),
            at: 0,
        };
        let text = write(&feed, &[post], "https://status.example.org");
        assert!(!text.contains("<script") && !text.contains("&lt;script"));
        assert!(text.contains("&amp;lt;script&amp;gt;"));
        assert!(text.contains("&lt;br&gt;Zeile"));
        assert!(text.contains("href=\"https://status.example.org/feed/neues.xml\""));
        // Ein strenger Leser kommt bis zum Ende durch.
        let mut reader = quick_xml::Reader::from_str(&text);
        let mut items = 0;
        loop {
            match reader.read_event().unwrap() {
                quick_xml::events::Event::Eof => break,
                quick_xml::events::Event::Start(e) if e.name().as_ref() == b"item" => items += 1,
                _ => {}
            }
        }
        assert_eq!(items, 1);
    }

    #[test]
    fn bad_addresses_are_refused() {
        for slug in ["", "a", "ä-feed", "a/b", "../x", "-ab", "ab-", "a b"] {
            let new = NewFeed {
                slug: slug.into(),
                title: "x".into(),
                about: String::new(),
                link: String::new(),
                shown: true,
                incidents: false,
            };
            assert!(new.check().is_err(), "{slug}");
        }
        for link in ["javascript:x", "https://", "https://a:b@c.de", "x"] {
            assert!(web(link).is_err(), "{link}");
        }
        assert_eq!(web("  "), Ok(String::new()));
    }
}
