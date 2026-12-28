//! Kanal-Automatik: feste Regeln je Kanal, die der Bot bei jeder neuen Nachricht anwendet.
//!
//! Wen die Regeln treffen:
//! - Eigene Nachrichten des Bots löscht er nie, veröffentlicht sie aber wie alle anderen.
//! - Threads, Reaktionen und „nur Bilder“ gelten für Mitglieder, nicht für Bots und Webhooks.
//! - Wer „Nachrichten verwalten“ darf, schreibt auch in einen Bilderkanal Text.
//! - Das Löschen nach einer Weile trifft alle, auch das Team. Angepinntes bleibt.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Mutex,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serenity::all::{
    AutoArchiveDuration, ChannelId, ChannelType, CommandInteraction, CommandOptionType, Context,
    CreateCommand, CreateThread, GetMessages, GuildId, Message, MessageId, MessageType,
    Permissions,
};

use super::{
    custom::message::emojis,
    describe, int_arg,
    kit::{self, allowed, bool_arg, channel, channel_arg, embed, now, number, plain, text, Guilds},
    option, reply,
    settings::Places,
    setup::lacking,
    shorten, slash, str_arg, sub_args, subcommand, tr, Store,
};
use crate::{
    journal,
    manager::{lock, Bot},
};

const MAX_RULES: usize = 25;
const MAX_EMOJIS: usize = 5;
/// Eine Woche. Älteres als 14 Tage löscht Discord nicht mehr in einem Schritt.
const MAX_MINUTES: u32 = 10_080;
/// Jünger müssen Nachrichten für die Sammellöschung sein.
const MAX_AGE: u64 = 14 * 86_400 - 300;
/// Pause zwischen zwei Hinweisen in einem Bilderkanal.
const HINT_PAUSE: u64 = 15;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    thread: bool,
    emojis: String,
    media: bool,
    publish: bool,
    /// Löschen nach so vielen Minuten, 0 = nie.
    minutes: u32,
    /// Ältere Nachrichten bleiben stehen: Seit dann gilt das Löschen.
    since: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Channels {
    rules: BTreeMap<ChannelId, Rule>,
}

pub type Data = Guilds<Channels>;

#[derive(Serialize, Deserialize)]
struct Line {
    channel: Option<ChannelId>,
    thread: bool,
    #[serde(default)]
    emojis: String,
    media: bool,
    publish: bool,
    minutes: u32,
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    rules: Vec<Line>,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let line = |(channel, r): (&ChannelId, &Rule)| Line {
        channel: Some(*channel),
        thread: r.thread,
        emojis: r.emojis.clone(),
        media: r.media,
        publish: r.publish,
        minutes: r.minutes,
    };
    Form {
        rules: store
            .channels
            .read(guild, |c| c.rules.iter().map(line).collect()),
    }
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    let mut rules = BTreeMap::new();
    for line in form.rules {
        let channel = line.channel.ok_or(tr("Wähle einen Kanal."))?;
        places.channel(Some(channel))?;
        let rule = Rule {
            thread: line.thread,
            emojis: line.emojis,
            media: line.media,
            publish: line.publish,
            minutes: line.minutes,
            since: 0,
        };
        if rules.insert(channel, rule.checked()?).is_some() {
            return Err(tr("Ein Kanal steht zweimal in der Liste.").into());
        }
    }
    if rules.len() > MAX_RULES {
        return Err(too_many());
    }
    let old = store.channels.get(guild).rules;
    let is_new = |(channel, rule): &(&ChannelId, &Rule)| {
        let old = old.get(channel).cloned();
        old.is_none_or(|old| Rule { since: 0, ..old } != **rule)
    };
    if old.len() != rules.len() || rules.iter().any(|r| is_new(&r)) {
        places.may(Permissions::MANAGE_CHANNELS)?;
    }
    if rules.iter().any(|r| r.1.removes() && is_new(&r)) {
        places.may(Permissions::MANAGE_MESSAGES)?;
    }
    store.channels.with(guild, |c| {
        for (channel, rule) in &mut rules {
            rule.take_over(c.rules.get(channel));
        }
        c.rules = rules;
    });
    Ok(())
}

fn too_many() -> String {
    say!("Höchstens {MAX_RULES} Kanäle je Server." | "At most {MAX_RULES} channels per server.")
}

impl Rule {
    fn checked(mut self) -> Result<Self, String> {
        self.emojis = self.emojis.trim().to_owned();
        if self.emojis.len() > 300 {
            return Err(tr("Die Emojis sind ungültig.").into());
        }
        emojis(&self.emojis, MAX_EMOJIS)?;
        if self.minutes > MAX_MINUTES {
            return Err(say!(
                "Nachrichten bleiben höchstens {MAX_MINUTES} Minuten, also eine Woche."
                    | "Messages can stay for at most {MAX_MINUTES} minutes, which is a week."
            ));
        }
        let acts = self.thread
            || self.media
            || self.publish
            || self.minutes > 0
            || !self.emojis.is_empty();
        match acts {
            true => Ok(self),
            false => Err(tr("Wähle für jeden Kanal mindestens eine Regel.").into()),
        }
    }

    /// Wer das Löschen erst jetzt einschaltet, verliert keine älteren Nachrichten.
    /// Ob danach Nachrichten anderer verschwinden.
    fn removes(&self) -> bool {
        self.media || self.minutes > 0
    }

    fn take_over(&mut self, old: Option<&Rule>) {
        self.since = match old {
            Some(old) if old.minutes > 0 => old.since,
            _ => now(),
        };
    }

    fn describe(&self) -> String {
        let mut all = vec![];
        if self.thread {
            all.push(tr("Thread unter jeder Nachricht").to_owned());
        }
        if !self.emojis.is_empty() {
            all.push(say!("Reaktionen {}" | "reactions {}", self.emojis));
        }
        if self.media {
            all.push(tr("nur Bilder und Dateien").into());
        }
        if self.publish {
            all.push(tr("Ankündigungen veröffentlichen").into());
        }
        if self.minutes > 0 {
            all.push(say!(
                "löschen nach {} Minuten" | "delete after {} minutes",
                self.minutes
            ));
        }
        all.join(", ")
    }
}

/// Flüchtiges: bis wann in einem Kanal noch etwas zu löschen sein könnte, und die Hinweise.
#[derive(Default)]
pub struct Sweeps {
    until: Mutex<HashMap<ChannelId, u64>>,
    told: Mutex<HashMap<ChannelId, u64>>,
}

impl Sweeps {
    fn seen(&self, channel: ChannelId, minutes: u32, now: u64) {
        lock(&self.until).insert(channel, now + u64::from(minutes) * 60 + 180);
    }

    /// Unbekannte Kanäle zählen einmal mit: Vor dem Start kann etwas liegen geblieben sein.
    fn is_due(&self, channel: ChannelId, minutes: u32, now: u64) -> bool {
        let mut all = lock(&self.until);
        let until = all
            .entry(channel)
            .or_insert(now + u64::from(minutes) * 60 + 180);
        *until >= now
    }

    fn may_tell(&self, channel: ChannelId, now: u64) -> bool {
        let mut all = lock(&self.told);
        all.retain(|_, at| *at + HINT_PAUSE > now);
        all.insert(channel, now).is_none()
    }
}

pub fn definition() -> CreateCommand {
    let flag = |name, text| option(CommandOptionType::Boolean, name, text).required(false);
    slash("autochannel", "Feste Regeln für einen Kanal")
        .default_member_permissions(Permissions::MANAGE_CHANNELS)
        .add_option(
            subcommand("set", "Legt die Regeln für einen Kanal fest")
                .add_sub_option(channel("Welcher Kanal"))
                .add_sub_option(flag("thread", "Öffnet unter jeder Nachricht einen Thread"))
                .add_sub_option(
                    text(
                        "emojis",
                        "Reaktionen für jede Nachricht, höchstens fünf",
                        200,
                    )
                    .required(false),
                )
                .add_sub_option(flag("bilder", "Nur Bilder und Dateien, Text wird gelöscht"))
                .add_sub_option(flag("ankuendigen", "Veröffentlicht in Ankündigungskanälen"))
                .add_sub_option(
                    number(
                        "minuten",
                        "Löscht neue Nachrichten nach dieser Zeit",
                        1,
                        MAX_MINUTES.into(),
                    )
                    .required(false),
                ),
        )
        .add_option(
            subcommand("off", "Entfernt die Regeln eines Kanals")
                .add_sub_option(channel("Welcher Kanal")),
        )
        .add_option(subcommand("list", "Zeigt alle Regeln"))
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MANAGE_CHANNELS) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Kanäle verwalten“."), true).await;
    }
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    let target = channel_arg(&options, "kanal").map(|c| c.id);
    let text = match (sub, target) {
        ("set", Some(channel)) => {
            let flag = |name| bool_arg(&options, name).unwrap_or(false);
            let rule = Rule {
                thread: flag("thread"),
                emojis: str_arg(&options, "emojis").into(),
                media: flag("bilder"),
                publish: flag("ankuendigen"),
                minutes: int_arg(&options, "minuten").unwrap_or(0).max(0) as u32,
                since: 0,
            };
            if rule.removes() && !allowed(cmd, Permissions::MANAGE_MESSAGES) {
                let text = lacking(Permissions::MANAGE_MESSAGES);
                return reply(ctx, cmd, &text, true).await;
            }
            rule.checked()
                .and_then(|mut rule| {
                    store.channels.with(guild, |c| {
                        if !c.rules.contains_key(&channel) && c.rules.len() >= MAX_RULES {
                            return Err(too_many());
                        }
                        rule.take_over(c.rules.get(&channel));
                        let text = format!("✅ <#{channel}>: {}", rule.describe());
                        c.rules.insert(channel, rule);
                        Ok(text)
                    })
                })
                .unwrap_or_else(|text| text)
        }
        ("off", Some(channel)) => {
            let gone = store.channels.with(guild, |c| c.rules.remove(&channel));
            match gone {
                Some(_) => tr("Für diesen Kanal gelten keine Regeln mehr.").into(),
                None => tr("Für diesen Kanal gibt es keine Regeln.").into(),
            }
        }
        _ => {
            let all = store.channels.get(guild).rules;
            let lines = all.iter().map(|(c, r)| format!("<#{c}>: {}", r.describe()));
            let body = match lines.collect::<Vec<_>>().join("\n") {
                t if t.is_empty() => {
                    tr("Noch keine Regeln. Lege sie mit `/autochannel set` an.").into()
                }
                t => t,
            };
            let list = embed(tr("⚙️ Kanal-Automatik"), body);
            return kit::show(ctx, cmd, list, true).await;
        }
    };
    reply(ctx, cmd, shorten(&text, 2000), true).await
}

/// Was mit einer Nachricht geschieht.
#[derive(Debug, Default, PartialEq)]
struct Plan {
    remove: bool,
    thread: bool,
    react: bool,
    publish: bool,
}

/// Wer geschrieben hat, soweit es für die Regeln zählt.
#[derive(Clone, Copy, PartialEq)]
enum Author {
    Myself,
    Machine,
    Team,
    Member,
}

fn plan(rule: &Rule, author: Author, has_text: bool, has_file: bool) -> Plan {
    let person = matches!(author, Author::Team | Author::Member);
    // Ohne „Message Content Intent“ fehlen Text und Dateien. Dann lieber stehen lassen.
    let remove = rule.media && author == Author::Member && has_text && !has_file;
    Plan {
        remove,
        thread: rule.thread && person && !remove,
        react: !rule.emojis.is_empty() && person && !remove,
        publish: rule.publish && !remove,
    }
}

fn thread_name(m: &Message) -> String {
    let line = m.content.lines().map(str::trim).find(|l| !l.is_empty());
    let text = plain(line.unwrap_or_default(), 60);
    match text.trim() {
        "" => say!(
            "Beitrag von {}" | "Post by {}",
            shorten(m.author.display_name(), 50)
        ),
        text => text.to_owned(),
    }
}

/// Kommt vor der Prüfung auf Bots: Auch deren Ankündigungen werden veröffentlicht.
pub async fn on_message(ctx: &Context, bot: &Bot, guild: GuildId, m: &Message) {
    let store = bot.store();
    let found = store
        .channels
        .read(guild, |c| c.rules.get(&m.channel_id).cloned());
    let Some(rule) = found else {
        return;
    };
    if rule.minutes > 0 {
        store.sweeps.seen(m.channel_id, rule.minutes, now());
    }
    if !matches!(m.kind, MessageType::Regular | MessageType::InlineReply) {
        return;
    }
    let (team, news) = {
        let info = ctx.cache.guild(guild);
        let place = info.as_ref().and_then(|g| g.channels.get(&m.channel_id));
        let rights = match (&info, place, &m.member) {
            (Some(g), Some(place), Some(member)) => {
                g.partial_member_permissions_in(place, m.author.id, member)
            }
            _ => Permissions::empty(),
        };
        (
            rights.administrator() || rights.manage_messages(),
            place.is_some_and(|c| c.kind == ChannelType::News),
        )
    };
    let author = match () {
        _ if m.author.id == ctx.cache.current_user().id => Author::Myself,
        _ if m.author.bot || m.webhook_id.is_some() => Author::Machine,
        _ if team => Author::Team,
        _ => Author::Member,
    };
    let has_text = !m.content.trim().is_empty() || !m.sticker_items.is_empty();
    let plan = plan(&rule, author, has_text, !m.attachments.is_empty());
    if plan.remove {
        let done = m.delete(ctx).await;
        if journal::tell("channels", "Text im Bilderkanal löschen", done).is_some() {
            hint(ctx, &store, m).await;
        }
        return;
    }
    if plan.react {
        for emoji in emojis(&rule.emojis, MAX_EMOJIS).unwrap_or_default() {
            let done = m.react(ctx, emoji).await;
            if journal::tell("channels", "Reaktion hinzufügen", done).is_none() {
                break;
            }
        }
    }
    if plan.thread {
        let thread =
            CreateThread::new(thread_name(m)).auto_archive_duration(AutoArchiveDuration::OneDay);
        let done = m.channel_id.create_thread_from_message(ctx, m.id, thread);
        journal::tell("channels", "Thread öffnen", done.await);
    }
    if plan.publish && news {
        // Discord erlaubt zehn je Stunde, danach wartet die Anfrage. Das hält sonst niemanden auf.
        let (http, id, channel) = (ctx.http.clone(), m.id, m.channel_id);
        let task = async move {
            let done = http.crosspost_message(channel, id).await;
            journal::tell("channels", "Ankündigung veröffentlichen", done);
        };
        tokio::spawn(journal::within(journal::here(), task));
    }
}

/// Kurzer Hinweis, der von selbst verschwindet.
async fn hint(ctx: &Context, store: &Store, m: &Message) {
    if !store.sweeps.may_tell(m.channel_id, now()) {
        return;
    }
    let text = say!(
        "<@{}>, hier sind nur Bilder und Dateien erlaubt. Zum Antworten eignet sich ein Thread."
            | "<@{}>, only pictures and files are allowed here. A thread works well for replies.",
        m.author.id
    );
    if let Ok(sent) = m.channel_id.send_message(ctx, kit::message(text)).await {
        let http = ctx.http.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(8)).await;
            let _ = sent.delete(&http).await;
        });
    }
}

/// So oft wird nachgesehen, in Minuten. Bei langen Fristen reicht es seltener.
fn every(minutes: u32) -> u32 {
    (minutes / 30).clamp(1, 30)
}

/// Kleinste Nachrichten-ID zu einer Zeit.
fn id_at(seconds: u64) -> MessageId {
    const DISCORD: u64 = 1_420_070_400;
    MessageId::new(((seconds.saturating_sub(DISCORD) * 1000) << 22).max(1))
}

pub async fn on_minute(ctx: &Context, bot: &Bot, minute: u32) {
    let store = bot.store();
    let now = now();
    for guild in store.channels.ids() {
        let rules = store.channels.read(guild, |c| c.rules.clone());
        for (channel, rule) in rules {
            let due = rule.minutes > 0
                && minute.is_multiple_of(every(rule.minutes))
                && store.sweeps.is_due(channel, rule.minutes, now);
            if due {
                let done = sweep(ctx, channel, &rule, now).await;
                if let Err(e) = done {
                    tracing::warn!(bot = %bot.id, "Nachrichten löschen: {}", describe(&e));
                    // Ohne Rechte hilft auch die nächste Minute nichts.
                    lock(&store.sweeps.until).insert(channel, 0);
                }
            }
        }
    }
}

/// Was von einer Seite der Nachrichten weg kann.
fn removable(
    messages: impl Iterator<Item = (MessageId, bool)>,
    rule: &Rule,
    now: u64,
) -> Vec<MessageId> {
    let oldest = id_at(rule.since.max(now.saturating_sub(MAX_AGE)));
    messages
        .filter(|(id, keep)| !keep && *id >= oldest)
        .map(|(id, _)| id)
        .collect()
}

async fn sweep(ctx: &Context, channel: ChannelId, rule: &Rule, now: u64) -> serenity::Result<()> {
    let me = ctx.cache.current_user().id;
    let mut before = id_at(now - u64::from(rule.minutes) * 60);
    let oldest = id_at(rule.since.max(now.saturating_sub(MAX_AGE)));
    // Angepinntes und Eigenes bleibt liegen, deshalb auch dahinter nachsehen.
    for _ in 0..3 {
        let query = GetMessages::new().before(before).limit(100);
        let page = channel.messages(ctx, query).await?;
        let keep = |m: &Message| {
            let fixed = matches!(
                m.kind,
                MessageType::ThreadStarterMessage | MessageType::GroupNameUpdate
            );
            m.pinned || fixed || m.author.id == me
        };
        let ids = removable(page.iter().map(|m| (m.id, keep(m))), rule, now);
        match ids.as_slice() {
            [] => {}
            [id] => channel.delete_message(ctx, *id).await?,
            ids => channel.delete_messages(ctx, ids).await?,
        }
        match page.last() {
            Some(last) if page.len() == 100 && last.id > oldest => before = last.id,
            _ => break,
        }
    }
    Ok(())
}

pub fn on_channel_delete(bot: &Bot, guild: GuildId, channel: ChannelId) {
    let store = bot.store();
    if store
        .channels
        .read(guild, |c| c.rules.contains_key(&channel))
    {
        store.channels.with(guild, |c| c.rules.remove(&channel));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Rule {
        Rule {
            thread: true,
            emojis: "👍 👎".into(),
            media: true,
            publish: true,
            minutes: 10,
            since: 0,
        }
    }

    #[test]
    fn only_text_of_members_leaves_a_picture_channel() {
        let rule = all();
        let gone = Plan {
            remove: true,
            ..Plan::default()
        };
        assert_eq!(plan(&rule, Author::Member, true, false), gone);
        for (author, text, file) in [
            (Author::Member, true, true),
            // So sieht es ohne „Message Content Intent“ aus.
            (Author::Member, false, false),
            (Author::Team, true, false),
        ] {
            let plan = plan(&rule, author, text, file);
            assert!(!plan.remove && plan.thread && plan.react && plan.publish);
        }
        for author in [Author::Machine, Author::Myself] {
            let plan = plan(&rule, author, true, false);
            assert!(!plan.remove && !plan.thread && !plan.react && plan.publish);
        }
        assert_eq!(
            plan(&Rule::default(), Author::Member, true, false),
            Plan::default()
        );
    }

    #[test]
    fn rules_are_checked() {
        assert!(all().checked().is_ok());
        assert!(Rule::default().checked().is_err());
        let bad = |f: fn(&mut Rule)| {
            let mut rule = all();
            f(&mut rule);
            rule.checked().is_err()
        };
        assert!(bad(|r| r.minutes = MAX_MINUTES + 1));
        assert!(bad(|r| r.emojis = "hallo".into()));
        assert!(bad(|r| r.emojis = "👍 👎 👋 🎉 🎂 🐢".into()));
    }

    #[test]
    fn older_messages_and_pinned_ones_stay() {
        let mut rule = all();
        let now = 1_800_000_000;
        rule.since = now - 3600;
        let id = |ago: u64| id_at(now - ago);
        let page = [(id(700), false), (id(800), true), (id(4000), false)];
        assert_eq!(removable(page.into_iter(), &rule, now), [id(700)]);
        rule.since = 0;
        let old = [(id(20 * 86_400), false)];
        assert!(removable(old.into_iter(), &rule, now).is_empty());
        assert_eq!(id(0).created_at().unix_timestamp(), now as i64);
    }

    #[test]
    fn deleting_starts_when_it_is_switched_on() {
        let mut new = all();
        new.take_over(Some(&Rule::default()));
        assert!(new.since > 0);
        let mut later = all();
        let old = Rule { since: 5, ..all() };
        later.take_over(Some(&old));
        assert_eq!(later.since, 5);
    }

    #[test]
    fn quiet_channels_are_left_alone() {
        let s = Sweeps::default();
        let c = ChannelId::new(1);
        assert!(s.is_due(c, 10, 1000), "nach dem Start einmal");
        assert!(s.is_due(c, 10, 1700));
        assert!(!s.is_due(c, 10, 2000));
        s.seen(c, 10, 2000);
        assert!(s.is_due(c, 10, 2600));
        assert!(s.may_tell(c, 5) && !s.may_tell(c, 6) && s.may_tell(c, 60));
        assert_eq!((every(1), every(90), every(10_080)), (1, 3, 30));
    }
}
