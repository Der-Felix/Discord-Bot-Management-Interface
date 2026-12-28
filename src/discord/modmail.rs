//! Modmail: Wer dem Bot privat schreibt, landet in einem Thread beim Team.

use crate::discord::{speak, tr};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serenity::all::{
    AutoArchiveDuration, ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context,
    CreateAllowedMentions, CreateCommand, CreateEmbedAuthor, CreateMessage, CreateThread,
    EditThread, GuildId, HttpError, Message, Permissions, ReactionType, RoleId, User, UserId,
};

use super::{
    describe, finish,
    kit::{self, allowed, button, embed, plain, rows, text, user, user_arg, Guilds},
    privacy::Personal,
    reply,
    settings::{length, Places},
    shorten, slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::{lock, Bot};

const MAX_OPEN: usize = 200;
/// So viele Nachrichten je Mitglied und Minute gehen durch.
const MAX_RATE: usize = 10;
/// Bei mehr Servern fragt der Bot Discord nicht einzeln, ob das Mitglied dort ist.
const MAX_LOOKUPS: usize = 20;
/// So lange merkt sich der Bot, an welchen Server jemand schreibt.
const CHOSEN: Duration = Duration::from_secs(6 * 3600);
/// Damit beginnt eine Nachricht, die nur das Team sehen soll.
const NOTE: &str = "//";
const YES: char = '✅';

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Modmail {
    /// Hier entstehen die Threads. Ohne Kanal ist Modmail aus.
    channel: Option<ChannelId>,
    /// Nur diese Rolle antwortet. Ohne sie alle, die in den Kanal schreiben dürfen.
    team: Option<RoleId>,
    greeting: String,
    open: BTreeMap<ChannelId, UserId>,
    blocked: BTreeSet<UserId>,
}

pub type Data = Guilds<Modmail>;

impl Personal for Modmail {
    fn about(&self, user: UserId) -> Vec<String> {
        let mut all = vec![];
        if self.open.values().any(|u| *u == user) {
            all.push(say!(
                "Offenes Gespräch mit dem Team" | "Open conversation with the team"
            ));
        }
        if self.blocked.contains(&user) {
            all.push(say!(
                "Für private Nachrichten an das Team gesperrt"
                    | "Blocked from private messages to the team"
            ));
        }
        all
    }

    fn forget(&mut self, user: UserId, all: bool) {
        if all {
            self.open.retain(|_, u| *u != user);
            self.blocked.remove(&user);
        }
    }

    fn people(&self) -> Vec<UserId> {
        self.open.values().chain(&self.blocked).copied().collect()
    }
}

/// Eine private Nachricht, bis feststeht, an welchen Server sie geht.
struct Letter {
    user: User,
    text: String,
    files: Vec<String>,
}

/// Flüchtiges je Mitglied.
#[derive(Default)]
pub struct Desk(Mutex<HashMap<UserId, Visitor>>);

#[derive(Default)]
struct Visitor {
    recent: VecDeque<Instant>,
    chosen: Option<(GuildId, Instant)>,
    waiting: Option<Letter>,
}

impl Desk {
    fn with<T>(&self, user: UserId, f: impl FnOnce(&mut Visitor) -> T) -> T {
        let mut all = lock(&self.0);
        if all.len() > 5000 {
            all.retain(|_, v| v.recent.back().is_some_and(|t| t.elapsed() < CHOSEN));
        }
        f(all.entry(user).or_default())
    }

    /// `None`: zu schnell. Sonst, ob es die erste zu schnelle Nachricht war.
    fn allow(&self, user: UserId, now: Instant) -> Result<(), bool> {
        self.with(user, |v| {
            let minute = Duration::from_secs(60);
            while v.recent.front().is_some_and(|t| now - *t >= minute) {
                v.recent.pop_front();
            }
            if v.recent.len() > MAX_RATE {
                return Err(false);
            }
            v.recent.push_back(now);
            match v.recent.len() > MAX_RATE {
                true => Err(true),
                false => Ok(()),
            }
        })
    }
}

impl Modmail {
    fn thread(&self, user: UserId) -> Option<ChannelId> {
        let found = self.open.iter().find(|(_, u)| **u == user);
        found.map(|(thread, _)| *thread)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    channel: Option<ChannelId>,
    team: Option<RoleId>,
    greeting: String,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let own = store.modmail.get(guild);
    Form {
        channel: own.channel,
        team: own.team,
        greeting: own.greeting,
    }
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    places.channel(form.channel)?;
    places.role(form.team)?;
    length(form.greeting.trim(), 1000)?;
    store.modmail.with(guild, |own| {
        own.channel = form.channel;
        own.team = form.team;
        own.greeting = form.greeting.trim().into();
    });
    Ok(())
}

pub fn definition() -> CreateCommand {
    slash("modmail", "Private Nachrichten an das Team")
        .default_member_permissions(Permissions::MODERATE_MEMBERS)
        .add_option(
            subcommand("reply", "Antwortet dem Mitglied in diesem Thread").add_sub_option(text(
                "text",
                "Deine Antwort",
                1900,
            )),
        )
        .add_option(subcommand("close", "Beendet das Gespräch in diesem Thread"))
        .add_option(
            subcommand("block", "Nimmt von jemandem keine Nachrichten mehr an")
                .add_sub_option(user("Wen")),
        )
        .add_option(
            subcommand("unblock", "Nimmt wieder Nachrichten an").add_sub_option(user("Von wem")),
        )
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let own = store.modmail.get(guild);
    let roles = cmd.member.as_ref().map(|m| m.roles.as_slice());
    let in_team = own
        .team
        .is_some_and(|t| roles.is_some_and(|r| r.contains(&t)));
    if !in_team && !allowed(cmd, Permissions::MODERATE_MEMBERS) {
        let text = tr("Dafür brauchst du „Mitglieder moderieren“ oder die Rolle des Teams.");
        return reply(ctx, cmd, text, true).await;
    }
    let (sub, options) = sub_args(cmd.data.options());
    if let Some(user) = user_arg(&options, "mitglied") {
        let block = sub == "block";
        store.modmail.with(guild, |own| match block {
            true => drop(own.blocked.insert(user.id)),
            false => drop(own.blocked.remove(&user.id)),
        });
        let text = match block {
            true => tr("Von diesem Mitglied kommen keine Nachrichten mehr an."),
            false => tr("Dieses Mitglied kann wieder schreiben."),
        };
        return reply(ctx, cmd, text, true).await;
    }
    let Some(user) = own.open.get(&cmd.channel_id).copied() else {
        return reply(
            ctx,
            cmd,
            tr("Das geht nur im Thread eines Gesprächs."),
            true,
        )
        .await;
    };
    if sub == "reply" {
        cmd.defer(ctx).await?;
        let answer = str_arg(&options, "text");
        let text = match write(ctx, guild, user, answer, &[]).await {
            Ok(()) => say!("**An das Mitglied:** {answer}" | "**To the member:** {answer}"),
            Err(text) => text,
        };
        return finish(ctx, cmd, shorten(&text, 2000)).await;
    }
    // Vor dem ersten `await`, damit ein zweiter Klick nichts doppelt schließt.
    store
        .modmail
        .with(guild, |own| own.open.remove(&cmd.channel_id));
    reply(ctx, cmd, tr("🔒 Gespräch beendet."), false).await?;
    let text = say!(
        "Das Team von **{}** hat das Gespräch beendet. Schreib mir einfach wieder, wenn noch etwas ist." | "The team of **{}** has ended the conversation. Just write to me again if there's anything else.",
        server(ctx, guild)
    );
    crate::journal::tell(
        "modmail",
        "Abschied an das Mitglied",
        user.direct_message(ctx, kit::message(text)).await,
    );
    let edit = EditThread::new().archived(true).locked(true);
    crate::journal::tell(
        "modmail",
        "Gespräch schließen",
        cmd.channel_id.edit_thread(ctx, edit).await,
    );
    Ok(())
}

fn server(ctx: &Context, guild: GuildId) -> String {
    let name = ctx.cache.guild(guild).map(|g| g.name.clone());
    plain(&name.unwrap_or_else(|| tr("Server").into()), 100)
}

/// Sendet eine Antwort des Teams an das Mitglied.
async fn write(
    ctx: &Context,
    guild: GuildId,
    user: UserId,
    text: &str,
    files: &[String],
) -> Result<(), String> {
    let mut body = say!(
        "**Team {}:** {text}" | "**Team {}:** {text}",
        server(ctx, guild)
    );
    for file in files {
        body.push_str(&format!("\n{file}"));
    }
    let sent = user.direct_message(ctx, kit::message(body)).await;
    sent.map(drop).map_err(|e| {
        say!(
            "Das Mitglied nimmt keine Direktnachrichten an. {}"
                | "The member doesn't accept direct messages. {}",
            describe(&e)
        )
    })
}

fn files(m: &Message) -> Vec<String> {
    let all = m.attachments.iter().take(10);
    all.map(|a| a.url.clone()).collect()
}

/// Eine Nachricht auf dem Server. Im Thread eines Gesprächs geht sie an das Mitglied.
pub async fn on_message(ctx: &Context, bot: &Bot, guild: GuildId, m: &Message) {
    let store = bot.store();
    let own = store.modmail.get(guild);
    let Some(user) = own.open.get(&m.channel_id).copied() else {
        return;
    };
    let roles = m.member.as_ref().map(|m| m.roles.as_slice());
    let in_team = own
        .team
        .is_none_or(|t| roles.is_some_and(|r| r.contains(&t)));
    if !in_team || m.content.starts_with(NOTE) {
        return;
    }
    let files = files(m);
    let done = match m.content.trim() {
        // Ohne den „Message Content Intent“ kommt der Text nicht an.
        "" if files.is_empty() => Err(tr("Ich kann den Text nicht lesen, weil der „Message Content Intent“ fehlt. Nimm `/modmail reply`.").into()),
        text => write(ctx, guild, user, text, &files).await,
    };
    match done {
        Ok(()) => drop(m.react(ctx, ReactionType::Unicode(YES.into())).await),
        Err(text) => {
            let answer = kit::message(text).reference_message(m);
            crate::journal::tell(
                "modmail",
                "Antwort im Gespräch",
                m.channel_id.send_message(ctx, answer).await,
            );
        }
    }
}

/// Server mit Modmail, auf denen dieses Mitglied ist.
async fn shared(ctx: &Context, store: &Store, user: UserId) -> Vec<GuildId> {
    let all = store.modmail.ids().into_iter();
    let all =
        all.filter(|g| store.modmail.get(*g).channel.is_some() && ctx.cache.guild(*g).is_some());
    let mut found = vec![];
    let mut lookups = 0;
    for guild in all {
        let known = ctx
            .cache
            .guild(guild)
            .is_some_and(|g| g.members.contains_key(&user));
        if !known {
            lookups += 1;
            if lookups > MAX_LOOKUPS || ctx.http.get_member(guild, user).await.is_err() {
                continue;
            }
        }
        found.push(guild);
        // Mehr Schaltflächen passen nicht in eine Nachricht.
        if found.len() == 25 {
            break;
        }
    }
    found
}

/// Eine private Nachricht an den Bot.
pub async fn on_direct(ctx: &Context, bot: &Bot, m: &Message) {
    let store = bot.store();
    let user = m.author.id;
    let say = |text: String| async move {
        crate::journal::tell(
            "modmail",
            "Antwort an das Mitglied",
            m.channel_id.send_message(ctx, kit::message(text)).await,
        );
    };
    match store.desk.allow(user, Instant::now()) {
        Ok(()) => {}
        Err(true) => return say(tr("Das war zu schnell. Warte eine Minute.").into()).await,
        Err(false) => return,
    }
    let letter = Letter {
        user: m.author.clone(),
        text: m.content.clone(),
        files: files(m),
    };
    if letter.text.trim().is_empty() && letter.files.is_empty() {
        return;
    }
    let chosen = store.desk.with(user, |v| {
        v.chosen
            .filter(|(_, at)| at.elapsed() < CHOSEN)
            .map(|(guild, _)| guild)
    });
    let shared = shared(ctx, &store, user).await;
    let target = match shared.as_slice() {
        [] => {
            let text = tr("Auf unseren gemeinsamen Servern nimmt gerade kein Team Nachrichten an.");
            return say(text.into()).await;
        }
        [only] => Some(*only),
        all => chosen.filter(|c| all.contains(c)),
    };
    if let Some(guild) = target {
        let text = speak(&store, Some(guild), deliver(ctx, bot, guild, letter)).await;
        return match text {
            Ok(None) => drop(m.react(ctx, ReactionType::Unicode(YES.into())).await),
            Ok(Some(text)) | Err(text) => say(text).await,
        };
    }
    store.desk.with(user, |v| v.waiting = Some(letter));
    let all = shared.iter().map(|g| {
        let id = format!("modmail:to:{g}");
        button(id, server(ctx, *g), ButtonStyle::Secondary)
    });
    let message =
        kit::message(tr("An welches Team geht deine Nachricht?")).components(rows(all.collect()));
    crate::journal::tell(
        "modmail",
        "Frage nach dem Server",
        m.channel_id.send_message(ctx, message).await,
    );
}

/// Die Wahl des Servers in der Direktnachricht.
pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let store = bot.store();
    let user = c.user.id;
    let picked = c.data.custom_id.strip_prefix("modmail:to:");
    let picked = picked
        .and_then(|g| g.parse().ok())
        .filter(|g: &u64| *g != 0);
    let picked = picked.map(GuildId::new);
    c.defer(ctx).await?;
    let known = shared(ctx, &store, user).await;
    let text = match picked.filter(|g| known.contains(g)) {
        None => tr("Dieses Team nimmt gerade keine Nachrichten an.").into(),
        Some(guild) => {
            let answer = async {
                let letter = store.desk.with(user, |v| {
                    v.chosen = Some((guild, Instant::now()));
                    v.waiting.take()
                });
                match letter {
                    None => say!(
                        "Du schreibst jetzt an **{}**." | "You're now writing to **{}**.",
                        server(ctx, guild)
                    ),
                    Some(letter) => match deliver(ctx, bot, guild, letter).await {
                        Ok(None) => say!(
                            "✅ Gesendet an **{}**." | "✅ Sent to **{}**.",
                            server(ctx, guild)
                        ),
                        Ok(Some(text)) | Err(text) => text,
                    },
                }
            };
            speak(&store, Some(guild), answer).await
        }
    };
    let edit = serenity::all::EditInteractionResponse::new()
        .content(text)
        .components(vec![]);
    c.edit_response(ctx, edit).await.map(drop)
}

/// Bringt eine Nachricht in den Thread. `Some`: Antwort auf die erste Nachricht.
async fn deliver(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    letter: Letter,
) -> Result<Option<String>, String> {
    let store = bot.store();
    let own = store.modmail.get(guild);
    let user = &letter.user;
    let closed = tr("Dieses Team nimmt gerade keine Nachrichten an.");
    let channel = own.channel.ok_or(closed)?;
    if own.blocked.contains(&user.id) {
        return Err(closed.into());
    }
    if let Some(thread) = own.thread(user.id) {
        match thread.send_message(ctx, post(&letter)).await {
            Ok(_) => return Ok(None),
            // Den Thread hat jemand gelöscht, dann beginnt ein neuer.
            Err(e) if is_gone(&e) => {
                store.modmail.with(guild, |own| own.open.remove(&thread));
            }
            Err(e) => return Err(refused(bot, &e)),
        }
    }
    if store.modmail.get(guild).open.len() >= MAX_OPEN {
        return Err(tr("Das Team hat gerade sehr viele Gespräche. Versuche es später.").into());
    }
    let ping = own.team.map_or(String::new(), |r| format!("<@&{r}> "));
    let start = CreateMessage::new()
        .content(say!(
            "{ping}📬 <@{}> hat dem Team geschrieben." | "{ping}📬 <@{}> has written to the team.",
            user.id
        ))
        .allowed_mentions(CreateAllowedMentions::new().roles(own.team));
    let start = channel.send_message(ctx, start).await;
    let start = start.map_err(|e| refused(bot, &e))?;
    let name = plain(&user.tag(), 90);
    let new = CreateThread::new(name).auto_archive_duration(AutoArchiveDuration::OneWeek);
    let thread = channel.create_thread_from_message(ctx, start.id, new).await;
    let thread = thread.map_err(|e| refused(bot, &e))?.id;
    store
        .modmail
        .with(guild, |own| own.open.insert(thread, user.id));
    let help = tr("Was hier geschrieben wird, geht an das Mitglied. Beginnt eine Nachricht mit `//`, bleibt sie im Team. `/modmail close` beendet das Gespräch.");
    crate::journal::tell(
        "modmail",
        "Hinweis im Gespräch",
        thread.send_message(ctx, kit::message(help)).await,
    );
    let sent = thread.send_message(ctx, post(&letter)).await;
    sent.map_err(|e| refused(bot, &e))?;
    Ok(Some(match own.greeting.is_empty() {
        true => say!(
            "✅ Deine Nachricht ist beim Team von **{}**. Die Antwort kommt hier an."
                | "✅ The team of **{}** has your message. Their answer will arrive here.",
            server(ctx, guild)
        ),
        false => own.greeting,
    }))
}

/// Eine Nachricht des Mitglieds, wie sie im Thread steht.
fn post(letter: &Letter) -> CreateMessage {
    let mut body = letter.text.clone();
    for file in &letter.files {
        body.push_str(&format!("\n{file}"));
    }
    let author = CreateEmbedAuthor::new(plain(&letter.user.tag(), 100));
    let card = embed("", body).author(author.icon_url(letter.user.face()));
    kit::message("").embed(card)
}

fn is_gone(e: &serenity::Error) -> bool {
    match e {
        serenity::Error::Http(HttpError::UnsuccessfulRequest(r)) => r.status_code == 404,
        _ => false,
    }
}

/// Das Mitglied erfährt nicht, woran es liegt. Das Team sieht es im Protokoll.
fn refused(bot: &Bot, e: &serenity::Error) -> String {
    tracing::warn!(bot = %bot.id, "Modmail: {}", describe(e));
    tr("Deine Nachricht ließ sich nicht zustellen. Versuche es später noch einmal.").into()
}

/// Ein gelöschter Thread beendet das Gespräch.
pub fn on_channel_delete(bot: &Bot, guild: GuildId, channel: ChannelId) {
    let store = bot.store();
    if store.modmail.get(guild).open.contains_key(&channel) {
        store.modmail.with(guild, |own| own.open.remove(&channel));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_floods_the_team() {
        let desk = Desk::default();
        let user = UserId::new(1);
        let start = Instant::now();
        for _ in 0..MAX_RATE {
            assert_eq!(desk.allow(user, start), Ok(()));
        }
        assert_eq!(desk.allow(user, start), Err(true), "einmal Bescheid sagen");
        assert_eq!(desk.allow(user, start), Err(false));
        assert_eq!(desk.allow(UserId::new(2), start), Ok(()));
        let later = start + Duration::from_secs(60);
        assert_eq!(desk.allow(user, later), Ok(()));
    }

    #[test]
    fn a_member_keeps_its_thread() {
        let mut own = Modmail::default();
        own.open.insert(ChannelId::new(5), UserId::new(1));
        assert_eq!(own.thread(UserId::new(1)), Some(ChannelId::new(5)));
        assert_eq!(own.thread(UserId::new(2)), None);
    }

    #[test]
    fn long_messages_with_files_fit() {
        let letter = Letter {
            user: User::default(),
            text: "a".repeat(4000),
            files: vec!["https://cdn.example/x.png".into(); 10],
        };
        let post = serde_json::to_value(post(&letter)).unwrap();
        let text = post["embeds"][0]["description"].as_str().unwrap();
        assert!(text.chars().count() <= 4096);
        assert_eq!(post["allowed_mentions"]["parse"], serde_json::json!([]));
    }
}
