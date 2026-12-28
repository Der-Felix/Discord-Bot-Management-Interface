//! Starboard, Geburtstage, Vorschläge, Erinnerungen und Abwesenheit.

use crate::discord::{tr, within};
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context, CreateActionRow,
    CreateAllowedMentions, CreateCommand, CreateCommandOption, CreateEmbed, CreateEmbedAuthor,
    CreateMessage, EditMessage, GuildId, Message, MessageId, Permissions, Reaction, ReactionType,
    RoleId, UserId,
};

use super::{
    custom::when,
    describe, finish, int_arg,
    kit::{
        self, allowed, berlin, button, channel, channel_arg, date, days, embed, may, now, number,
        plain, role, role_arg, rows, text, Guilds, GREEN, RED, YELLOW,
    },
    manage::group,
    privacy::{day, Personal},
    reaction::check_role,
    reply,
    settings::Places,
    shorten, slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

const MAX_REMINDERS: usize = 25;
const MAX_STARS: usize = 1000;
const MAX_IDEAS: usize = 500;
/// Stunde der Glückwünsche in deutscher Zeit.
const MORNING: i64 = 9;
const MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

#[derive(Clone, Serialize, Deserialize)]
struct Reminder {
    id: u32,
    user: UserId,
    channel: ChannelId,
    text: String,
    at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Idea {
    user: UserId,
    text: String,
    yes: HashSet<UserId>,
    no: HashSet<UserId>,
    /// Angenommen oder abgelehnt.
    decided: Option<bool>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Community {
    star_channel: Option<ChannelId>,
    star_count: u64,
    /// Nachricht und ihre Kopie im Starboard.
    starred: BTreeMap<MessageId, MessageId>,
    birthdays: HashMap<UserId, (u32, u32)>,
    birthday_channel: Option<ChannelId>,
    birthday_role: Option<RoleId>,
    /// Wer gerade die Geburtstagsrolle trägt.
    celebrating: Vec<UserId>,
    /// Letzter Tag mit Glückwünschen.
    greeted: i64,
    idea_channel: Option<ChannelId>,
    ideas: BTreeMap<MessageId, Idea>,
    reminders: Vec<Reminder>,
    next: u32,
    away: HashMap<UserId, (String, u64)>,
}

pub type Data = Guilds<Community>;

impl Personal for Community {
    fn about(&self, user: UserId) -> Vec<String> {
        let mut all = vec![];
        if let Some((day, month)) = self.birthdays.get(&user) {
            all.push(say!(
                "Geburtstag: {day}.{month}." | "Birthday: {month}/{day}"
            ));
        }
        if let Some((text, since)) = self.away.get(&user) {
            all.push(say!(
                "Abwesend seit {}: {text}" | "Away since {}: {text}",
                day(*since)
            ));
        }
        for r in self.reminders.iter().filter(|r| r.user == user) {
            all.push(say!(
                "Erinnerung am {}: {}" | "Reminder on {}: {}",
                day(r.at),
                r.text
            ));
        }
        let mut votes = 0;
        for idea in self.ideas.values() {
            votes += usize::from(idea.yes.contains(&user) || idea.no.contains(&user));
            if idea.user == user {
                all.push(say!("Vorschlag: {}" | "Suggestion: {}", idea.text));
            }
        }
        if votes > 0 {
            all.push(say!(
                "Abgestimmt über {votes} Vorschläge" | "Voted on {votes} suggestions"
            ));
        }
        all
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.birthdays.remove(&user);
        self.celebrating.retain(|u| *u != user);
        self.away.remove(&user);
        self.reminders.retain(|r| r.user != user);
        self.ideas.retain(|_, idea| idea.user != user);
        for idea in self.ideas.values_mut() {
            idea.yes.remove(&user);
            idea.no.remove(&user);
        }
    }

    fn people(&self) -> Vec<UserId> {
        let ideas = self.ideas.values();
        let ideas = ideas.flat_map(|i| i.yes.iter().chain(&i.no).chain([&i.user]));
        let own = self.birthdays.keys().chain(self.away.keys());
        let own = own.chain(self.reminders.iter().map(|r| &r.user));
        own.chain(&self.celebrating).chain(ideas).copied().collect()
    }
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    star_channel: Option<ChannelId>,
    star_count: u64,
    birthday_channel: Option<ChannelId>,
    birthday_role: Option<RoleId>,
    idea_channel: Option<ChannelId>,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    store.community.with(guild, |c| Form {
        star_channel: c.star_channel,
        star_count: match c.star_count {
            0 => 3,
            count => count,
        },
        birthday_channel: c.birthday_channel,
        birthday_role: c.birthday_role,
        idea_channel: c.idea_channel,
    })
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    for channel in [form.star_channel, form.birthday_channel, form.idea_channel] {
        places.channel(channel)?;
    }
    places.assignable(form.birthday_role)?;
    if !(1..=100).contains(&form.star_count) {
        return Err(tr("Erlaubt sind 1 bis 100 Sterne.").into());
    }
    store.community.with(guild, |c| {
        c.star_channel = form.star_channel;
        c.star_count = form.star_count;
        c.birthday_channel = form.birthday_channel;
        c.birthday_role = form.birthday_role;
        c.idea_channel = form.idea_channel;
    });
    Ok(())
}

pub fn definitions() -> Vec<CreateCommand> {
    vec![
        slash("starboard", "Sammelt beliebte Nachrichten in einem Kanal")
            .default_member_permissions(Permissions::MANAGE_GUILD)
            .add_option(
                subcommand("on", "Schaltet das Starboard ein")
                    .add_sub_option(channel("Hier landen die Nachrichten"))
                    .add_sub_option(
                        number("sterne", "Nötige ⭐, Standard: 3", 1, 100).required(false),
                    ),
            )
            .add_option(subcommand("off", "Schaltet es ab")),
        slash("birthday", "Geburtstage")
            .add_option(
                subcommand("set", "Trägt deinen Geburtstag ein")
                    .add_sub_option(number("tag", "Tag", 1, 31))
                    .add_sub_option(number("monat", "Monat", 1, 12)),
            )
            .add_option(subcommand("remove", "Löscht deinen Geburtstag"))
            .add_option(subcommand("list", "Zeigt die nächsten Geburtstage")),
        slash("suggestion", "Vorschläge mit Abstimmung").add_option(
            subcommand("new", "Reicht einen Vorschlag ein").add_sub_option(text(
                "text",
                "Dein Vorschlag",
                1500,
            )),
        ),
        slash("remind", "Erinnert dich an etwas")
            .add_option(
                subcommand("me", "Legt eine Erinnerung an")
                    .add_sub_option(text(
                        "wann",
                        "Zum Beispiel 30m, 2h, 3d oder 24.12. 18:00",
                        30,
                    ))
                    .add_sub_option(text("text", "Woran", 500)),
            )
            .add_option(subcommand("list", "Zeigt deine Erinnerungen"))
            .add_option(
                subcommand("delete", "Löscht eine Erinnerung").add_sub_option(number(
                    "nummer",
                    "Nummer aus der Liste",
                    1,
                    1_000_000,
                )),
            ),
        slash("afk", "Meldet dich ab, wer dich erwähnt, bekommt den Grund")
            .add_option(text("grund", "Warum", 200).required(false)),
    ]
}

pub fn manage() -> Vec<CreateCommandOption> {
    vec![
        group("birthday", "Geburtstage").add_sub_option(
            subcommand("channel", "Kanal für Glückwünsche")
                .add_sub_option(channel("Leer lassen zum Abschalten").required(false))
                .add_sub_option(role("Rolle für den Tag").required(false)),
        ),
        group("suggestion", "Vorschläge").add_sub_option(
            subcommand("channel", "Kanal für Vorschläge")
                .add_sub_option(channel("Hier erscheinen sie")),
        ),
    ]
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let store = &store.community;
    let user = cmd.user.id;
    if cmd.data.name == "afk" {
        let options = cmd.data.options();
        let reason = match plain(str_arg(&options, "grund"), 200) {
            t if t.trim().is_empty() => "abwesend".to_owned(),
            t => t,
        };
        store.with(guild, |c| c.away.insert(user, (reason.clone(), now())));
        return reply(
            ctx,
            cmd,
            say!("💤 <@{user}> ist weg: {reason}" | "💤 <@{user}> is away: {reason}"),
            false,
        )
        .await;
    }
    let (sub, options) = sub_args(cmd.data.options());
    let manages = matches!(sub, "on" | "off" | "channel");
    if manages && !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
    }
    let target = channel_arg(&options, "kanal").map(|c| c.id);
    match (cmd.data.name.as_str(), sub) {
        ("starboard", _) => {
            store.with(guild, |c| {
                c.star_channel = target;
                c.star_count = int_arg(&options, "sterne").unwrap_or(3) as u64;
            });
            reply(ctx, cmd, tr("Gespeichert."), true).await
        }
        ("birthday", "channel") => {
            cmd.defer_ephemeral(ctx).await?;
            let role = role_arg(&options, "rolle");
            if let Some(role) = role {
                if let Err(text) = check_role(ctx, cmd, guild, role).await {
                    return finish(ctx, cmd, text).await;
                }
            }
            store.with(guild, |c| {
                c.birthday_channel = target;
                c.birthday_role = role.map(|r| r.id);
            });
            finish(ctx, cmd, tr("Gespeichert. Glückwünsche kommen um 9 Uhr.")).await
        }
        ("birthday", "set") => {
            let get = |name| int_arg(&options, name).unwrap_or(0) as u32;
            let (day, month) = (get("tag"), get("monat"));
            // 2024 ist ein Schaltjahr, der 29. Februar soll gehen.
            if days(day, month, 2024).is_none() {
                return reply(ctx, cmd, tr("Diesen Tag gibt es nicht."), true).await;
            }
            store.with(guild, |c| c.birthdays.insert(user, (day, month)));
            let text = say!(
                "🎂 Gemerkt: {day}. {}" | "🎂 Noted: {day} {}.",
                tr(MONTHS[month as usize - 1])
            );
            reply(ctx, cmd, text, true).await
        }
        ("birthday", "remove") => {
            store.with(guild, |c| c.birthdays.remove(&user));
            reply(ctx, cmd, tr("Dein Geburtstag ist gelöscht."), true).await
        }
        ("birthday", _) => {
            let mut all: Vec<_> = store.get(guild).birthdays.into_iter().collect();
            let today = date(local(now()) / 86_400);
            all.sort_by_key(|(u, (d, m))| ((*m, *d) < (today.1, today.0), *m, *d, *u));
            let lines = all.iter().take(15).map(|(u, (d, m))| {
                let month = tr(MONTHS[(*m as usize - 1).min(11)]);
                say!("{d}. {month} · <@{u}>" | "{d} {month} · <@{u}>")
            });
            let body = match lines.collect::<Vec<_>>().join("\n") {
                t if t.is_empty() => tr("Noch niemand. Trag dich mit `/birthday set` ein.").into(),
                t => t,
            };
            kit::show(ctx, cmd, embed(tr("🎂 Geburtstage"), body), false).await
        }
        ("suggestion", "channel") => {
            store.with(guild, |c| c.idea_channel = target);
            reply(ctx, cmd, tr("Gespeichert."), true).await
        }
        ("suggestion", _) => suggest(ctx, bot, cmd, guild, str_arg(&options, "text")).await,
        (_, "me") => {
            let now = now();
            let Some(at) = when(str_arg(&options, "wann"), now) else {
                let text = tr("Schreib die Zeit als `30m`, `2h`, `3d` oder `24.12. 18:00`.");
                return reply(ctx, cmd, text, true).await;
            };
            let text = store.with(guild, |c| {
                if c.reminders.iter().filter(|r| r.user == user).count() >= MAX_REMINDERS {
                    return say!(
                        "Höchstens {MAX_REMINDERS} Erinnerungen."
                            | "At most {MAX_REMINDERS} reminders."
                    );
                }
                c.next += 1;
                c.reminders.push(Reminder {
                    id: c.next,
                    user,
                    channel: cmd.channel_id,
                    text: str_arg(&options, "text").into(),
                    at,
                });
                say!("⏰ Ich erinnere dich <t:{at}:R>." | "⏰ I'll remind you <t:{at}:R>.")
            });
            reply(ctx, cmd, text, true).await
        }
        (_, "delete") => {
            let id = int_arg(&options, "nummer").unwrap_or(0) as u32;
            let gone = store.with(guild, |c| {
                let before = c.reminders.len();
                c.reminders.retain(|r| r.id != id || r.user != user);
                c.reminders.len() < before
            });
            let text = if gone {
                tr("Gelöscht.")
            } else {
                tr("Diese Nummer gibt es nicht.")
            };
            reply(ctx, cmd, text, true).await
        }
        _ => {
            let mut all = store.get(guild).reminders;
            all.retain(|r| r.user == user);
            let lines = all
                .iter()
                .map(|r| format!("{}. <t:{}:f>: {}", r.id, r.at, plain(&r.text, 60)));
            let text = match lines.collect::<Vec<_>>().join("\n") {
                t if t.is_empty() => tr("Keine Erinnerungen.").into(),
                t => shorten(&t, 2000),
            };
            reply(ctx, cmd, text, true).await
        }
    }
}

impl Idea {
    fn embed(&self) -> CreateEmbed {
        let (state, colour) = match self.decided {
            Some(true) => (tr("✅ Angenommen"), GREEN),
            Some(false) => (tr("❌ Abgelehnt"), RED),
            None => (tr("Offen"), kit::BLUE),
        };
        let votes = format!("👍 {} · 👎 {}", self.yes.len(), self.no.len());
        embed(tr("💡 Vorschlag"), &self.text)
            .colour(colour)
            .field(tr("Von"), format!("<@{}>", self.user), true)
            .field(tr("Stimmen"), votes, true)
            .field(tr("Stand"), state, true)
    }

    fn buttons(&self) -> Vec<CreateActionRow> {
        if self.decided.is_some() {
            return vec![];
        }
        rows(vec![
            button("idea:yes", "👍", ButtonStyle::Secondary),
            button("idea:no", "👎", ButtonStyle::Secondary),
            button("idea:accept", tr("Annehmen"), ButtonStyle::Success),
            button("idea:decline", tr("Ablehnen"), ButtonStyle::Danger),
        ])
    }

    fn vote(&mut self, user: UserId, yes: bool) {
        let (own, other) = match yes {
            true => (&mut self.yes, &mut self.no),
            false => (&mut self.no, &mut self.yes),
        };
        other.remove(&user);
        // Ein zweiter Klick nimmt die Stimme zurück.
        if !own.remove(&user) {
            own.insert(user);
        }
    }
}

async fn suggest(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
    text: &str,
) -> serenity::Result<()> {
    let store = bot.store();
    let Some(channel) = store.community.get(guild).idea_channel else {
        let text = tr("Es gibt noch keinen Kanal für Vorschläge (`/manage suggestion channel`).");
        return reply(ctx, cmd, text, true).await;
    };
    let idea = Idea {
        user: cmd.user.id,
        text: text.to_owned(),
        yes: HashSet::new(),
        no: HashSet::new(),
        decided: None,
    };
    cmd.defer_ephemeral(ctx).await?;
    let message = kit::message("")
        .embed(idea.embed())
        .components(idea.buttons());
    let text = match channel.send_message(ctx, message).await {
        Ok(m) => {
            store.community.with(guild, |c| {
                c.ideas.insert(m.id, idea);
                if c.ideas.len() > MAX_IDEAS {
                    c.ideas.pop_first();
                }
            });
            say!(
                "Danke! Dein Vorschlag steht in <#{channel}>."
                    | "Thanks! Your suggestion is in <#{channel}>."
            )
        }
        Err(e) => describe(&e),
    };
    finish(ctx, cmd, text).await
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let action = c.data.custom_id.strip_prefix("idea:").unwrap_or_default();
    let decides = matches!(action, "accept" | "decline");
    if decides && !may(c.member.as_ref(), Permissions::MANAGE_GUILD) {
        return kit::whisper(ctx, c, tr("Das entscheidet das Team.")).await;
    }
    let idea = bot.store().community.with(guild, |d| {
        let idea = d.ideas.get_mut(&c.message.id)?;
        match action {
            "accept" => idea.decided = Some(true),
            "decline" => idea.decided = Some(false),
            _ => idea.vote(c.user.id, action == "yes"),
        }
        Some(idea.clone())
    });
    match idea {
        Some(idea) => {
            let message = kit::response("", false)
                .embed(idea.embed())
                .components(idea.buttons());
            kit::replace(ctx, c, message).await
        }
        None => kit::whisper(ctx, c, tr("Dieser Vorschlag ist zu alt.")).await,
    }
}

pub async fn on_reaction(ctx: &Context, bot: &Bot, r: &Reaction) {
    let star = matches!(&r.emoji, ReactionType::Unicode(e) if e.starts_with('⭐'));
    let Some(guild) = r.guild_id.filter(|_| star) else {
        return;
    };
    let store = bot.store();
    let c = store.community.get(guild);
    let Some(board) = c.star_channel.filter(|b| *b != r.channel_id) else {
        return;
    };
    let Ok(m) = ctx.http.get_message(r.channel_id, r.message_id).await else {
        return;
    };
    let count = m
        .reactions
        .iter()
        .find(|x| x.reaction_type == r.emoji)
        .map_or(0, |x| x.count);
    let old = c.starred.get(&m.id).copied();
    if old.is_none() && count < c.star_count {
        return;
    }
    let title = format!("⭐ **{count}** · {}", m.channel_id_link(guild));
    if let Some(copy) = old {
        let edit = EditMessage::new().content(title);
        let _ = board.edit_message(ctx, copy, edit).await;
        return;
    }
    let author = CreateEmbedAuthor::new(m.author.tag()).icon_url(m.author.face());
    let mut post = embed("", &m.content).author(author).colour(YELLOW);
    let picture = m.attachments.iter().find(|a| {
        let kind = a.content_type.as_deref().unwrap_or_default();
        kind.starts_with("image/")
    });
    if let Some(a) = picture {
        post = post.image(&a.url);
    }
    // Vor dem Senden belegen, sonst posten zwei schnelle Sterne doppelt.
    let first = store.community.with(guild, |c| {
        let first = !c.starred.contains_key(&m.id);
        c.starred.entry(m.id).or_insert(m.id);
        first
    });
    if !first {
        return;
    }
    let sent = board
        .send_message(ctx, kit::message(title).embed(post))
        .await;
    store.community.with(guild, |c| match sent {
        Ok(copy) => {
            c.starred.insert(m.id, copy.id);
            if c.starred.len() > MAX_STARS {
                c.starred.pop_first();
            }
        }
        Err(_) => drop(c.starred.remove(&m.id)),
    });
}

trait LinkTo {
    fn channel_id_link(&self, guild: GuildId) -> String;
}

impl LinkTo for Message {
    /// Per REST geladene Nachrichten kennen ihren Server nicht.
    fn channel_id_link(&self, guild: GuildId) -> String {
        format!(
            "https://discord.com/channels/{guild}/{}/{}",
            self.channel_id, self.id
        )
    }
}

pub async fn on_message(ctx: &Context, bot: &Bot, guild: GuildId, m: &Message) {
    let (back, away) = bot.store().community.with(guild, |c| {
        if c.away.is_empty() {
            return (false, vec![]);
        }
        // Das eigene `/afk` erzeugt keine Nachricht des Mitglieds.
        let back = c.away.remove(&m.author.id).is_some();
        let all = m.mentions.iter().filter_map(|u| {
            let (reason, at) = c.away.get(&u.id)?;
            Some(say!(
                "💤 <@{}> ist seit <t:{at}:R> weg: {reason}"
                    | "💤 <@{}> has been away since <t:{at}:R>: {reason}",
                u.id
            ))
        });
        (back, all.take(3).collect::<Vec<_>>())
    });
    let mut lines = away;
    if back {
        lines.push(say!(
            "👋 Willkommen zurück, <@{}>!" | "👋 Welcome back, <@{}>!",
            m.author.id
        ));
    }
    if !lines.is_empty() {
        let message = kit::message(lines.join("\n")).reference_message(m);
        crate::journal::tell(
            "community",
            "Hinweis auf Abwesenheit",
            m.channel_id.send_message(ctx, message).await,
        );
    }
}

fn local(utc: u64) -> i64 {
    utc as i64 + berlin(utc)
}

impl Community {
    /// Wer heute Geburtstag hat, sobald es neun Uhr ist und heute noch niemand gratulierte.
    fn celebrate(&mut self, now: u64) -> Option<Vec<UserId>> {
        let local = local(now);
        let today = local / 86_400;
        if self.greeted == today || local % 86_400 < MORNING * 3600 {
            return None;
        }
        self.greeted = today;
        let (day, month, year) = date(today);
        let leap = days(29, 2, year).is_some();
        let all = self.birthdays.iter().filter(|(_, (d, m))| {
            (*d, *m) == (day, month) || !leap && (*d, *m) == (29, 2) && (day, month) == (28, 2)
        });
        Some(all.map(|(u, _)| *u).collect())
    }
}

pub async fn tick(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    for guild in store.community.ids() {
        let now = now();
        let due: Vec<Reminder> = store.community.with(guild, |c| {
            let (due, rest) = std::mem::take(&mut c.reminders)
                .into_iter()
                .partition(|r| r.at <= now);
            c.reminders = rest;
            due
        });
        for r in due {
            let text = format!("⏰ <@{}>: {}", r.user, r.text);
            let mentions = CreateAllowedMentions::new().users(vec![r.user]);
            let message = kit::message(text).allowed_mentions(mentions);
            crate::journal::tell(
                "community",
                "Erinnerung senden",
                r.channel.send_message(ctx, message).await,
            );
        }
        let greeted = store.community.with(guild, |c| {
            let users = c.celebrate(now)?;
            let old = std::mem::replace(&mut c.celebrating, users.clone());
            Some((users, old, c.birthday_channel, c.birthday_role))
        });
        let Some((users, old, channel, role)) = greeted else {
            continue;
        };
        if let Some(role) = role {
            for user in old {
                crate::journal::tell(
                    "community",
                    "Geburtstagsrolle nehmen",
                    ctx.http.remove_member_role(guild, user, role, None).await,
                );
            }
            for user in &users {
                crate::journal::tell(
                    "community",
                    "Geburtstagsrolle geben",
                    ctx.http.add_member_role(guild, *user, role, None).await,
                );
            }
        }
        if let Some(channel) = channel.filter(|_| !users.is_empty()) {
            let names = users.iter().map(|u| format!("<@{u}>"));
            let names = names.collect::<Vec<_>>().join(", ");
            let text = within(&store, guild, || {
                say!("🎂 Alles Gute zum Geburtstag, {names}!" | "🎂 Happy birthday, {names}!")
            });
            let message = CreateMessage::new()
                .content(shorten(&text, 2000))
                .allowed_mentions(CreateAllowedMentions::new().users(users));
            crate::journal::tell(
                "community",
                "Glückwunsch senden",
                channel.send_message(ctx, message).await,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn birthdays_are_greeted_once_a_day() {
        let mut c = Community::default();
        c.birthdays.insert(UserId::new(1), (28, 2));
        c.birthdays.insert(UserId::new(2), (29, 2));
        let day = days(28, 2, 2026).unwrap() as u64 * 86_400;
        assert_eq!(c.celebrate(day + 7 * 3600), None);
        let mut all = c.celebrate(day + 8 * 3600).unwrap();
        all.sort();
        assert_eq!(all, [UserId::new(1), UserId::new(2)]);
        assert_eq!(c.celebrate(day + 9 * 3600), None);
        // Im Schaltjahr feiert der 29. an seinem eigenen Tag.
        let leap = days(28, 2, 2028).unwrap() as u64 * 86_400 + 40_000;
        assert_eq!(c.celebrate(leap), Some(vec![UserId::new(1)]));
        assert_eq!(c.celebrate(leap + 86_400), Some(vec![UserId::new(2)]));
    }

    #[test]
    fn votes_switch_and_can_be_taken_back() {
        let mut idea = Idea {
            user: UserId::new(1),
            text: String::new(),
            yes: HashSet::new(),
            no: HashSet::new(),
            decided: None,
        };
        let u = UserId::new(2);
        idea.vote(u, true);
        idea.vote(u, false);
        assert_eq!((idea.yes.len(), idea.no.len()), (0, 1));
        idea.vote(u, false);
        assert_eq!((idea.yes.len(), idea.no.len()), (0, 0));
    }
}
