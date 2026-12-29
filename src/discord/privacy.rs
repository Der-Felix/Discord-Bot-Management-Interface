//! Datenschutz: Auskunft, Löschen auf Wunsch, Löschfristen und Zustimmungen.
//!
//! Jedes Modul weiß selbst, was es über Mitglieder speichert (`Personal`). Hier steht, wann
//! es verschwindet: auf Wunsch sofort, sonst eine Weile nachdem jemand den Server verlässt
//! oder der Bot von ihm entfernt wird.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, CommandInteraction, ComponentInteraction, Context, CreateActionRow,
    CreateAttachment, CreateButton, CreateCommand, CreateInteractionResponse, GuildId, Http,
    HttpError, Message, UserId,
};

use super::{
    kit::{self, button, now, response, whisper, Guilds},
    slash, Store,
};
use crate::manager::{lock, Bot};

const DAY: u64 = 86_400;
/// So viele Tage nach dem Austritt, wenn der Server nichts anderes einstellt.
const DAYS: u32 = 30;
const MAX_DAYS: u32 = 365;
/// So lange gilt eine Verwarnung.
const WARNINGS: u32 = 365;
const MAX_WARNINGS: u32 = 1825;
/// Pause zwischen zwei Hinweisen an dasselbe Mitglied, und nach einem „Nein“.
const PAUSE: Duration = Duration::from_secs(3600);
const DECLINED: Duration = Duration::from_secs(30 * DAY);

/// Was ein Modul auf einem Server über einzelne Mitglieder speichert.
pub trait Personal {
    /// Verständliche Zeilen für die Auskunft.
    fn about(&self, user: UserId) -> Vec<String>;
    /// `all`: auch, was der Server trotz Löschwunsch behalten darf, etwa Verwarnungen.
    fn forget(&mut self, user: UserId, all: bool);
    /// Alle, über die etwas gespeichert ist.
    fn people(&self) -> Vec<UserId>;
}

/// Wofür Texte den Server verlassen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    Ai,
    Translate,
}

impl Purpose {
    fn key(self) -> &'static str {
        match self {
            Self::Ai => "ai",
            Self::Translate => "translate",
        }
    }

    fn parse(key: &str) -> Option<Self> {
        [Self::Ai, Self::Translate]
            .into_iter()
            .find(|p| p.key() == key)
    }

    fn name(self) -> String {
        match self {
            Self::Ai => say!("KI-Chat" | "AI chat"),
            Self::Translate => say!("Übersetzer" | "Translator"),
        }
    }

    fn notice(self) -> String {
        match self {
            Self::Ai => say!(
                "🔒 **Bevor es losgeht**\nDeine Fragen und dein Anzeigename gehen an Anthropic in den USA, den Anbieter des KI-Chats. Dort werden sie verarbeitet und in der Regel nach spätestens 30 Tagen gelöscht. Ich selbst merke mir nur die letzten Nachrichten im Kanal, höchstens einen Tag lang.\nSchreib nichts Vertrauliches. Bist du unter 16, brauchst du die Erlaubnis deiner Eltern.\nMit `/privacy` kannst du deine Zustimmung jederzeit zurückziehen."
                    | "🔒 **Before we start**\nYour questions and your display name go to Anthropic in the USA, the provider of the AI chat. They are processed there and usually deleted after 30 days at the latest. I only remember the latest messages in the channel, for one day at most.\nDon't write anything confidential. If you are under 16, you need your parents' permission.\nYou can withdraw your consent at any time with `/privacy`."
            ),
            Self::Translate => say!(
                "🔒 **Bevor es losgeht**\nDer Text geht an den Dienst MyMemory in Italien, der ihn übersetzt und dabei auch speichern kann. Dein Name geht nicht mit.\nÜbersetze nichts Vertrauliches. Bist du unter 16, brauchst du die Erlaubnis deiner Eltern.\nMit `/privacy` kannst du deine Zustimmung jederzeit zurückziehen."
                    | "🔒 **Before we start**\nThe text goes to the service MyMemory in Italy, which translates it and may also store it. Your name is not sent.\nDon't translate anything confidential. If you are under 16, you need your parents' permission.\nYou can withdraw your consent at any time with `/privacy`."
            ),
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Privacy {
    /// Fristen in Tagen, ohne Angabe die übliche.
    days: Option<u32>,
    warnings: Option<u32>,
    /// Wer den Server verlassen hat und wann das aufgefallen ist.
    gone: BTreeMap<UserId, u64>,
    /// Wer womit einverstanden ist, seit wann.
    agreed: BTreeMap<UserId, BTreeMap<Purpose, u64>>,
    /// Seit wann der Bot nicht mehr auf diesem Server ist.
    left: Option<u64>,
}

pub type Data = Guilds<Privacy>;

impl Privacy {
    fn wait(&self) -> u64 {
        u64::from(self.days.unwrap_or(DAYS)) * DAY
    }

    fn is_due(&self, since: u64, now: u64) -> bool {
        since + self.wait() <= now
    }
}

impl Personal for Privacy {
    fn about(&self, user: UserId) -> Vec<String> {
        let agreed = self.agreed.get(&user).into_iter().flatten();
        let mut all: Vec<_> = agreed
            .map(|(purpose, at)| {
                say!(
                    "Zustimmung für {}: seit {}" | "Consent for {}: since {}",
                    purpose.name(),
                    day(*at)
                )
            })
            .collect();
        if let Some(at) = self.gone.get(&user) {
            all.push(say!(
                "Server verlassen: bemerkt am {}" | "Left the server: noticed on {}",
                day(*at)
            ));
        }
        all
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.agreed.remove(&user);
        self.gone.remove(&user);
    }

    fn people(&self) -> Vec<UserId> {
        self.agreed
            .keys()
            .chain(self.gone.keys())
            .copied()
            .collect()
    }
}

/// Datum für Dateien und das Dashboard, dort zeigt niemand `<t:…>` an.
pub fn day(at: u64) -> String {
    let (day, month, year) = kit::date((at as i64 + kit::berlin(at)) / DAY as i64);
    say!("{day:02}.{month:02}.{year}" | "{year}-{month:02}-{day:02}")
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    days: u32,
    warnings: u32,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    store.privacy.read(guild, |p| Form {
        days: p.days.unwrap_or(DAYS),
        warnings: p.warnings.unwrap_or(WARNINGS),
    })
}

pub fn apply(store: &Store, guild: GuildId, form: Form) -> Result<(), String> {
    if !(1..=MAX_DAYS).contains(&form.days) {
        return Err(say!(
            "Erlaubt sind 1 bis {MAX_DAYS} Tage nach dem Austritt."
                | "1 to {MAX_DAYS} days after leaving are allowed."
        ));
    }
    if !(1..=MAX_WARNINGS).contains(&form.warnings) {
        return Err(say!(
            "Verwarnungen können 1 bis {MAX_WARNINGS} Tage gelten."
                | "Warnings can last 1 to {MAX_WARNINGS} days."
        ));
    }
    store.privacy.with(guild, |p| {
        p.days = Some(form.days);
        p.warnings = Some(form.warnings);
    });
    Ok(())
}

// ---------------------------------------------------------------- Zustimmung

/// Wann wer zuletzt gefragt wurde. Nur im Speicher.
#[derive(Default)]
pub struct Asked(Mutex<HashMap<(GuildId, UserId), Instant>>);

impl Asked {
    /// `true`, wenn jetzt ein Hinweis passt.
    fn may(&self, key: (GuildId, UserId)) -> bool {
        let mut all = lock(&self.0);
        let now = Instant::now();
        all.retain(|_, until| *until > now);
        match all.contains_key(&key) {
            true => false,
            false => all.insert(key, now + PAUSE).is_none(),
        }
    }

    fn quiet(&self, key: (GuildId, UserId)) {
        lock(&self.0).insert(key, Instant::now() + DECLINED);
    }
}

pub fn has_agreed(store: &Store, guild: GuildId, user: UserId, purpose: Purpose) -> bool {
    let agreed = |p: &Privacy| {
        p.agreed
            .get(&user)
            .is_some_and(|a| a.contains_key(&purpose))
    };
    store.privacy.read(guild, agreed)
}

fn question(user: UserId, purpose: Purpose) -> Vec<CreateActionRow> {
    let key = purpose.key();
    let mut buttons = vec![
        button(
            format!("privacy:yes:{key}:{user}"),
            say!("Einverstanden" | "I agree"),
            ButtonStyle::Success,
        ),
        button(
            format!("privacy:no:{key}:{user}"),
            say!("Nein" | "No"),
            ButtonStyle::Secondary,
        ),
    ];
    buttons.extend(notice_link());
    kit::rows(buttons)
}

fn notice_link() -> Option<CreateButton> {
    let link = crate::legal::link()?;
    Some(CreateButton::new_link(link).label(say!("Datenschutzerklärung" | "Privacy notice")))
}

/// Fragt nur beim ersten Mal nach. `false`: Die Antwort ist schon verschickt.
pub async fn ask(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
    purpose: Purpose,
) -> serenity::Result<bool> {
    if has_agreed(&bot.store(), guild, cmd.user.id, purpose) {
        return Ok(true);
    }
    let message = response(purpose.notice(), true).components(question(cmd.user.id, purpose));
    cmd.create_response(ctx, CreateInteractionResponse::Message(message))
        .await?;
    Ok(false)
}

/// Dasselbe für eine Nachricht im Kanal. Wer nicht will, wird dort nicht ständig gefragt.
pub async fn ask_in_channel(
    ctx: &Context,
    bot: &Bot,
    m: &Message,
    guild: GuildId,
    purpose: Purpose,
) -> bool {
    let store = bot.store();
    let user = m.author.id;
    if has_agreed(&store, guild, user, purpose) {
        return true;
    }
    if store.asked.may((guild, user)) {
        let message = kit::message(purpose.notice())
            .reference_message(m)
            .components(question(user, purpose));
        crate::journal::tell(
            "privacy",
            "Frage nach der Einwilligung",
            m.channel_id.send_message(ctx, message).await,
        );
    }
    false
}

async fn answer(
    ctx: &Context,
    bot: &Bot,
    c: &ComponentInteraction,
    guild: GuildId,
    (yes, purpose, user): (bool, &str, &str),
) -> serenity::Result<()> {
    let Some(purpose) = Purpose::parse(purpose) else {
        return Ok(());
    };
    if c.user.id.to_string() != user {
        let text =
            say!("Diese Frage geht an jemand anderen." | "This question is for someone else.");
        return whisper(ctx, c, text).await;
    }
    let store = bot.store();
    let text = match yes {
        true => {
            store.privacy.with(guild, |p| {
                p.agreed
                    .entry(c.user.id)
                    .or_default()
                    .insert(purpose, now())
            });
            say!("✅ Danke! Frag jetzt einfach noch einmal." | "✅ Thank you! Now just ask again.")
        }
        false => {
            store.asked.quiet((guild, c.user.id));
            say!("In Ordnung, es wurde nichts verschickt." | "Alright, nothing has been sent.")
        }
    };
    let message = response(text, true).components(vec![]);
    kit::replace(ctx, c, message).await
}

// ---------------------------------------------------------------- Befehl

pub fn definition() -> CreateCommand {
    slash(
        "privacy",
        "Zeigt und löscht, was der Bot über dich speichert",
    )
}

fn file(server: &str, user: UserId, lines: &[String]) -> CreateAttachment {
    let head = say!(
        "Gespeichert über das Discord-Konto {user} auf dem Server „{server}“, Stand {}."
            | "Stored about the Discord account {user} on the server \"{server}\", as of {}.",
        day(now())
    );
    let text = format!("{head}\r\n\r\n{}\r\n", lines.join("\r\n"));
    let name = say!("meine-daten.txt" | "my-data.txt");
    CreateAttachment::bytes(text.into_bytes(), name)
}

fn overview(store: &Store, guild: GuildId, user: UserId) -> kit::Response {
    let lines = store.about_member(guild, user);
    let mut buttons = vec![];
    let text = match lines.is_empty() {
        true => say!(
            "Auf diesem Server ist nichts über dich gespeichert."
                | "Nothing about you is stored on this server."
        ),
        false => {
            let id = |end: &str| format!("privacy:{end}");
            buttons.push(button(
                id("file"),
                say!("Als Datei" | "As a file"),
                ButtonStyle::Primary,
            ));
            if store.privacy.read(guild, |p| p.agreed.contains_key(&user)) {
                buttons.push(button(
                    id("withdraw"),
                    say!("Zustimmung zurückziehen" | "Withdraw consent"),
                    ButtonStyle::Secondary,
                ));
            }
            buttons.push(button(
                id("erase"),
                say!("Löschen" | "Delete"),
                ButtonStyle::Danger,
            ));
            lines.iter().map(|l| format!("• {l}\n")).collect()
        }
    };
    let days = form(store, guild).days;
    let foot = say!(
        "\nVerlässt du den Server, wird alles nach {days} Tagen gelöscht. Nachrichten in den Kanälen speichert Discord, nicht ich."
            | "\nIf you leave the server, everything is deleted after {days} days. Messages in channels are stored by Discord, not by me."
    );
    let text = format!("{}{foot}", super::shorten(&text, 3500));
    buttons.extend(notice_link());
    let title = say!("🔒 Deine Daten" | "🔒 Your data");
    response("", true)
        .embed(kit::embed(title, text))
        .components(kit::rows(buttons))
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let message = overview(&bot.store(), guild, cmd.user.id);
    cmd.create_response(ctx, CreateInteractionResponse::Message(message))
        .await
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let store = bot.store();
    let user = c.user.id;
    let parts: Vec<_> = c.data.custom_id.split(':').skip(1).collect();
    match parts[..] {
        ["yes", purpose, who] => answer(ctx, bot, c, guild, (true, purpose, who)).await,
        ["no", purpose, who] => answer(ctx, bot, c, guild, (false, purpose, who)).await,
        ["file"] => {
            let name = ctx.cache.guild(guild).map(|g| g.name.clone());
            let lines = store.about_member(guild, user);
            let file = file(&name.unwrap_or_default(), user, &lines);
            let message = response("", true).add_file(file);
            c.create_response(ctx, CreateInteractionResponse::Message(message))
                .await
        }
        ["withdraw"] => {
            store.privacy.with(guild, |p| p.agreed.remove(&user));
            store.chats.forget(user);
            kit::replace(ctx, c, overview(&store, guild, user)).await
        }
        ["erase"] => {
            let text = say!(
                "**Wirklich alles löschen?**\nLevel, Spielgeld, Karten, Geburtstag, Erinnerungen, Bewerbungen und alles andere hier ist danach weg, auch deine Teilnahmen an Gewinnspielen und Terminen. Das lässt sich nicht rückgängig machen.\nVerwarnungen sowie offene Tickets und Gespräche mit dem Team bleiben. Darüber entscheidet die Serverleitung."
                    | "**Really delete everything?**\nLevels, coins, cards, birthday, reminders, applications and everything else here will be gone, including your entries in giveaways and events. This cannot be undone.\nWarnings as well as open tickets and conversations with the team stay. The server staff decides about those."
            );
            let buttons = vec![
                button(
                    "privacy:erase-now",
                    say!("Endgültig löschen" | "Delete for good"),
                    ButtonStyle::Danger,
                ),
                button(
                    "privacy:back",
                    say!("Abbrechen" | "Cancel"),
                    ButtonStyle::Secondary,
                ),
            ];
            let message = response("", true)
                .embed(kit::embed(say!("🔒 Deine Daten" | "🔒 Your data"), text))
                .components(kit::rows(buttons));
            kit::replace(ctx, c, message).await
        }
        ["erase-now"] => {
            store.forget_member(guild, user, false);
            kit::replace(ctx, c, overview(&store, guild, user)).await
        }
        _ => kit::replace(ctx, c, overview(&store, guild, user)).await,
    }
}

// ---------------------------------------------------------------- Fristen

/// Merkt sich, dass jemand gegangen ist, wenn es dazu überhaupt Daten gibt.
pub fn on_leave(bot: &Bot, guild: GuildId, user: UserId) {
    let store = bot.store();
    if !store.about_member(guild, user).is_empty() {
        store
            .privacy
            .with(guild, |p| *p.gone.entry(user).or_insert(now()));
    }
}

/// Wer zurückkommt, findet alles wie vorher.
pub fn on_return(bot: &Bot, guild: GuildId, user: UserId) {
    let store = bot.store();
    if store.privacy.read(guild, |p| p.gone.contains_key(&user)) {
        store.privacy.with(guild, |p| p.gone.remove(&user));
    }
}

/// Reihum alle, über die etwas gespeichert ist. So fällt auch auf, wer ging, während der
/// Bot aus war oder nichts von Mitgliedern erfährt.
#[derive(Default)]
pub struct Round {
    left: Vec<(GuildId, UserId)>,
    began: Option<Instant>,
}

impl Round {
    fn next(&mut self, store: &Store) -> Option<(GuildId, UserId)> {
        let day = Duration::from_secs(DAY);
        if self.left.is_empty() && self.began.is_none_or(|at| at.elapsed() >= day) {
            self.began = Some(Instant::now());
            for guild in store.guilds() {
                let gone: BTreeSet<_> = store
                    .privacy
                    .read(guild, |p| p.gone.keys().copied().collect());
                let people = store.people(guild).into_iter();
                let people = people.filter(|user| !gone.contains(user));
                self.left.extend(people.map(|user| (guild, user)));
            }
        }
        self.left.pop()
    }
}

/// Ob Discord sicher sagt, dass es etwas nicht (mehr) gibt. Bei Störungen bleibt alles.
fn is_missing(e: &serenity::Error, codes: &[isize]) -> bool {
    match e {
        serenity::Error::Http(HttpError::UnsuccessfulRequest(r)) => codes.contains(&r.error.code),
        _ => false,
    }
}

/// `None`: Das lässt sich gerade nicht sagen.
async fn is_member(http: &Http, guild: GuildId, user: UserId) -> Option<bool> {
    match http.get_member(guild, user).await {
        Ok(_) => Some(true),
        // Unbekanntes Mitglied, unbekanntes Konto.
        Err(e) if is_missing(&e, &[10_007, 10_013]) => Some(false),
        Err(_) => None,
    }
}

/// Fragt höchstens ein Mitglied je Aufruf bei Discord nach, also alle fünf Sekunden eins.
pub async fn tick(ctx: &Context, bot: &Bot, round: &mut Round) {
    let store = bot.store();
    let here: HashSet<_> = ctx.cache.guilds().into_iter().collect();
    let now = now();
    let due = store.privacy.ids().into_iter().find_map(|guild| {
        let first = |p: &Privacy| {
            let mut gone = p.gone.iter();
            let due = gone.find(|(_, at)| p.is_due(**at, now));
            due.map(|(user, _)| (guild, *user))
        };
        here.contains(&guild)
            .then(|| store.privacy.read(guild, first))?
    });
    if let Some((guild, user)) = due {
        match is_member(&ctx.http, guild, user).await {
            Some(true) => on_return(bot, guild, user),
            Some(false) => {
                store.forget_member(guild, user, true);
                tracing::info!(bot = %bot.id, "Daten eines Mitglieds nach Ablauf der Frist gelöscht");
            }
            // Hinten anstellen, sonst hielte ein einzelner Fall alle anderen auf.
            None => store.privacy.with(guild, |p| {
                let retry = (now + DAY).saturating_sub(p.wait());
                p.gone.insert(user, retry);
            }),
        }
        return;
    }
    while let Some((guild, user)) = round.next(&store) {
        // Ohne den Server im Speicher ist er gerade gestört oder verlassen.
        let known = ctx
            .cache
            .guild(guild)
            .map(|g| g.members.contains_key(&user));
        match known {
            None | Some(true) => continue,
            Some(false) => {}
        }
        if is_member(&ctx.http, guild, user).await == Some(false) {
            on_leave(bot, guild, user);
        }
        return;
    }
}

/// Server, von denen der Bot entfernt wurde, und abgelaufene Verwarnungen.
pub async fn on_minute(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    let here: HashSet<_> = ctx.cache.guilds().into_iter().collect();
    let now = now();
    for guild in store.guilds() {
        let left = store.privacy.read(guild, |p| p.left);
        match (here.contains(&guild), left) {
            (true, Some(_)) => store.privacy.with(guild, |p| p.left = None),
            (true, None) => {
                let days = form(&store, guild).warnings;
                let oldest = now.saturating_sub(u64::from(days) * DAY);
                store.cases.expire(guild, oldest);
            }
            (false, None) => store.privacy.with(guild, |p| p.left = Some(now)),
            (false, Some(at)) if store.privacy.read(guild, |p| p.is_due(at, now)) => {
                // Unbekannter Server, kein Zugriff.
                let gone = match ctx.http.get_guild(guild).await {
                    Ok(_) => false,
                    Err(e) => is_missing(&e, &[10_004, 50_001]),
                };
                if gone {
                    store.forget_guild(guild);
                    let me = ctx.cache.current_user().id;
                    super::music::forget_files(me, bot, guild).await;
                    tracing::info!(bot = %bot.id, "Daten eines verlassenen Servers gelöscht");
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
