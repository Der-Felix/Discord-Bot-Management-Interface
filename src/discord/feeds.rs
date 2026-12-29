//! Meldet neue Videos, Livestreams, Reddit-Beiträge und Feed-Einträge.

use crate::discord::{speak, tr};
use std::time::Duration;

use quick_xml::{events::Event, Reader};
use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, CommandInteraction, Context, CreateAllowedMentions, CreateCommand, GuildId,
    Permissions, RoleId,
};

use super::{
    describe, finish, int_arg,
    kit::{
        self, allowed, channel, channel_arg, choices, embed, now, number, plain, role, role_arg,
        text, Guilds,
    },
    music::{self, cookies::Owner},
    net, reply,
    settings::Places,
    shorten, slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

const MAX_FEEDS: usize = 30;
const EVERY: u64 = 5 * 60;
/// So viele Kennungen merkt sich ein Feed, mehr liefert kaum einer auf einmal.
const REMEMBER: usize = 200;
/// Mehr Meldungen auf einmal wären Spam.
const BURST: usize = 3;
const KINDS: [(&str, &str); 4] = [
    ("YouTube-Kanal", "youtube"),
    ("Twitch-Kanal", "twitch"),
    ("Reddit", "reddit"),
    ("RSS oder Atom", "rss"),
];

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Feed {
    id: u32,
    kind: String,
    source: String,
    name: String,
    channel: ChannelId,
    role: Option<RoleId>,
    seen: Vec<String>,
    next: u64,
    failures: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    all: Vec<Feed>,
    next: u32,
}

pub type Data = Guilds<Feeds>;

#[derive(Clone, Debug, Default, PartialEq)]
struct Entry {
    id: String,
    title: String,
    link: String,
    picture: Option<String>,
}

/// Ein Abo in der Weboberfläche.
#[derive(Serialize)]
pub struct Item {
    id: u32,
    kind: String,
    name: String,
    channel: ChannelId,
    role: Option<RoleId>,
    failing: bool,
}

pub fn list(store: &Store, guild: GuildId) -> Vec<Item> {
    let all = store.feeds.get(guild).all.into_iter();
    all.map(|f| Item {
        failing: f.failures >= 5,
        id: f.id,
        kind: f.kind,
        name: f.name,
        channel: f.channel,
        role: f.role,
    })
    .collect()
}

#[derive(Deserialize)]
pub struct Form {
    kind: String,
    source: String,
    channel: ChannelId,
    role: Option<RoleId>,
}

impl Form {
    pub fn check(&self) -> Result<(), String> {
        if !KINDS.iter().any(|(_, k)| *k == self.kind) {
            return Err(tr("Diese Art von Quelle gibt es nicht.").into());
        }
        if self.source.trim().is_empty() || self.source.chars().count() > 300 {
            return Err(tr("Gib einen Link oder Namen mit höchstens 300 Zeichen an.").into());
        }
        Ok(())
    }
}

pub async fn add(
    bot: &str,
    store: &Store,
    guild: GuildId,
    form: Form,
    places: &Places,
) -> Result<(), String> {
    form.check()?;
    places.channel(Some(form.channel))?;
    places.role(form.role)?;
    subscribe(store, Owner::new(bot, guild), guild, form)
        .await
        .map(drop)
}

pub fn remove(store: &Store, guild: GuildId, id: u32) -> bool {
    store.feeds.with(guild, |f| {
        let before = f.all.len();
        f.all.retain(|x| x.id != id);
        f.all.len() < before
    })
}

/// Prüft die Quelle und legt das Abo an. Liefert Nummer und Name.
async fn subscribe(
    store: &Store,
    owner: Owner,
    guild: GuildId,
    form: Form,
) -> Result<(u32, String), String> {
    let full = || {
        say!(
            "Höchstens {MAX_FEEDS} Abos je Server."
                | "At most {MAX_FEEDS} subscriptions per server."
        )
    };
    if store.feeds.get(guild).all.len() >= MAX_FEEDS {
        return Err(full());
    }
    let found = prepare(owner, &form.kind, form.source.trim()).await?;
    let name = found.name.clone();
    store.feeds.with(guild, |f| {
        // Während der Prüfung können andere dazugekommen sein.
        if f.all.len() >= MAX_FEEDS {
            return Err(full());
        }
        f.next += 1;
        f.all.push(Feed {
            id: f.next,
            kind: form.kind,
            channel: form.channel,
            role: form.role,
            next: now() + EVERY,
            ..found
        });
        Ok((f.next, name))
    })
}

pub fn definition() -> CreateCommand {
    slash("feed", "Meldet Neues von Twitch, YouTube, Reddit und RSS")
        .default_member_permissions(Permissions::MANAGE_GUILD)
        .add_option(
            subcommand("add", "Abonniert eine Quelle")
                .add_sub_option(choices(text("art", "Woher", 20), &KINDS))
                .add_sub_option(text(
                    "quelle",
                    "Link oder Name, bei Reddit der Name des Subreddits",
                    300,
                ))
                .add_sub_option(channel("Hier erscheinen die Meldungen"))
                .add_sub_option(role("Wird bei jeder Meldung erwähnt").required(false)),
        )
        .add_option(subcommand("list", "Zeigt alle Abos"))
        .add_option(
            subcommand("remove", "Beendet ein Abo").add_sub_option(number(
                "nummer",
                "Nummer aus der Liste",
                1,
                1_000_000,
            )),
        )
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
    }
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    match sub {
        "list" => {
            let all = store.feeds.get(guild).all;
            let lines = all.iter().map(|f| {
                let state = if f.failures >= 5 {
                    tr(" ⚠️ nicht erreichbar")
                } else {
                    ""
                };
                format!(
                    "{}. {} · {} → <#{}>{state}",
                    f.id,
                    f.kind,
                    plain(&f.name, 80),
                    f.channel
                )
            });
            let body = match lines.collect::<Vec<_>>().join("\n") {
                t if t.is_empty() => tr("Noch keine Abos.").into(),
                t => t,
            };
            kit::show(ctx, cmd, embed(tr("📰 Abos"), body), true).await
        }
        "remove" => {
            let id = int_arg(&options, "nummer").unwrap_or(0) as u32;
            let text = if remove(&store, guild, id) {
                tr("Beendet.")
            } else {
                tr("Diese Nummer gibt es nicht.")
            };
            reply(ctx, cmd, text, true).await
        }
        _ => {
            cmd.defer_ephemeral(ctx).await?;
            let Some(channel) = channel_arg(&options, "kanal").map(|c| c.id) else {
                return finish(ctx, cmd, tr("Der Kanal ist ungültig.")).await;
            };
            let form = Form {
                kind: str_arg(&options, "art").to_owned(),
                source: str_arg(&options, "quelle").to_owned(),
                channel,
                role: role_arg(&options, "rolle").map(|r| r.id),
            };
            let owner = Owner::new(&bot.id, guild);
            let (id, name) = match subscribe(&store, owner, guild, form).await {
                Ok(done) => done,
                Err(e) => return finish(ctx, cmd, e).await,
            };
            let text = say!("✅ Abo {id}: `{}`. Neues erscheint in <#{channel}>, geprüft wird alle fünf Minuten." | "✅ Subscription {id}: `{}`. News appears in <#{channel}>, checked every five minutes.", plain(&name, 80));
            finish(ctx, cmd, text).await
        }
    }
}

/// Name aus einem Link oder direkt getippt, etwa `r/rust` oder `@kanal`.
fn handle(raw: &str, host: &str) -> Option<String> {
    let rest = match raw.split_once(host) {
        Some((_, rest)) => rest,
        None if raw.contains("://") => return None,
        None => raw,
    };
    let rest = rest.trim_start_matches('/');
    let rest = rest
        .strip_prefix("r/")
        .unwrap_or(rest)
        .trim_start_matches('@');
    let name = rest.split(['/', '?', '#']).next()?;
    let ok = (2..=60).contains(&name.len())
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    ok.then(|| name.to_owned())
}

fn channel_id(text: &str, before: &str) -> Option<String> {
    let rest = text.split_once(before)?.1;
    let id: String = rest.chars().take(24).collect();
    let ok = id.len() == 24
        && id.starts_with("UC")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    ok.then_some(id)
}

/// Prüft die Quelle und merkt sich, was es dort schon gibt.
async fn prepare(owner: Owner, kind: &str, raw: &str) -> Result<Feed, String> {
    let (source, mut name) = match kind {
        "youtube" => {
            let id = match channel_id(raw, "/channel/") {
                Some(id) => id,
                None => {
                    let name = handle(raw, "youtube.com")
                        .ok_or(tr("Gib den Kanal als `@name` oder Link an."))?;
                    let page = net::fetch(&format!("https://www.youtube.com/@{name}")).await;
                    let page = page.map_err(|_| tr("Diesen YouTube-Kanal finde ich nicht."))?;
                    let page = String::from_utf8_lossy(&page);
                    channel_id(&page, "\"externalId\":\"")
                        .ok_or(tr("Diesen YouTube-Kanal finde ich nicht."))?
                }
            };
            let link = format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}");
            (link, String::new())
        }
        "twitch" => {
            let name = handle(raw, "twitch.tv").ok_or(tr("Gib den Twitch-Namen oder Link an."))?;
            (format!("https://www.twitch.tv/{name}"), name)
        }
        "reddit" => {
            let name = handle(raw, "reddit.com").ok_or(tr("Gib den Namen des Subreddits an."))?;
            (name.clone(), format!("r/{name}"))
        }
        _ => (raw.to_owned(), String::new()),
    };
    let (title, entries) = check(owner, kind, &source).await?;
    if name.is_empty() {
        name = if title.is_empty() {
            source.clone()
        } else {
            title
        };
    }
    Ok(Feed {
        source,
        name: shorten(&name, 100),
        seen: entries.into_iter().map(|e| e.id).collect(),
        ..Feed::default()
    })
}

/// Aktuelle Einträge, die neuesten zuerst.
async fn check(owner: Owner, kind: &str, source: &str) -> Result<(String, Vec<Entry>), String> {
    match kind {
        "twitch" => {
            let title = music::live_title(owner, source).await?;
            let live = title.map(|title| Entry {
                id: "live".into(),
                title,
                link: source.to_owned(),
                picture: None,
            });
            Ok((String::new(), live.into_iter().collect()))
        }
        "reddit" => {
            let feed = net::fetch(&format!("https://www.reddit.com/r/{source}/new/.rss")).await;
            if let Some(found) = feed.ok().and_then(|f| parse(&f)) {
                return Ok(found);
            }
            // Reddit lässt Feeds ohne Konto oft nicht zu, Bildbeiträge gibt es trotzdem.
            let found = net::json(&format!("https://meme-api.com/gimme/{source}/20")).await;
            let found = found.map_err(|_| tr("Dieses Subreddit ist gerade nicht erreichbar."))?;
            let all = found["memes"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let text =
                |v: &serde_json::Value, key: &str| v[key].as_str().unwrap_or_default().to_owned();
            let all = all
                .iter()
                .filter(|m| m["nsfw"] == false && m["spoiler"] == false);
            let all = all.map(|m| Entry {
                id: text(m, "postLink"),
                title: text(m, "title"),
                link: text(m, "postLink"),
                picture: Some(text(m, "url")),
            });
            Ok((String::new(), all.collect()))
        }
        _ => {
            let body = net::fetch(source).await?;
            parse(&body)
                .ok_or_else(|| tr("Unter dieser Adresse liegt kein RSS- oder Atom-Feed.").into())
        }
    }
}

/// Titel des Feeds und Einträge aus RSS oder Atom.
fn parse(xml: &[u8]) -> Option<(String, Vec<Entry>)> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().check_end_names = false;
    let (mut title, mut all) = (String::new(), vec![]);
    let mut path: Vec<Vec<u8>> = vec![];
    let mut entry: Option<Entry> = None;
    let mut known = false;
    let mut buffer = vec![];
    loop {
        let event = reader.read_event_into(&mut buffer).ok()?;
        let (tag, empty) = match &event {
            Event::Start(t) => (Some(t), false),
            Event::Empty(t) => (Some(t), true),
            _ => (None, false),
        };
        if let Some(tag) = tag {
            let name = tag.name().as_ref().to_vec();
            known |= matches!(name.as_slice(), b"rss" | b"feed" | b"rdf:RDF");
            let attribute = |key: &[u8]| {
                let mut all = tag.attributes().flatten();
                let found = all.find(|a| a.key.as_ref() == key)?;
                let value = String::from_utf8_lossy(&found.value).into_owned();
                Some(value.replace("&amp;", "&"))
            };
            if matches!(name.as_slice(), b"item" | b"entry") {
                entry = Some(Entry::default());
            } else if let Some(e) = &mut entry {
                match name.as_slice() {
                    // Atom nennt die Adresse als Attribut, manchmal mehrere.
                    b"link" if attribute(b"rel").is_none_or(|r| r == "alternate") => {
                        if let Some(href) = attribute(b"href") {
                            e.link = href;
                        }
                    }
                    b"media:thumbnail" => e.picture = attribute(b"url"),
                    _ => {}
                }
            }
            if !empty {
                path.push(name);
            }
        }
        let text = match event {
            Event::Text(t) => Some(t.decode().ok()?.into_owned()),
            Event::CData(t) => Some(String::from_utf8_lossy(&t).into_owned()),
            Event::GeneralRef(r) => Some(reference(&r)),
            Event::End(t) => {
                path.pop();
                if matches!(t.name().as_ref(), b"item" | b"entry") {
                    all.extend(entry.take().map(finished));
                }
                None
            }
            Event::Eof => break,
            _ => None,
        };
        if let (Some(text), Some(tag)) = (text, path.last()) {
            match (tag.as_slice(), &mut entry) {
                (b"title", Some(e)) => e.title.push_str(&text),
                (b"title", None) if path.len() <= 3 => title.push_str(&text),
                (b"link", Some(e)) => e.link.push_str(text.trim()),
                (b"id" | b"guid", Some(e)) => e.id.push_str(text.trim()),
                _ => {}
            }
        }
        buffer.clear();
    }
    known.then(|| (title.trim().to_owned(), all))
}

/// Zeichen hinter `&amp;`, `&#39;` und ähnlichem.
fn reference(raw: &[u8]) -> String {
    let name = String::from_utf8_lossy(raw);
    let code = match name.strip_prefix('#') {
        Some(n) => match n.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => n.parse().ok(),
        },
        None => None,
    };
    match (code.and_then(char::from_u32), name.as_ref()) {
        (Some(c), _) => c.into(),
        (_, "amp") => "&".into(),
        (_, "lt") => "<".into(),
        (_, "gt") => ">".into(),
        (_, "quot") => "\"".into(),
        (_, "apos") => "'".into(),
        _ => " ".into(),
    }
}

fn finished(mut e: Entry) -> Entry {
    e.title = e.title.split_whitespace().collect::<Vec<_>>().join(" ");
    if e.id.is_empty() {
        e.id = if e.link.is_empty() {
            e.title.clone()
        } else {
            e.link.clone()
        };
    }
    e
}

impl Feed {
    /// Neue Einträge in der Reihenfolge ihres Erscheinens.
    fn update(&mut self, entries: Vec<Entry>) -> Vec<Entry> {
        self.failures = 0;
        let ids: Vec<_> = entries.iter().map(|e| e.id.clone()).collect();
        let mut new = entries;
        new.retain(|e| !self.seen.contains(&e.id));
        if self.kind == "twitch" {
            // Nach dem Ende zählt der nächste Stream wieder als neu.
            self.seen = ids;
        } else {
            self.seen.extend(new.iter().map(|e| e.id.clone()));
            let extra = self.seen.len().saturating_sub(REMEMBER);
            self.seen.drain(..extra);
        }
        new.truncate(BURST);
        new.reverse();
        new
    }
}

/// Fragt alle Quellen reihum ab, solange der Bot verbunden ist.
pub async fn run(ctx: Context, bot: std::sync::Arc<Bot>) {
    loop {
        tokio::time::sleep(Duration::from_secs(20)).await;
        let store = bot.store();
        for guild in store.feeds.ids() {
            let due = store.feeds.get(guild).all;
            let owner = Owner::new(&bot.id, guild);
            for feed in due.into_iter().filter(|f| f.next <= now()) {
                let found = check(owner, &feed.kind, &feed.source).await;
                let new = store.feeds.with(guild, |f| {
                    let Some(f) = f.all.iter_mut().find(|f| f.id == feed.id) else {
                        return vec![];
                    };
                    match found {
                        Ok((_, entries)) => {
                            f.next = now() + EVERY;
                            f.update(entries)
                        }
                        Err(_) => {
                            // Immer seltener versuchen, höchstens alle paar Stunden.
                            f.failures += 1;
                            f.next = now() + EVERY * u64::from(f.failures.min(48));
                            vec![]
                        }
                    }
                });
                for entry in new {
                    speak(&store, Some(guild), post(&ctx, &bot, &feed, entry)).await;
                }
            }
        }
    }
}

async fn post(ctx: &Context, bot: &Bot, feed: &Feed, e: Entry) {
    let head = match feed.kind.as_str() {
        "youtube" => say!(
            "▶️ Neues Video von **{}**" | "▶️ New video from **{}**",
            plain(&feed.name, 100)
        ),
        "twitch" => say!(
            "🔴 **{}** ist jetzt live!" | "🔴 **{}** is live now!",
            plain(&feed.name, 100)
        ),
        _ => say!(
            "📰 Neues von **{}**" | "📰 News from **{}**",
            plain(&feed.name, 100)
        ),
    };
    let mention = feed.role.map_or(String::new(), |r| format!("<@&{r}> "));
    let web = |l: &str| music::parse_url(l).is_some();
    let mut card = embed(
        if e.title.is_empty() {
            tr("Neuer Eintrag")
        } else {
            &e.title
        },
        "",
    );
    if web(&e.link) {
        card = card.url(&e.link);
    }
    if let Some(picture) = e.picture.filter(|p| web(p)) {
        card = card.image(picture);
    }
    let message = kit::message(format!("{mention}{head}"))
        .embed(card)
        .allowed_mentions(CreateAllowedMentions::new().roles(feed.role));
    if let Err(e) = feed.channel.send_message(ctx, message).await {
        tracing::warn!(bot = %bot.id, "Meldung: {}", describe(&e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rss_and_atom_are_understood() {
        let rss = br#"<?xml version="1.0"?><rss><channel><title>A &amp; B</title><link>https://a.example</link>
            <item><title><![CDATA[Eins <b>]]></title><link>https://a.example/1</link><guid>g1</guid></item>
            <item><title>Zwei &#8211; &quot;x&quot;</title><link>https://a.example/2</link></item></channel></rss>"#;
        let (title, all) = parse(rss).unwrap();
        assert_eq!(title, "A & B");
        assert_eq!(
            (all[0].id.as_str(), all[0].title.as_str()),
            ("g1", "Eins <b>")
        );
        assert_eq!(
            (all[1].id.as_str(), all[1].title.as_str()),
            ("https://a.example/2", "Zwei – \"x\"")
        );

        let atom = br#"<feed xmlns:media="m"><title>Kanal</title><entry><id>v1</id><title>Film</title>
            <link rel="self" href="https://a.example/self"/><link rel="alternate" href="https://a.example/v?a=1&amp;b=2"/>
            <author><name>X</name></author><media:group><media:title>Film</media:title>
            <media:thumbnail url="https://a.example/p.jpg"/></media:group></entry></feed>"#;
        let (title, all) = parse(atom).unwrap();
        assert_eq!(title, "Kanal");
        let expected = Entry {
            id: "v1".into(),
            title: "Film".into(),
            link: "https://a.example/v?a=1&b=2".into(),
            picture: Some("https://a.example/p.jpg".into()),
        };
        assert_eq!(all, [expected]);
        assert_eq!(parse(b"<html><title>x</title></html>"), None);
        assert_eq!(parse(b"kein XML"), None);
    }

    #[test]
    fn only_new_entries_are_reported() {
        let entry = |id: &str| Entry {
            id: id.into(),
            ..Entry::default()
        };
        let mut f = Feed {
            seen: vec!["a".into()],
            ..Feed::default()
        };
        let ids = |all: Vec<Entry>| all.into_iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(
            ids(f.update(vec![entry("c"), entry("b"), entry("a")])),
            ["b", "c"]
        );
        assert!(f.update(vec![entry("b")]).is_empty());
        // Ein leerer Abruf löst danach keine alten Meldungen aus.
        assert!(f.update(vec![]).is_empty() && f.update(vec![entry("c")]).is_empty());
        let many = (0..500).map(|i| entry(&i.to_string())).collect();
        assert_eq!(f.update(many).len(), BURST);

        let mut t = Feed {
            kind: "twitch".into(),
            ..Feed::default()
        };
        assert_eq!(t.update(vec![entry("live")]).len(), 1);
        assert_eq!(t.update(vec![entry("live")]).len(), 0);
        t.update(vec![]);
        assert_eq!(t.update(vec![entry("live")]).len(), 1);
    }

    #[test]
    fn names_come_from_links_or_typing() {
        assert_eq!(
            handle("https://www.twitch.tv/abc_1?x", "twitch.tv").unwrap(),
            "abc_1"
        );
        assert_eq!(handle("r/rust", "reddit.com").unwrap(), "rust");
        assert_eq!(
            handle("https://www.reddit.com/r/rust/new", "reddit.com").unwrap(),
            "rust"
        );
        assert_eq!(handle("@name", "youtube.com").unwrap(), "name");
        for bad in ["https://evil.example/abc", "a b", "", "../../x"] {
            assert_eq!(handle(bad, "twitch.tv"), None, "{bad}");
        }
        let id = "UCSMOQeBJ2RAnuFungnQOxLg";
        assert_eq!(
            channel_id(
                &format!("https://youtube.com/channel/{id}/videos"),
                "/channel/"
            )
            .unwrap(),
            id
        );
        assert_eq!(channel_id("/channel/kurz", "/channel/"), None);
    }

    #[tokio::test]
    #[ignore = "braucht Internet und yt-dlp"]
    async fn real_sources_answer() {
        let youtube = prepare(Owner::default(), "youtube", "@BlenderOfficial")
            .await
            .unwrap();
        assert_eq!(youtube.name, "Blender");
        assert!(!youtube.seen.is_empty());
        let rss = prepare(
            Owner::default(),
            "rss",
            "https://blog.rust-lang.org/feed.xml",
        )
        .await
        .unwrap();
        assert!(!rss.seen.is_empty(), "{}", rss.name);
        prepare(Owner::default(), "twitch", "twitch.tv/monstercat")
            .await
            .unwrap();
        let reddit = prepare(Owner::default(), "reddit", "r/aww").await.unwrap();
        assert!(!reddit.seen.is_empty());
        assert!(prepare(Owner::default(), "rss", "http://127.0.0.1:9090/")
            .await
            .is_err());
    }
}
