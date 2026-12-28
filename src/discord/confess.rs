//! Anonyme Beiträge über eine Schaltfläche und ein Formular.
//!
//! Wer geschrieben hat, steht nirgends im Klartext. Zum Sperren merkt sich der Bot je Beitrag
//! eine Prüfsumme aus der Nummer des Kontos und einem zufälligen Wert des Servers. Sie
//! verschwindet nach `KEEP` von selbst. Unumkehrbar ist sie nicht: Wer die Datenbank des Bots
//! hat, könnte alle Mitglieder durchprobieren. Das sagen auch die Texte.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context, CreateActionRow,
    CreateCommand, CreateCommandOption, CreateEmbed, CreateInputText, CreateInteractionResponse,
    CreateMessage, CreateModal, GuildId, Http, InputTextStyle, MessageId, ModalInteraction,
    Permissions, UserId,
};
use sha2::{Digest, Sha256};

use super::{
    describe, int_arg,
    kit::{
        self, allowed, button, channel, channel_arg, embed, inputs, may, now, number, response,
        rows, whisper, whisper_modal, Guilds, GREEN, RED,
    },
    manage::group,
    privacy::{day, Personal},
    reply,
    settings::Places,
    slash, sub_args, subcommand, tr, within, Store,
};
use crate::{
    journal,
    manager::{lock, Bot},
};

const MIN_TEXT: u16 = 5;
const MAX_TEXT: u16 = 1500;
const MAX_WAITING: usize = 100;
const MAX_SENT: usize = 500;
const MAX_BLOCKED: usize = 500;
const MAX_PAUSE: u32 = 1440;
/// So lange lässt sich zu einem Beitrag noch jemand sperren.
const KEEP: u64 = 7 * 86_400;
/// So lange wartet ein Beitrag auf eine Entscheidung.
const WAIT: u64 = 14 * 86_400;

/// Prüfsumme statt eines Mitglieds.
type Mark = String;

#[derive(Clone, Serialize, Deserialize)]
struct Waiting {
    text: String,
    by: Mark,
    at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Sent {
    by: Mark,
    at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Confess {
    channel: Option<ChannelId>,
    /// Hier entscheidet das Team, sonst erscheint alles sofort.
    review: Option<ChannelId>,
    /// Pause zwischen zwei Beiträgen in Minuten.
    pause: u32,
    salt: String,
    count: u64,
    waiting: BTreeMap<MessageId, Waiting>,
    /// Veröffentlichte Beiträge nach Nummer.
    sent: BTreeMap<u64, Sent>,
    /// Gesperrte mit der Nummer, unter der die Sperre läuft.
    blocked: BTreeMap<u64, Mark>,
}

impl Default for Confess {
    fn default() -> Self {
        Self {
            channel: None,
            review: None,
            pause: 5,
            salt: String::new(),
            count: 0,
            waiting: BTreeMap::new(),
            sent: BTreeMap::new(),
            blocked: BTreeMap::new(),
        }
    }
}

pub type Data = Guilds<Confess>;

/// Zeit des letzten Beitrags. Nur im Speicher, denn hier steht das Mitglied selbst.
#[derive(Default)]
pub struct Pace(Mutex<HashMap<(GuildId, UserId), u64>>);

impl Pace {
    /// Wie viele Sekunden noch zu warten sind.
    fn left(&self, key: (GuildId, UserId), pause: u32, now: u64) -> u64 {
        let all = lock(&self.0);
        let next = all.get(&key).map_or(0, |at| at + u64::from(pause) * 60);
        next.saturating_sub(now)
    }

    fn note(&self, key: (GuildId, UserId), now: u64) {
        let mut all = lock(&self.0);
        all.retain(|_, at| *at + u64::from(MAX_PAUSE) * 60 > now);
        all.insert(key, now);
    }

    pub fn forget(&self, user: UserId) {
        lock(&self.0).retain(|(_, u), _| *u != user);
    }
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    channel: Option<ChannelId>,
    review: Option<ChannelId>,
    pause: u32,
    panel: Option<ChannelId>,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    store.confess.read(guild, |c| Form {
        channel: c.channel,
        review: c.review,
        pause: c.pause,
        panel: None,
    })
}

pub async fn apply(
    store: &Store,
    http: &Http,
    guild: GuildId,
    form: Form,
    places: &Places,
) -> Result<(), String> {
    for channel in [form.channel, form.review, form.panel] {
        places.channel(channel)?;
    }
    if form.pause > MAX_PAUSE {
        return Err(tr("Die Pause darf höchstens einen Tag lang sein.").into());
    }
    if form.review.is_some() && form.review == form.channel {
        return Err(tr("Das Team braucht einen eigenen Kanal zum Prüfen.").into());
    }
    if let Some(panel) = form.panel {
        if form.channel.is_none() {
            return Err(tr("Wähle zuerst den Kanal für die Beiträge.").into());
        }
        let has_review = form.review.is_some();
        let message = within(store, guild, || invitation(has_review));
        let sent = panel.send_message(http, message).await;
        sent.map_err(|e| describe(&e))?;
    }
    store.confess.with(guild, |c| {
        c.channel = form.channel;
        c.review = form.review;
        c.pause = form.pause;
    });
    Ok(())
}

impl Personal for Confess {
    fn about(&self, user: UserId) -> Vec<String> {
        let mark = self.mark(user);
        let sent = self.sent.iter().filter(|(_, s)| s.by == mark);
        let mut all: Vec<_> = sent
            .map(|(number, s)| {
                say!(
                    "Prüfsumme zum anonymen Beitrag Nr. {number} vom {}, zum Sperren bei Missbrauch"
                        | "Checksum for anonymous post no. {number} from {}, for blocking abuse",
                    day(s.at)
                )
            })
            .collect();
        let waiting = self.waiting.values().filter(|w| w.by == mark);
        all.extend(waiting.map(|w| {
            say!(
                "Anonymer Beitrag vom {}, wartet auf das Team"
                    | "Anonymous post from {}, waiting for the team",
                day(w.at)
            )
        }));
        if self.is_blocked(&mark) {
            all.push(tr("Für anonyme Beiträge gesperrt").into());
        }
        all
    }

    fn forget(&mut self, user: UserId, all: bool) {
        let mark = self.mark(user);
        self.sent.retain(|_, s| s.by != mark);
        self.waiting.retain(|_, w| w.by != mark);
        if all {
            self.blocked.retain(|_, by| *by != mark);
        }
    }

    /// Niemand lässt sich hier benennen, auch vom Bot nicht.
    fn people(&self) -> Vec<UserId> {
        vec![]
    }
}

#[derive(Debug, PartialEq)]
enum Refused {
    Off,
    Blocked,
    Full,
}

impl Confess {
    fn mark(&self, user: UserId) -> Mark {
        let sum = Sha256::digest(format!("{}:{user}", self.salt));
        sum.iter().take(16).map(|b| format!("{b:02x}")).collect()
    }

    /// Ein eigener Zufallswert je Server, damit sich nichts zwischen Servern vergleichen lässt.
    fn prepare(&mut self) {
        if self.salt.is_empty() {
            self.salt = uuid::Uuid::new_v4().simple().to_string();
        }
    }

    fn is_blocked(&self, mark: &str) -> bool {
        self.blocked.values().any(|by| by == mark)
    }

    fn check(&self, user: UserId) -> Result<ChannelId, Refused> {
        let channel = self.channel.ok_or(Refused::Off)?;
        if self.is_blocked(&self.mark(user)) {
            return Err(Refused::Blocked);
        }
        if self.waiting.len() >= MAX_WAITING {
            return Err(Refused::Full);
        }
        Ok(channel)
    }

    fn publish(&mut self, by: Mark, now: u64) -> u64 {
        self.count += 1;
        self.sent.insert(self.count, Sent { by, at: now });
        while self.sent.len() > MAX_SENT {
            self.sent.pop_first();
        }
        self.count
    }

    /// Sperrt, wer hinter einer Prüfsumme steht, unter einer Nummer, die nichts verrät.
    fn block(&mut self, number: u64, by: Mark) {
        if !self.is_blocked(&by) {
            self.blocked.insert(number, by);
        }
        while self.blocked.len() > MAX_BLOCKED {
            self.blocked.pop_first();
        }
    }

    fn expire(&mut self, now: u64) -> bool {
        let before = self.sent.len() + self.waiting.len();
        self.sent.retain(|_, s| s.at + KEEP > now);
        self.waiting.retain(|_, w| w.at + WAIT > now);
        self.sent.len() + self.waiting.len() < before
    }
}

fn write_button() -> CreateActionRow {
    let write = button(
        "confess:write",
        tr("Anonym schreiben"),
        ButtonStyle::Primary,
    );
    CreateActionRow::Buttons(vec![write])
}

/// Was die Schreibenden vorher wissen sollen.
fn honest(has_review: bool) -> String {
    let review = match has_review {
        true => {
            tr("Das Team liest den Text vorher und gibt ihn frei. Es sieht nicht, von wem er ist.")
        }
        false => tr("Der Text erscheint sofort."),
    };
    say!(
        "{review} Auf dem Server sieht niemand deinen Namen. Der Bot merkt sich sieben Tage lang eine Prüfsumme, damit das Team Störer sperren kann. Wer den Bot betreibt, könnte sie mit Aufwand dir zuordnen, und Discord kennt dein Konto immer."
            | "{review} Nobody on the server sees your name. The bot keeps a checksum for seven days so the team can block abusers. Whoever runs the bot could trace it to you with some effort, and Discord always knows your account."
    )
}

fn invitation(has_review: bool) -> CreateMessage {
    kit::message("")
        .embed(embed(tr("🤫 Anonym schreiben"), honest(has_review)))
        .components(vec![write_button()])
}

fn entry(number: u64, text: &str) -> CreateEmbed {
    embed(
        say!("🤫 Anonymer Beitrag Nr. {number}" | "🤫 Anonymous post no. {number}"),
        text,
    )
}

fn window() -> CreateModal {
    let text = CreateInputText::new(InputTextStyle::Paragraph, tr("Dein Beitrag"), "text")
        .min_length(MIN_TEXT)
        .max_length(MAX_TEXT)
        .placeholder(tr("Schreib nichts, woran man dich erkennt."));
    CreateModal::new("confess:send", tr("Anonym schreiben"))
        .components(vec![CreateActionRow::InputText(text)])
}

pub fn definition() -> CreateCommand {
    slash("confess", "Schreibt etwas anonym")
}

pub fn manage() -> Vec<CreateCommandOption> {
    vec![group("confess", "Anonyme Beiträge")
        .add_sub_option(
            subcommand("setup", "Legt den Kanal fest und sendet die Schaltfläche")
                .add_sub_option(channel("Hier erscheinen die Beiträge"))
                .add_sub_option(
                    kit::option_channel("pruefkanal", "Hier gibt dein Team Beiträge frei")
                        .required(false),
                )
                .add_sub_option(
                    number(
                        "pause",
                        "Minuten zwischen zwei Beiträgen, Standard: 5",
                        0,
                        1440,
                    )
                    .required(false),
                ),
        )
        .add_sub_option(subcommand("off", "Nimmt keine Beiträge mehr an"))
        .add_sub_option(
            subcommand("block", "Sperrt, wer einen Beitrag geschrieben hat")
                .add_sub_option(number("nummer", "Nummer des Beitrags", 1, 1_000_000_000)),
        )
        .add_sub_option(
            subcommand("unblock", "Hebt eine Sperre wieder auf").add_sub_option(
                number("nummer", "Leer lassen für alle Sperren", 1, 1_000_000_000).required(false),
            ),
        )]
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    if sub.is_empty() {
        return match blocked(&store, guild, cmd.user.id) {
            Some(text) => reply(ctx, cmd, text, true).await,
            None => {
                cmd.create_response(ctx, CreateInteractionResponse::Modal(window()))
                    .await
            }
        };
    }
    if !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
    }
    let number = int_arg(&options, "nummer").and_then(|n| u64::try_from(n).ok());
    let text = match sub {
        "setup" => {
            let Some(channel) = channel_arg(&options, "kanal").map(|c| c.id) else {
                return reply(ctx, cmd, tr("Der Kanal ist ungültig."), true).await;
            };
            let review = channel_arg(&options, "pruefkanal").map(|c| c.id);
            if review == Some(channel) {
                let text = tr("Das Team braucht einen eigenen Kanal zum Prüfen.");
                return reply(ctx, cmd, text, true).await;
            }
            cmd.defer_ephemeral(ctx).await?;
            let sent = channel.send_message(ctx, invitation(review.is_some()));
            if let Err(e) = sent.await {
                return super::finish(ctx, cmd, describe(&e)).await;
            }
            store.confess.with(guild, |c| {
                c.channel = Some(channel);
                c.review = review;
                c.pause = int_arg(&options, "pause").unwrap_or(5).clamp(0, 1440) as u32;
            });
            let text = say!(
                "✅ Anonyme Beiträge erscheinen in <#{channel}>."
                    | "✅ Anonymous posts appear in <#{channel}>."
            );
            return super::finish(ctx, cmd, text).await;
        }
        "off" => {
            store.confess.with(guild, |c| c.channel = None);
            tr("Anonyme Beiträge sind abgeschaltet.").into()
        }
        "block" => store.confess.with(guild, |c| {
            let number = number.unwrap_or(0);
            match c.sent.get(&number).map(|s| s.by.clone()) {
                Some(by) => {
                    c.block(number, by);
                    say!(
                        "Gesperrt. Mit `/manage confess unblock` und der Nummer {number} hebst du das auf."
                            | "Blocked. Use `/manage confess unblock` with number {number} to lift it."
                    )
                }
                None => tr("Diesen Beitrag gibt es nicht, oder er ist älter als sieben Tage.").into(),
            }
        }),
        _ => store.confess.with(guild, |c| {
            let before = c.blocked.len();
            match number {
                Some(number) => drop(c.blocked.remove(&number)),
                None => c.blocked.clear(),
            }
            match before - c.blocked.len() {
                0 => tr("So eine Sperre gibt es nicht.").into(),
                n => say!("Aufgehobene Sperren: {n}" | "Blocks lifted: {n}"),
            }
        }),
    };
    reply(ctx, cmd, text, true).await
}

/// Warum ein Mitglied gerade nichts einreichen kann.
fn blocked(store: &Store, guild: GuildId, user: UserId) -> Option<String> {
    let (check, pause) = store.confess.read(guild, |c| (c.check(user), c.pause));
    if let Err(why) = check {
        return Some(
            match why {
                Refused::Off => tr("Anonyme Beiträge sind hier nicht eingerichtet."),
                Refused::Blocked => tr("Du kannst hier keine anonymen Beiträge mehr schreiben."),
                Refused::Full => {
                    tr("Gerade warten zu viele Beiträge auf das Team. Versuch es später.")
                }
            }
            .into(),
        );
    }
    match store.pace.left((guild, user), pause, now()) {
        0 => None,
        left => Some(say!(
            "Warte noch {} Minuten bis zum nächsten Beitrag."
                | "Wait {} more minutes before the next post.",
            left.div_ceil(60)
        )),
    }
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let store = bot.store();
    let action = c
        .data
        .custom_id
        .strip_prefix("confess:")
        .unwrap_or_default();
    if action == "write" {
        return match blocked(&store, guild, c.user.id) {
            Some(text) => whisper(ctx, c, text).await,
            None => {
                c.create_response(ctx, CreateInteractionResponse::Modal(window()))
                    .await
            }
        };
    }
    let member = c.member.as_ref();
    if !may(member, Permissions::MANAGE_MESSAGES) && !may(member, Permissions::MANAGE_GUILD) {
        return whisper(ctx, c, tr("Das entscheidet das Team.")).await;
    }
    // Herausnehmen, damit zwei Klicks nicht zweimal veröffentlichen.
    let found = store.confess.with(guild, |own| {
        let waiting = own.waiting.remove(&c.message.id)?;
        Some((waiting, own.channel))
    });
    let Some((waiting, channel)) = found else {
        return whisper(ctx, c, tr("Darüber ist schon entschieden.")).await;
    };
    let by = c.user.id;
    let (state, colour) = match (action, channel) {
        ("yes", Some(channel)) => {
            match publish(&ctx.http, &store, guild, channel, &waiting).await {
                Ok(number) => (
                    say!(
                        "✅ Freigegeben von <@{by}> als Nr. {number}"
                            | "✅ Approved by <@{by}> as no. {number}"
                    ),
                    GREEN,
                ),
                Err(e) => {
                    let id = c.message.id;
                    store
                        .confess
                        .with(guild, |own| own.waiting.insert(id, waiting));
                    return whisper(ctx, c, describe(&e)).await;
                }
            }
        }
        ("yes", None) => {
            let id = c.message.id;
            store
                .confess
                .with(guild, |own| own.waiting.insert(id, waiting));
            let text = tr("Anonyme Beiträge sind hier nicht eingerichtet.");
            return whisper(ctx, c, text).await;
        }
        ("block", _) => {
            let number = store.confess.with(guild, |own| {
                own.count += 1;
                let number = own.count;
                own.block(number, waiting.by.clone());
                number
            });
            (
                say!(
                    "🚫 Abgelehnt und gesperrt von <@{by}>, Sperre Nr. {number}"
                        | "🚫 Declined and blocked by <@{by}>, block no. {number}"
                ),
                RED,
            )
        }
        _ => (
            say!("❌ Abgelehnt von <@{by}>" | "❌ Declined by <@{by}>"),
            RED,
        ),
    };
    let shown = embed(tr("🤫 Anonymer Beitrag"), &waiting.text)
        .colour(colour)
        .field(tr("Stand"), state, false);
    let message = response("", false).embed(shown).components(vec![]);
    kit::replace(ctx, c, message).await
}

async fn publish(
    http: &Http,
    store: &Store,
    guild: GuildId,
    channel: ChannelId,
    waiting: &Waiting,
) -> serenity::Result<u64> {
    let by = waiting.by.clone();
    let number = store.confess.with(guild, |c| c.publish(by, now()));
    let message = kit::message("")
        .embed(entry(number, &waiting.text))
        .components(vec![write_button()]);
    let sent = channel.send_message(http, message).await;
    if sent.is_err() {
        store.confess.with(guild, |c| c.sent.remove(&number));
    }
    sent.map(|_| number)
}

pub async fn on_modal(ctx: &Context, bot: &Bot, m: &ModalInteraction) -> serenity::Result<()> {
    let Some(guild) = m.guild_id else {
        return Ok(());
    };
    let store = bot.store();
    let user = m.user.id;
    if let Some(text) = blocked(&store, guild, user) {
        return whisper_modal(ctx, m, text).await;
    }
    let text = inputs(m).into_iter().next().unwrap_or_default();
    let text = super::shorten(text.trim(), MAX_TEXT.into());
    if text.chars().count() < MIN_TEXT.into() {
        return whisper_modal(ctx, m, tr("Der Text ist zu kurz.")).await;
    }
    // Vor dem Senden, sonst ginge mit zwei Fenstern beides durch.
    store.pace.note((guild, user), now());
    let (by, channel, review) = store.confess.with(guild, |c| {
        c.prepare();
        (c.mark(user), c.channel, c.review)
    });
    let waiting = Waiting {
        text,
        by,
        at: now(),
    };
    let done = match (review, channel) {
        (Some(review), _) => {
            let buttons = rows(vec![
                button("confess:yes", tr("Freigeben"), ButtonStyle::Success),
                button("confess:no", tr("Ablehnen"), ButtonStyle::Secondary),
                button(
                    "confess:block",
                    tr("Ablehnen und sperren"),
                    ButtonStyle::Danger,
                ),
            ]);
            let message = kit::message("")
                .embed(embed(tr("🤫 Anonymer Beitrag"), &waiting.text))
                .components(buttons);
            let sent = review.send_message(ctx, message).await;
            sent.map(|sent| {
                store
                    .confess
                    .with(guild, |c| c.waiting.insert(sent.id, waiting));
                tr("Danke. Dein Beitrag liegt jetzt beim Team, ohne deinen Namen.").to_owned()
            })
        }
        (None, Some(channel)) => {
            let done = publish(&ctx.http, &store, guild, channel, &waiting).await;
            done.map(|_| {
                say!(
                    "Danke. Dein Beitrag steht in <#{channel}>, ohne deinen Namen."
                        | "Thanks. Your post is in <#{channel}>, without your name."
                )
            })
        }
        _ => Ok(tr("Anonyme Beiträge sind hier nicht eingerichtet.").into()),
    };
    match done {
        Ok(text) => whisper_modal(ctx, m, text).await,
        Err(e) => {
            store.pace.forget(user);
            let note = journal::refused("Anonymer Beitrag", &e);
            journal::note(journal::Level::Warn, "confess", &note);
            let text = tr("Der Bot kann dort gerade nicht schreiben. Sag bitte dem Team Bescheid.");
            whisper_modal(ctx, m, text).await
        }
    }
}

pub fn on_minute(bot: &Bot) {
    let store = bot.store();
    let now = now();
    for guild in store.confess.ids() {
        let mut copy = store.confess.get(guild);
        if copy.expire(now) {
            store.confess.with(guild, |c| c.expire(now));
        }
    }
}

pub fn on_channel_delete(bot: &Bot, guild: GuildId, channel: ChannelId) {
    let store = bot.store();
    let own = |c: &Confess| c.channel == Some(channel) || c.review == Some(channel);
    if store.confess.read(guild, own) {
        store.confess.with(guild, |c| {
            // Ohne Prüfkanal erschiene sonst alles ungeprüft.
            c.channel = None;
            c.review = c.review.filter(|r| *r != channel);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Confess {
        let mut c = Confess {
            channel: Some(ChannelId::new(1)),
            ..Confess::default()
        };
        c.prepare();
        c
    }

    #[test]
    fn nobody_is_named_in_what_is_stored() {
        let user = UserId::new(987_654_321);
        let mut c = ready();
        let by = c.mark(user);
        let number = c.publish(by.clone(), 5);
        let id = MessageId::new(7);
        c.waiting.insert(
            id,
            Waiting {
                text: "Hallo".into(),
                by: by.clone(),
                at: 5,
            },
        );
        c.block(number, by.clone());
        assert!(!serde_json::to_string(&c).unwrap().contains("987654321"));
        assert!(c.people().is_empty());
        assert_eq!(c.about(user).len(), 3);
        // Auf einem anderen Server sieht dasselbe Mitglied anders aus.
        assert_ne!(ready().mark(user), by);

        c.forget(user, false);
        assert_eq!(c.about(user), ["Für anonyme Beiträge gesperrt"]);
        c.forget(user, true);
        assert!(c.about(user).is_empty());
    }

    #[test]
    fn blocked_members_stay_out_until_the_block_ends() {
        let (bad, good) = (UserId::new(1), UserId::new(2));
        let mut c = ready();
        assert_eq!(Confess::default().check(bad), Err(Refused::Off));
        let by = c.mark(bad);
        let number = c.publish(by.clone(), 5);
        c.block(number, by.clone());
        c.block(99, by);
        assert_eq!(c.blocked.len(), 1);
        assert_eq!(c.check(bad), Err(Refused::Blocked));
        assert!(c.check(good).is_ok());
        c.blocked.remove(&number);
        assert!(c.check(bad).is_ok());
    }

    #[test]
    fn traces_disappear_after_a_week() {
        let mut c = ready();
        let by = c.mark(UserId::new(1));
        c.publish(by.clone(), 100);
        assert!(!c.expire(100 + KEEP - 1));
        assert!(c.expire(100 + KEEP) && c.sent.is_empty());
        for _ in 0..MAX_SENT + 5 {
            c.publish(by.clone(), 100);
        }
        assert_eq!(c.sent.len(), MAX_SENT);
        assert_eq!(c.count, MAX_SENT as u64 + 6);
    }

    #[test]
    fn the_pause_holds_for_each_member() {
        let pace = Pace::default();
        let key = (GuildId::new(1), UserId::new(1));
        assert_eq!(pace.left(key, 5, 1000), 0);
        pace.note(key, 1000);
        assert_eq!(pace.left(key, 5, 1100), 200);
        assert_eq!(pace.left(key, 5, 1300), 0);
        assert_eq!(pace.left((GuildId::new(2), key.1), 5, 1100), 0);
        pace.forget(key.1);
        assert_eq!(pace.left(key, 5, 1100), 0);
    }
}
