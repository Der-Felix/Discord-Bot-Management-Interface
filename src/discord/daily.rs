//! Frage des Tages: jeden Tag eine andere, eigene zuerst.

use std::{collections::BTreeSet, ops::Range};

use rand::Rng;
use serde::{Deserialize, Serialize};
use serenity::all::{
    AutoArchiveDuration, ChannelId, CommandInteraction, CommandOptionType, Context,
    CreateAllowedMentions, CreateCommand, CreateMessage, CreateThread, GuildId, Http, HttpError,
    Permissions, RoleId,
};

use super::{
    describe, finish, int_arg,
    kit::{
        self, allowed, berlin, bool_arg, channel, channel_arg, date, embed, now, number, plain,
        role, role_arg, text, Guilds,
    },
    local, option, reply,
    settings::{length, Places},
    slash, str_arg, sub_args, subcommand, tr, within, Store,
};
use crate::{journal, manager::Bot};

/// Je Zeile Deutsch und Englisch, getrennt durch `|`. Neue nur ans Ende, die Nummer zählt.
const LIST: &str = include_str!("daily.txt");
const MAX_OWN: usize = 300;
const MAX_TEXT: usize = 300;
const DAY: i64 = 86_400;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Own {
    text: String,
    #[serde(default)]
    used: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Daily {
    pub channel: Option<ChannelId>,
    hour: u8,
    thread: bool,
    role: Option<RoleId>,
    own: Vec<Own>,
    /// Auch Fragen aus der eingebauten Liste.
    list: bool,
    /// Nummern der schon gestellten daraus.
    used: BTreeSet<usize>,
    /// Tag der letzten Frage, in Tagen seit 1970.
    last: i64,
}

impl Default for Daily {
    fn default() -> Self {
        Self {
            channel: None,
            hour: 9,
            thread: false,
            role: None,
            own: vec![],
            list: true,
            used: BTreeSet::new(),
            last: 0,
        }
    }
}

pub type Data = Guilds<Daily>;

#[derive(Serialize, Deserialize)]
pub struct Form {
    channel: Option<ChannelId>,
    hour: u8,
    thread: bool,
    role: Option<RoleId>,
    questions: Vec<String>,
    list: bool,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    store.daily.read(guild, |d| Form {
        channel: d.channel,
        hour: d.hour,
        thread: d.thread,
        role: d.role,
        questions: d.own.iter().map(|q| q.text.clone()).collect(),
        list: d.list,
    })
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    places.channel(form.channel)?;
    places.role(form.role)?;
    if form.hour > 23 {
        return Err(tr("Die Stunde muss zwischen 0 und 23 liegen.").into());
    }
    if form.questions.len() > MAX_OWN {
        return Err(too_many());
    }
    let mut own: Vec<Own> = vec![];
    for text in form.questions {
        let text = checked(&text)?;
        if !own.iter().any(|q| q.text == text) {
            own.push(Own { text, used: false });
        }
    }
    if form.channel.is_some() && own.is_empty() && !form.list {
        return Err(tr("Ohne die eingebaute Liste brauchst du eigene Fragen.").into());
    }
    store.daily.with(guild, |d| {
        for q in &mut own {
            q.used = d.own.iter().any(|old| old.text == q.text && old.used);
        }
        d.own = own;
        d.thread = form.thread;
        d.role = form.role;
        d.list = form.list;
        d.plan(form.channel, form.hour, now());
    });
    Ok(())
}

fn too_many() -> String {
    say!("Höchstens {MAX_OWN} eigene Fragen." | "At most {MAX_OWN} questions of your own.")
}

fn checked(text: &str) -> Result<String, String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(tr("Eine Frage ist leer.").into());
    }
    length(&text, MAX_TEXT)?;
    Ok(text)
}

/// Tag und Stunde in deutscher Zeit.
fn clock(now: u64) -> (i64, u8) {
    let local = now as i64 + berlin(now);
    (local.div_euclid(DAY), (local.rem_euclid(DAY) / 3600) as u8)
}

fn builtin() -> usize {
    LIST.lines().count()
}

fn from_list(at: usize) -> &'static str {
    let line = LIST.lines().nth(at).unwrap_or_default();
    let (german, english) = line.split_once('|').unwrap_or((line, line));
    local(german, english)
}

impl Daily {
    /// Ist die Stunde heute schon vorbei, geht es erst morgen los.
    fn plan(&mut self, channel: Option<ChannelId>, hour: u8, now: u64) {
        let (today, current) = clock(now);
        let is_new = self.channel != channel || self.hour != hour;
        if is_new && channel.is_some() && current >= hour {
            self.last = today;
        }
        self.channel = channel;
        self.hour = hour;
    }

    fn is_due(&self, now: u64) -> bool {
        let (today, hour) = clock(now);
        self.channel.is_some() && self.last < today && hour >= self.hour
    }

    /// Eine noch nicht gestellte Frage, eigene zuerst. Sind alle durch, beginnt es von vorn.
    fn next(&mut self, mut pick: impl FnMut(Range<usize>) -> usize) -> Option<String> {
        let total = if self.list { builtin() } else { 0 };
        let mut own: Vec<_> = (0..self.own.len()).filter(|i| !self.own[*i].used).collect();
        let mut rest: Vec<_> = (0..total).filter(|i| !self.used.contains(i)).collect();
        if own.is_empty() && rest.is_empty() {
            self.own.iter_mut().for_each(|q| q.used = false);
            self.used.clear();
            own = (0..self.own.len()).collect();
            rest = (0..total).collect();
        }
        if !own.is_empty() {
            let at = own[pick(0..own.len())];
            self.own[at].used = true;
            return Some(self.own[at].text.clone());
        }
        if rest.is_empty() {
            return None;
        }
        let at = rest[pick(0..rest.len())];
        self.used.insert(at);
        Some(from_list(at).to_owned())
    }
}

fn post(question: &str, role: Option<RoleId>) -> CreateMessage {
    let ping = role.map_or(String::new(), |r| format!("<@&{r}>"));
    let mentions = CreateAllowedMentions::new().roles(role);
    kit::message(ping)
        .embed(embed(tr("💬 Frage des Tages"), format!("**{question}**")))
        .allowed_mentions(mentions)
}

/// Stellt jetzt eine Frage. `channel` geht vor dem eingestellten Kanal.
pub async fn ask(
    http: &Http,
    store: &Store,
    guild: GuildId,
    channel: Option<ChannelId>,
) -> Result<ChannelId, Failed> {
    let d = store.daily.get(guild);
    let channel = channel.or(d.channel).ok_or(Failed::Setup)?;
    let question = store
        .daily
        .with(guild, |d| d.next(|range| rand::rng().random_range(range)))
        .ok_or(Failed::Setup)?;
    let message = within(store, guild, || post(&question, d.role));
    let sent = match channel.send_message(http, message).await {
        Ok(sent) => sent,
        Err(e) => {
            // Die Frage hat niemand gesehen, sie kommt wieder in den Topf.
            store.daily.with(guild, |now| {
                now.own = keep_edits(&now.own, &d.own);
                now.used = d.used;
            });
            return Err(Failed::Discord(e));
        }
    };
    if d.thread {
        let local = clock(now()).0;
        let (day, month, _) = date(local);
        let name = within(store, guild, || {
            say!("Frage vom {day:02}.{month:02}." | "Question of {day:02}/{month:02}")
        });
        let thread = CreateThread::new(name).auto_archive_duration(AutoArchiveDuration::OneDay);
        let done = channel.create_thread_from_message(http, sent.id, thread);
        journal::tell("daily", "Thread zur Frage öffnen", done.await);
    }
    Ok(channel)
}

/// Fragen von jetzt mit dem alten Stand, welche schon dran waren.
fn keep_edits(now: &[Own], before: &[Own]) -> Vec<Own> {
    let used = |q: &Own| before.iter().any(|b| b.text == q.text && b.used);
    let each = now.iter().map(|q| Own {
        used: used(q),
        text: q.text.clone(),
    });
    each.collect()
}

pub enum Failed {
    /// Kein Kanal oder keine Fragen.
    Setup,
    Discord(serenity::Error),
}

impl Failed {
    pub fn text(&self) -> String {
        match self {
            Self::Setup => {
                tr("Lege zuerst einen Kanal und Fragen fest, zum Beispiel mit `/question setup`.")
                    .into()
            }
            Self::Discord(e) => describe(e),
        }
    }
}

pub fn definition() -> CreateCommand {
    slash("question", "Stellt jeden Tag eine Frage")
        .default_member_permissions(Permissions::MANAGE_GUILD)
        .add_option(
            subcommand("setup", "Legt Kanal und Uhrzeit fest")
                .add_sub_option(channel("Hier erscheint die Frage"))
                .add_sub_option(number("stunde", "Uhrzeit in Deutschland, 0 bis 23", 0, 23))
                .add_sub_option(role("Wird jedes Mal erwähnt").required(false))
                .add_sub_option(
                    option(
                        CommandOptionType::Boolean,
                        "thread",
                        "Öffnet einen Thread für die Antworten",
                    )
                    .required(false),
                ),
        )
        .add_option(subcommand("off", "Stellt keine Fragen mehr"))
        .add_option(subcommand("now", "Stellt sofort eine Frage"))
        .add_option(
            subcommand("add", "Fügt eine eigene Frage hinzu").add_sub_option(text(
                "frage",
                "Eigene Fragen kommen zuerst dran",
                MAX_TEXT as u16,
            )),
        )
        .add_option(subcommand("list", "Zeigt eigene Fragen und den Stand"))
        .add_option(
            subcommand("remove", "Löscht eine eigene Frage").add_sub_option(number(
                "nummer",
                "Nummer aus der Liste",
                1,
                MAX_OWN as u64,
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
    let text = match sub {
        "setup" => {
            let Some(channel) = channel_arg(&options, "kanal").map(|c| c.id) else {
                return reply(ctx, cmd, tr("Der Kanal ist ungültig."), true).await;
            };
            let hour = int_arg(&options, "stunde").unwrap_or(9).clamp(0, 23) as u8;
            store.daily.with(guild, |d| {
                d.plan(Some(channel), hour, now());
                d.role = role_arg(&options, "rolle")
                    .map(|r| r.id)
                    .filter(|r| r.get() != guild.get());
                d.thread = bool_arg(&options, "thread").unwrap_or(false);
            });
            say!(
                "Ab jetzt kommt täglich um {hour} Uhr eine Frage in <#{channel}>."
                    | "From now on there will be a question in <#{channel}> every day at {hour}:00 German time."
            )
        }
        "off" => {
            store.daily.with(guild, |d| d.channel = None);
            tr("Es kommen keine Fragen mehr.").into()
        }
        "now" => {
            cmd.defer_ephemeral(ctx).await?;
            let text = match ask(&ctx.http, &store, guild, None).await {
                Ok(channel) => say!("Gestellt in <#{channel}>." | "Asked in <#{channel}>."),
                Err(failed) => failed.text(),
            };
            return finish(ctx, cmd, text).await;
        }
        "add" => match checked(str_arg(&options, "frage")) {
            Err(text) => text,
            Ok(text) => store.daily.with(guild, |d| {
                if d.own.len() >= MAX_OWN {
                    return too_many();
                }
                if d.own.iter().any(|q| q.text == text) {
                    return tr("Diese Frage gibt es schon.").into();
                }
                d.own.push(Own { text, used: false });
                say!(
                    "Gespeichert als Frage {}." | "Saved as question {}.",
                    d.own.len()
                )
            }),
        },
        "remove" => {
            let number = int_arg(&options, "nummer").unwrap_or(0).max(0) as usize;
            store.daily.with(guild, |d| match number {
                n if (1..=d.own.len()).contains(&n) => {
                    d.own.remove(n - 1);
                    tr("Gelöscht.").into()
                }
                _ => tr("Diese Nummer gibt es nicht.").into(),
            })
        }
        _ => {
            let list = embed(tr("💬 Frage des Tages"), overview(&store.daily.get(guild)));
            return kit::show(ctx, cmd, list, true).await;
        }
    };
    reply(ctx, cmd, text, true).await
}

fn overview(d: &Daily) -> String {
    let head = match d.channel {
        Some(c) => say!(
            "Täglich um {} Uhr in <#{c}>." | "Daily at {}:00 German time in <#{c}>.",
            d.hour
        ),
        None => tr("Ausgeschaltet.").into(),
    };
    let open = d.own.iter().filter(|q| !q.used).count();
    let left = if d.list {
        builtin() - d.used.len().min(builtin())
    } else {
        0
    };
    let state = say!(
        "Noch offen: {open} eigene, {left} aus der Liste."
            | "Still to come: {open} of your own, {left} from the list."
    );
    let own = d.own.iter().enumerate().take(40).map(|(i, q)| {
        let mark = if q.used { "✅" } else { "▫️" };
        format!("{}. {mark} {}", i + 1, plain(&q.text, 80))
    });
    format!("{head}\n{state}\n\n{}", own.collect::<Vec<_>>().join("\n"))
}

pub async fn on_minute(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    for guild in store.daily.ids() {
        if !store.daily.read(guild, |d| d.is_due(now())) {
            continue;
        }
        let refused = match ask(&ctx.http, &store, guild, None).await {
            Ok(_) => true,
            Err(failed) => {
                tracing::warn!(bot = %bot.id, "Frage des Tages: {}", failed.text());
                // Bei einem Ausfall des Netzes geht es in einer Minute weiter.
                match failed {
                    Failed::Setup => true,
                    Failed::Discord(e) => matches!(
                        e,
                        serenity::Error::Http(HttpError::UnsuccessfulRequest(r))
                            if r.status_code.is_client_error()
                    ),
                }
            }
        };
        if refused {
            store.daily.with(guild, |d| d.last = clock(now()).0);
        }
    }
}

pub fn on_channel_delete(bot: &Bot, guild: GuildId, channel: ChannelId) {
    let store = bot.store();
    if store.daily.read(guild, |d| d.channel == Some(channel)) {
        store.daily.with(guild, |d| d.channel = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_complete_in_both_languages() {
        assert!(builtin() >= 120, "{}", builtin());
        let mut seen = BTreeSet::new();
        for line in LIST.lines() {
            let (german, english) = line.split_once('|').expect(line);
            for text in [german, english] {
                assert_eq!(checked(text).as_deref(), Ok(text));
                assert!(seen.insert(text), "doppelt: {text}");
            }
        }
    }

    #[test]
    fn nothing_repeats_until_all_are_used() {
        let own = |text: &str| Own {
            text: text.into(),
            used: false,
        };
        let mut d = Daily {
            own: vec![own("A?"), own("B?")],
            ..Daily::default()
        };
        // Eigene kommen zuerst, dann die ganze Liste.
        let all: Vec<_> = (0..2 + builtin())
            .filter_map(|_| d.next(|r| r.end - 1))
            .collect();
        assert_eq!(all[..2], ["B?", "A?"]);
        assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), 2 + builtin());
        assert_eq!(d.next(|_| 0).as_deref(), Some("A?"));
        assert!(d.used.is_empty());

        d.list = false;
        d.own.clear();
        assert_eq!(d.next(|_| 0), None);
    }

    #[test]
    fn questions_come_once_a_day_at_the_right_hour() {
        // 1. Januar 2027, 10 Uhr in Deutschland.
        let ten = (kit::days(1, 1, 2027).unwrap() * DAY) as u64 + 9 * 3600;
        assert_eq!(clock(ten).1, 10);
        let mut d = Daily::default();
        let channel = Some(ChannelId::new(1));
        assert!(!d.is_due(ten), "ohne Kanal");
        d.plan(channel, 12, ten);
        assert!(!d.is_due(ten) && d.is_due(ten + 2 * 3600));
        d.last = clock(ten).0;
        assert!(!d.is_due(ten + 2 * 3600) && d.is_due(ten + 26 * 3600));
        // Neu eingestellt für eine Stunde, die heute schon vorbei ist.
        let mut d = Daily::default();
        d.plan(channel, 9, ten);
        assert!(!d.is_due(ten) && d.is_due(ten + 86_400));
    }

    #[test]
    fn a_failed_question_returns_and_edits_stay() {
        let own = |text: &str, used| Own {
            text: text.into(),
            used,
        };
        let now = [own("neu", false), own("a", true), own("b", true)];
        let before = [own("a", false), own("b", true)];
        let kept = keep_edits(&now, &before);
        assert_eq!(kept, [own("neu", false), own("a", false), own("b", true)]);
    }
}
