//! Gemeinsames Werkzeug der Module: Daten je Server, Optionen, Rechte, Zeiten.

use crate::discord::tr;
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, CommandOptionType, ComponentInteraction, Context,
    CreateActionRow, CreateButton, CreateCommandOption, CreateEmbed, CreateInteractionResponse,
    CreateInteractionResponseMessage, CreateMessage, GuildId, Http, Member, ModalInteraction,
    PartialChannel, Permissions, ResolvedOption, ResolvedValue, Role, User, UserId,
};

use super::{no_mentions, option};
use crate::manager::lock;

pub const BLUE: u32 = 0x5865f2;
pub const GREEN: u32 = 0x57f287;
pub const RED: u32 = 0xed4245;
pub const YELLOW: u32 = 0xfee75c;

/// Einstellungen und Daten eines Moduls, getrennt nach Server.
pub struct Guilds<T>(Mutex<All<T>>);

struct All<T> {
    data: HashMap<GuildId, T>,
    /// Seit dem letzten Speichern womöglich geändert.
    touched: HashSet<GuildId>,
}

impl<T> Default for Guilds<T> {
    fn default() -> Self {
        Self(Mutex::new(All {
            data: HashMap::new(),
            touched: HashSet::new(),
        }))
    }
}

impl<T: Clone + Default> Guilds<T> {
    /// Was seit dem letzten Aufruf womöglich geändert wurde, mit `all` alles.
    pub fn changed(&self, all: bool) -> Vec<(GuildId, T)> {
        let mut own = lock(&self.0);
        let touched = std::mem::take(&mut own.touched);
        let own = own.data.iter().filter(|(g, _)| all || touched.contains(g));
        own.map(|(g, t)| (*g, t.clone())).collect()
    }

    pub fn load(data: Vec<(GuildId, T)>) -> Self {
        let new = Self::default();
        lock(&new.0).data.extend(data);
        new
    }

    pub fn get(&self, guild: GuildId) -> T {
        lock(&self.0).data.get(&guild).cloned().unwrap_or_default()
    }

    /// Liest oder ändert die Daten eines Servers. Nicht über `await` hinweg möglich.
    pub fn with<R>(&self, guild: GuildId, f: impl FnOnce(&mut T) -> R) -> R {
        let mut own = lock(&self.0);
        own.touched.insert(guild);
        f(own.data.entry(guild).or_default())
    }

    /// Liest nur und merkt deshalb nichts zum Speichern vor.
    pub fn read<R>(&self, guild: GuildId, f: impl FnOnce(&T) -> R) -> R
    where
        T: Default,
    {
        match lock(&self.0).data.get(&guild) {
            Some(own) => f(own),
            None => f(&T::default()),
        }
    }

    /// Die Zeilen in der Datenbank verschwinden erst mit `Store::save_again`.
    pub fn remove(&self, guild: GuildId) {
        let mut own = lock(&self.0);
        own.data.remove(&guild);
        own.touched.remove(&guild);
    }

    pub fn ids(&self) -> Vec<GuildId> {
        lock(&self.0).data.keys().copied().collect()
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `90` (Minuten), `45s`, `2h`, `1d12h`, `1w` in Sekunden.
pub fn seconds(text: &str) -> Option<u64> {
    let text = text.trim().to_lowercase();
    if let Ok(minutes) = text.parse::<u64>() {
        return minutes.checked_mul(60).filter(|s| *s > 0);
    }
    let (mut total, mut digits) = (0u64, String::new());
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let unit = match c {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'd' | 't' => 86_400,
            'w' => 604_800,
            _ => return None,
        };
        let count = std::mem::take(&mut digits).parse::<u64>().ok()?;
        total = total.checked_add(count.checked_mul(unit)?)?;
    }
    (digits.is_empty() && total > 0).then_some(total)
}

/// Tag, Monat, Jahr und Wochentag (0 = Montag) zu Tagen seit 1970.
pub fn date(days: i64) -> (u32, u32, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (day, month, yoe + era * 400 + i64::from(month <= 2))
}

/// Tage seit 1970; `None` bei einem Datum, das es nicht gibt.
pub fn days(day: u32, month: u32, year: i64) -> Option<i64> {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    ((1..=12).contains(&month) && date(days) == (day, month, year)).then_some(days)
}

/// Abstand der deutschen Uhrzeit zu UTC in Sekunden, mit Sommerzeit.
pub fn berlin(utc: u64) -> i64 {
    let (_, _, year) = date(utc as i64 / 86_400);
    let last_sunday = |month| {
        let last = days(31, month, year).unwrap_or(0);
        // Der 1.1.1970 war ein Donnerstag.
        (last - (last + 4).rem_euclid(7)) * 86_400 + 3600
    };
    let summer = (last_sunday(3)..last_sunday(10)).contains(&(utc as i64));
    3600 + if summer { 3600 } else { 0 }
}

/// `24.12.2026 18:30` oder `24.12. 18:30` in deutscher Zeit als Unix-Zeit.
pub fn moment(text: &str, now: u64) -> Option<u64> {
    let mut parts = text.split_whitespace();
    let (day, time) = (parts.next()?, parts.next().unwrap_or("0:00"));
    if parts.next().is_some() {
        return None;
    }
    let mut d = day.trim_end_matches('.').split('.');
    let (day, month) = (d.next()?.parse().ok()?, d.next()?.parse().ok()?);
    let (hour, minute) = time.split_once(':')?;
    let (hour, minute): (u64, u64) = (hour.parse().ok()?, minute.parse().ok()?);
    if hour > 23 || minute > 59 {
        return None;
    }
    let at = |year| {
        let local = days(day, month, year)? * 86_400 + (hour * 3600 + minute * 60) as i64;
        let guess = local - 3600;
        u64::try_from(local - berlin(guess.max(0) as u64)).ok()
    };
    match d.next() {
        Some(year) => at(year.parse().ok()?),
        None => {
            let year = date(now as i64 / 86_400).2;
            at(year).filter(|t| *t > now).or_else(|| at(year + 1))
        }
    }
}

pub fn user_arg<'a>(options: &[ResolvedOption<'a>], name: &str) -> Option<&'a User> {
    options.iter().find_map(|o| match o.value {
        ResolvedValue::User(u, _) if o.name == name => Some(u),
        _ => None,
    })
}

pub fn role_arg<'a>(options: &[ResolvedOption<'a>], name: &str) -> Option<&'a Role> {
    options.iter().find_map(|o| match o.value {
        ResolvedValue::Role(r) if o.name == name => Some(r),
        _ => None,
    })
}

pub fn channel_arg<'a>(options: &[ResolvedOption<'a>], name: &str) -> Option<&'a PartialChannel> {
    options.iter().find_map(|o| match o.value {
        ResolvedValue::Channel(c) if o.name == name => Some(c),
        _ => None,
    })
}

pub fn bool_arg(options: &[ResolvedOption<'_>], name: &str) -> Option<bool> {
    options.iter().find_map(|o| match o.value {
        ResolvedValue::Boolean(b) if o.name == name => Some(b),
        _ => None,
    })
}

pub fn text(name: &str, description: &str, max: u16) -> CreateCommandOption {
    option(CommandOptionType::String, name, description).max_length(max)
}

pub fn number(name: &str, description: &str, min: u64, max: u64) -> CreateCommandOption {
    option(CommandOptionType::Integer, name, description)
        .min_int_value(min)
        .max_int_value(max)
}

pub fn user(description: &str) -> CreateCommandOption {
    option(CommandOptionType::User, "mitglied", description)
}

pub fn role(description: &str) -> CreateCommandOption {
    option(CommandOptionType::Role, "rolle", description)
}

pub fn channel(description: &str) -> CreateCommandOption {
    option_channel("kanal", description)
}

/// Ein zweiter Kanal braucht einen eigenen Namen.
pub fn option_channel(name: &str, description: &str) -> CreateCommandOption {
    use serenity::all::ChannelType::{News, Text};
    option(CommandOptionType::Channel, name, description).channel_types(vec![Text, News])
}

pub fn choices(option: CreateCommandOption, all: &[(&str, &str)]) -> CreateCommandOption {
    all.iter().fold(option, |o, (label, value)| {
        o.add_string_choice(*label, *value)
    })
}

pub fn may(member: Option<&Member>, need: Permissions) -> bool {
    let have = member.and_then(|m| m.permissions);
    have.is_some_and(|p| p.administrator() || p.contains(need))
}

/// Serveradmins können Befehle für andere Rollen freigeben, das Discord-Recht gilt trotzdem.
pub fn allowed(cmd: &CommandInteraction, need: Permissions) -> bool {
    may(cmd.member.as_deref(), need)
}

pub fn embed(title: impl Into<String>, body: impl Into<String>) -> CreateEmbed {
    let body = super::shorten(&body.into(), 4096);
    CreateEmbed::new()
        .title(super::shorten(&title.into(), 256))
        .description(body)
        .colour(BLUE)
}

pub fn button(id: impl Into<String>, label: impl Into<String>, style: ButtonStyle) -> CreateButton {
    let label = super::shorten(&label.into(), 80);
    CreateButton::new(id).label(label).style(style)
}

/// Verteilt Schaltflächen auf Reihen zu je fünf.
pub fn rows(buttons: Vec<CreateButton>) -> Vec<CreateActionRow> {
    let rows = buttons.chunks(5).take(5);
    rows.map(|r| CreateActionRow::Buttons(r.to_vec())).collect()
}

pub type Response = CreateInteractionResponseMessage;

pub fn message(text: impl Into<String>) -> CreateMessage {
    CreateMessage::new()
        .content(super::shorten(&text.into(), 2000))
        .allowed_mentions(no_mentions())
}

pub fn response(text: impl Into<String>, private: bool) -> CreateInteractionResponseMessage {
    CreateInteractionResponseMessage::new()
        .content(super::shorten(&text.into(), 2000))
        .ephemeral(private)
        .allowed_mentions(no_mentions())
}

pub async fn show(
    ctx: &Context,
    cmd: &CommandInteraction,
    embed: CreateEmbed,
    private: bool,
) -> serenity::Result<()> {
    let message = response("", private).embed(embed);
    cmd.create_response(ctx, CreateInteractionResponse::Message(message))
        .await
}

pub async fn whisper(
    ctx: &Context,
    c: &ComponentInteraction,
    text: impl Into<String>,
) -> serenity::Result<()> {
    let message = CreateInteractionResponse::Message(response(text, true));
    c.create_response(ctx, message).await
}

pub async fn whisper_modal(
    ctx: &Context,
    m: &ModalInteraction,
    text: impl Into<String>,
) -> serenity::Result<()> {
    let message = CreateInteractionResponse::Message(response(text, true));
    m.create_response(ctx, message).await
}

/// Ersetzt die Nachricht, zu der die Schaltfläche gehört.
pub async fn replace(
    ctx: &Context,
    c: &ComponentInteraction,
    message: CreateInteractionResponseMessage,
) -> serenity::Result<()> {
    c.create_response(ctx, CreateInteractionResponse::UpdateMessage(message))
        .await
}

/// Eingaben eines Formulars in der Reihenfolge der Felder.
pub fn inputs(m: &ModalInteraction) -> Vec<String> {
    use serenity::all::ActionRowComponent::InputText;
    let all = m.data.components.iter().flat_map(|r| &r.components);
    all.filter_map(|c| match c {
        InputText(i) => Some(i.value.clone().unwrap_or_default()),
        _ => None,
    })
    .collect()
}

/// Hält die Zahl der gespeicherten Mitglieder klein: Ist kein Platz mehr für ein neues, fällt
/// heraus, wer nach `seen` am längsten nichts getan hat.
pub fn make_room<T>(
    all: &mut HashMap<UserId, T>,
    user: UserId,
    max: usize,
    seen: impl Fn(&T) -> u64,
) {
    if all.len() < max || all.contains_key(&user) {
        return;
    }
    let oldest = all.iter().min_by_key(|(id, own)| (seen(own), **id));
    if let Some(id) = oldest.map(|(id, _)| *id) {
        all.remove(&id);
    }
}

/// Sagt, wo gespielt wird, wenn ein Modul nur in einem Kanal laufen soll und es hier nicht
/// ist. Threads zählen zu ihrem Kanal.
pub fn elsewhere(cmd: &CommandInteraction, only: Option<ChannelId>) -> Option<String> {
    let only = only?;
    let parent = cmd.channel.as_ref().and_then(|c| c.parent_id);
    let here = cmd.channel_id == only || parent == Some(only);
    (!here).then(|| say!("Das geht nur in <#{only}>." | "This only works in <#{only}>."))
}

/// Ein Text auf Deutsch und Englisch.
pub type Both = (&'static str, &'static str);

/// Die passende Fassung aus einer eigenen Liste, die Deutsch und Englisch enthält.
pub fn either((german, english): Both) -> &'static str {
    super::local(german, english)
}

/// Balken aus zehn Kästchen.
pub fn bar(value: u64, max: u64) -> String {
    let full = (value.min(max) * 10).div_ceil(max.max(1)) as usize;
    "█".repeat(full) + &"░".repeat(10 - full)
}

/// Text ohne Zeichen, die Code-Formatierung aufbrechen.
pub fn plain(text: &str, max: usize) -> String {
    super::shorten(&text.replace(['`', '\n', '\r'], " "), max)
}

pub async fn send(http: impl AsRef<Http>, channel: ChannelId, embed: CreateEmbed) -> bool {
    let message = message("").embed(embed);
    channel.send_message(http.as_ref(), message).await.is_ok()
}

/// Rangliste mit Platz, Mitglied und Wert.
pub fn ranking(mut all: Vec<(UserId, u64)>, unit: &str) -> String {
    all.retain(|(_, n)| *n > 0);
    all.sort_by_key(|(u, n)| (std::cmp::Reverse(*n), *u));
    let lines = all.iter().take(10).enumerate().map(|(i, (user, n))| {
        let place = ["🥇", "🥈", "🥉"]
            .get(i)
            .map_or(format!("{}.", i + 1), |m| m.to_string());
        format!("{place} <@{user}> · {n} {unit}")
    });
    match lines.collect::<Vec<_>>().join("\n") {
        t if t.is_empty() => tr("Noch keine Einträge.").into(),
        t => t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_parsed() {
        for (text, wanted) in [
            ("90", Some(5400)),
            ("45s", Some(45)),
            ("1d12h", Some(129_600)),
            ("1w 2d", Some(777_600)),
            ("", None),
            ("0", None),
            ("5x", None),
            ("h", None),
            ("1h5", None),
            ("99999999999999999999d", None),
        ] {
            assert_eq!(seconds(text), wanted, "{text}");
        }
    }

    #[test]
    fn dates_round_trip_and_reject_nonsense() {
        assert_eq!(days(1, 1, 1970), Some(0));
        assert_eq!(days(29, 2, 2024), Some(19_782));
        for bad in [
            (29, 2, 2026),
            (31, 4, 2026),
            (0, 1, 2026),
            (1, 13, 2026),
            (32, 1, 2026),
        ] {
            assert_eq!(days(bad.0, bad.1, bad.2), None, "{bad:?}");
        }
        for d in (-1000..40_000).step_by(37) {
            let (day, month, year) = date(d);
            assert_eq!(days(day, month, year), Some(d));
        }
    }

    #[test]
    fn german_time_follows_daylight_saving() {
        let now = 1_798_329_600; // 27.12.2026 00:00 UTC
        assert_eq!(moment("28.12.2026 13:00", now), Some(1_798_459_200));
        // Im Sommer zwei Stunden vor UTC, ohne Jahr gilt der nächste Termin.
        assert_eq!(moment("1.7. 12:00", now), Some(1_814_436_000));
        for bad in [
            "",
            "31.2.2027 10:00",
            "1.1.2027 25:00",
            "x",
            "1.1.2027 10:00 x",
        ] {
            assert_eq!(moment(bad, now), None, "{bad}");
        }
    }

    #[test]
    fn guild_data_survives_json() {
        let all: Guilds<HashMap<UserId, u64>> = Guilds::default();
        all.with(GuildId::new(1), |m| m.insert(UserId::new(u64::MAX - 1), 5));
        let json = serde_json::to_string(&all.changed(true)).unwrap();
        let back = Guilds::<HashMap<UserId, u64>>::load(serde_json::from_str(&json).unwrap());
        assert_eq!(back.get(GuildId::new(1)), all.get(GuildId::new(1)));
    }
}
