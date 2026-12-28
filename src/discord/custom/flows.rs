//! Abläufe: „Wenn das passiert, dann mach das.“

use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, Context, CreateAllowedMentions, CreateThread, GuildId, Member, Message, MessageType,
    RoleId, User, UserId, VoiceState,
};

use super::{
    command::{post, MAX_PAUSE},
    contains_word,
    message::{emojis, Draft, Values},
};
use crate::{
    discord::{
        settings::{length, Places},
        shorten,
    },
    journal,
    manager::Bot,
};

pub const MAX_FLOWS: usize = 25;
/// So lange löst eine Rolle, die ein Ablauf selbst geändert hat, keinen weiteren aus.
const OWN_CHANGE: u32 = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum When {
    #[default]
    Message,
    Join,
    Leave,
    Gained,
    Lost,
    Voice,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Only {
    #[default]
    All,
    /// Mit Bild oder Datei.
    Files,
    /// Ohne Bild oder Datei.
    Text,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Flow {
    pub name: String,
    pub when: When,
    /// Nur in diesem Kanal, sonst überall.
    pub channel: Option<ChannelId>,
    pub only: Only,
    /// Nur, wenn dieses Wort vorkommt.
    pub word: String,
    /// Die Rolle, auf die es ankommt.
    pub role: Option<RoleId>,

    #[serde(flatten)]
    pub draft: Draft,
    /// Fehlt: dort, wo die Nachricht stand.
    pub to: Option<ChannelId>,
    pub private: bool,
    pub give: Option<RoleId>,
    pub take: Option<RoleId>,
    pub emojis: String,
    /// Name des Threads unter der Nachricht, leer: keiner.
    pub thread: String,
    pub delete: bool,
    /// Sekunden, in denen der Ablauf für dasselbe Mitglied ruht.
    pub pause: u32,
    pub off: bool,
}

impl Flow {
    pub fn checked(mut self, places: &Places) -> Result<Self, String> {
        self.name = self.name.trim().to_owned();
        if self.name.is_empty() {
            return Err("Ein Ablauf braucht einen Namen.".into());
        }
        length(&self.name, 50)?;
        let name = self.name.clone();
        self.check(places)
            .map_err(|text| format!("Ablauf „{name}“: {text}"))
    }

    fn check(mut self, places: &Places) -> Result<Self, String> {
        self.word = self.word.trim().to_lowercase();
        self.thread = self.thread.trim().to_owned();
        length(&self.word, 100)?;
        length(&self.thread, 80)?;
        self.draft = self.draft.checked()?;
        let on_message = self.when == When::Message;
        match self.when {
            When::Voice => places.voice(self.channel)?,
            _ => places.channel(self.channel)?,
        }
        if matches!(self.when, When::Gained | When::Lost) {
            self.role.ok_or("Wähle die Rolle, auf die es ankommt.")?;
            places.role(self.role)?;
        }
        if !on_message && (self.delete || !self.emojis.trim().is_empty() || !self.thread.is_empty())
        {
            return Err("Reagieren, Threads und Löschen gehen nur bei Nachrichten.".into());
        }
        emojis(&self.emojis, 5)?;
        places.channel(self.to)?;
        places.assignable(self.give)?;
        places.assignable(self.take)?;
        let roles = self.give.is_some() || self.take.is_some();
        if self.when == When::Leave && (roles || self.private) {
            return Err("Wer gegangen ist, bekommt weder Rollen noch Nachrichten.".into());
        }
        if self.give.is_some() && self.give == self.take {
            return Err("Dieselbe Rolle geben und nehmen geht nicht.".into());
        }
        if self.pause > MAX_PAUSE {
            return Err("Die Pause darf höchstens einen Tag dauern.".into());
        }
        let writes = !self.draft.is_empty();
        if writes && !on_message && !self.private && self.to.is_none() {
            return Err("Wähle, in welchen Kanal die Nachricht geht.".into());
        }
        let acts = !self.emojis.trim().is_empty() || !self.thread.is_empty() || self.delete;
        if !writes && !roles && !acts {
            return Err("Es fehlt noch, was passieren soll.".into());
        }
        // Ohne Bedingung würde das jede Nachricht des ganzen Servers löschen.
        if self.delete && self.channel.is_none() && self.word.is_empty() {
            return Err("Zum Löschen braucht es einen Kanal oder ein Wort.".into());
        }
        Ok(self)
    }

    fn fits(&self, event: &Event) -> bool {
        if self.off || self.when != event.when {
            return false;
        }
        if self.channel.is_some() && self.channel != event.channel {
            return false;
        }
        if matches!(self.when, When::Gained | When::Lost) && self.role != event.role {
            return false;
        }
        let Some((text, files)) = event.content else {
            return true;
        };
        let kind = match self.only {
            Only::All => true,
            Only::Files => files,
            // Ohne „Message Content Intent“ ist beides leer. Dann lieber nichts tun.
            Only::Text => !files && !text.is_empty(),
        };
        kind && (self.word.is_empty() || contains_word(&text.to_lowercase(), &self.word))
    }
}

pub struct Event<'a> {
    when: When,
    user: UserId,
    name: &'a str,
    channel: Option<ChannelId>,
    role: Option<RoleId>,
    /// Text und ob eine Datei dabei ist, nur bei Nachrichten.
    content: Option<(&'a str, bool)>,
    message: Option<&'a Message>,
}

impl<'a> Event<'a> {
    fn new(when: When, user: UserId, name: &'a str) -> Self {
        Self {
            when,
            user,
            name,
            channel: None,
            role: None,
            content: None,
            message: None,
        }
    }
}

pub async fn on_message(ctx: &Context, bot: &Bot, guild: GuildId, m: &Message) {
    if !matches!(m.kind, MessageType::Regular | MessageType::InlineReply) {
        return;
    }
    let event = Event {
        channel: Some(m.channel_id),
        content: Some((&m.content, !m.attachments.is_empty())),
        message: Some(m),
        ..Event::new(When::Message, m.author.id, m.author.display_name())
    };
    run(ctx, bot, guild, event).await;
}

pub async fn on_join(ctx: &Context, bot: &Bot, member: &Member) {
    if !member.user.bot {
        let event = Event::new(When::Join, member.user.id, member.display_name());
        run(ctx, bot, member.guild_id, event).await;
    }
}

pub async fn on_leave(ctx: &Context, bot: &Bot, guild: GuildId, user: &User) {
    if !user.bot {
        let event = Event::new(When::Leave, user.id, user.display_name());
        run(ctx, bot, guild, event).await;
    }
}

/// Ohne den alten Stand im Cache ist nicht zu sagen, was sich geändert hat.
pub async fn on_roles(ctx: &Context, bot: &Bot, old: Option<&Member>, new: &Member) {
    let Some(old) = old.filter(|_| !new.user.bot) else {
        return;
    };
    let gained = new.roles.iter().filter(|r| !old.roles.contains(r));
    let lost = old.roles.iter().filter(|r| !new.roles.contains(r));
    let gained = gained.map(|r| (When::Gained, *r));
    for (when, role) in gained.chain(lost.map(|r| (When::Lost, *r))) {
        let store = bot.store();
        let own = store
            .pauses
            .is_running(new.guild_id, Some(new.user.id), format!("role:{role}"));
        if own {
            continue;
        }
        let event = Event {
            role: Some(role),
            ..Event::new(when, new.user.id, new.display_name())
        };
        run(ctx, bot, new.guild_id, event).await;
    }
}

pub async fn on_voice(ctx: &Context, bot: &Bot, old: Option<&VoiceState>, new: &VoiceState) {
    let (Some(guild), Some(member), Some(channel)) = (new.guild_id, &new.member, new.channel_id)
    else {
        return;
    };
    if member.user.bot || old.and_then(|o| o.channel_id) == Some(channel) {
        return;
    }
    let event = Event {
        channel: Some(channel),
        ..Event::new(When::Voice, member.user.id, member.display_name())
    };
    run(ctx, bot, guild, event).await;
}

async fn run(ctx: &Context, bot: &Bot, guild: GuildId, event: Event<'_>) {
    let store = bot.store();
    let fitting: Vec<Flow> = store.custom.read(guild, |c| {
        let all = c.flows.iter().filter(|f| f.fits(&event));
        all.cloned().collect()
    });
    for flow in fitting {
        let pause = format!("flow:{}", flow.name);
        let waits = store
            .pauses
            .wait(guild, Some(event.user), pause, flow.pause);
        let began = std::time::Instant::now();
        if waits.is_none() {
            act(ctx, bot, guild, &event, &flow).await;
        }
        if journal::is_detailed() {
            let what = if waits.is_some() {
                "macht Pause"
            } else {
                "ausgeführt"
            };
            let text = format!("Ablauf „{}“ {what}", flow.name);
            journal::detail("custom", &text, began.elapsed());
        }
    }
}

async fn act(ctx: &Context, bot: &Bot, guild: GuildId, event: &Event<'_>, flow: &Flow) {
    let tell = |what: &str, done: serenity::Result<()>| {
        journal::tell("custom", &format!("Ablauf „{}“, {what}", flow.name), done)
    };
    let values = Values {
        channel: event.channel,
        input: event.content.map_or("", |(text, _)| text).to_owned(),
        ..Values::new(ctx, guild, event.user, event.name)
    };
    if let Some(m) = event.message {
        for emoji in emojis(&flow.emojis, 5).unwrap_or_default() {
            tell("reagieren", m.react(ctx, emoji).await.map(drop));
        }
        if !flow.thread.is_empty() {
            let name = shorten(&values.fill(&flow.thread), 100);
            let thread = CreateThread::new(name);
            let made = m.channel_id.create_thread_from_message(ctx, m.id, thread);
            tell("Thread öffnen", made.await.map(drop));
        }
    }
    let changes = [(flow.give, true), (flow.take, false)];
    for (role, give) in changes.into_iter().filter_map(|(r, give)| Some((r?, give))) {
        // Sonst könnten zwei Abläufe sich endlos gegenseitig auslösen.
        let own = format!("role:{role}");
        bot.store()
            .pauses
            .wait(guild, Some(event.user), own, OWN_CHANGE);
        let reason = Some("Ablauf");
        let done = match give {
            true => {
                ctx.http
                    .add_member_role(guild, event.user, role, reason)
                    .await
            }
            false => {
                ctx.http
                    .remove_member_role(guild, event.user, role, reason)
                    .await
            }
        };
        tell(if give { "Rolle geben" } else { "Rolle nehmen" }, done);
    }
    if !flow.draft.is_empty() {
        let built = flow.draft.build(&values);
        let mentions = CreateAllowedMentions::new().users([event.user]);
        let channel = match flow.private {
            true => event.user.create_dm_channel(ctx).await.map(|c| Some(c.id)),
            false => Ok(flow.to.or(event.channel)),
        };
        let done = match channel {
            Ok(Some(channel)) => post(ctx, channel, built, mentions).await,
            Ok(None) => Ok(()),
            Err(e) => Err(e),
        };
        tell("Nachricht senden", done);
    }
    if let Some(m) = event.message.filter(|_| flow.delete) {
        tell("Nachricht löschen", m.delete(ctx).await);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(f: impl FnOnce(&mut Flow)) -> Flow {
        let mut flow = Flow {
            name: "Test".into(),
            ..Flow::default()
        };
        f(&mut flow);
        flow
    }

    #[test]
    fn flows_need_a_goal_and_a_place() {
        let places = Places::for_test();
        let ok = |f: Flow| f.checked(&places).is_ok();
        let (text, role) = (Some(ChannelId::new(1)), Some(RoleId::new(10)));
        assert!(ok(flow(|f| f.emojis = "👍".into())));
        assert!(ok(flow(|f| {
            f.when = When::Gained;
            f.role = Some(RoleId::new(11));
            f.draft.text = "Danke {user}".into();
            f.to = text;
        })));
        assert!(ok(flow(|f| {
            f.when = When::Voice;
            f.channel = Some(ChannelId::new(4));
            f.give = role;
        })));
        for bad in [
            flow(|_| {}),
            flow(|f| f.name = " ".into()),
            flow(|f| f.emojis = "hallo".into()),
            // Löschen auf dem ganzen Server
            flow(|f| f.delete = true),
            flow(|f| {
                f.when = When::Join;
                f.draft.text = "Hallo".into();
            }),
            flow(|f| {
                f.when = When::Join;
                f.emojis = "👍".into();
            }),
            flow(|f| {
                f.when = When::Gained;
                f.give = role;
            }),
            flow(|f| {
                f.when = When::Leave;
                f.take = role;
            }),
            flow(|f| {
                f.give = role;
                f.take = role;
            }),
            // Diese Rolle kann der Bot nicht vergeben.
            flow(|f| f.give = Some(RoleId::new(11))),
            flow(|f| {
                f.when = When::Voice;
                f.channel = text;
                f.give = role;
            }),
        ] {
            assert!(!ok(bad.clone()), "{bad:?}");
        }
    }

    #[test]
    fn flows_fire_only_for_their_event() {
        let here = Some(ChannelId::new(1));
        let event = |text: &'static str, files| Event {
            channel: here,
            content: Some((text, files)),
            ..Event::new(When::Message, UserId::new(1), "A")
        };
        let pictures = flow(|f| {
            f.channel = here;
            f.only = Only::Text;
        });
        assert!(pictures.fits(&event("nur Text", false)));
        assert!(!pictures.fits(&event("Bild", true)));
        assert!(!pictures.fits(&event("", false)));
        let word = flow(|f| f.word = "hilfe".into());
        assert!(word.fits(&event("Hilfe!", false)) && !word.fits(&event("hilfestellung", false)));
        let elsewhere = flow(|f| f.channel = Some(ChannelId::new(2)));
        assert!(!elsewhere.fits(&event("x", false)));
        assert!(!flow(|f| f.off = true).fits(&event("x", false)));
        let role = flow(|f| {
            f.when = When::Gained;
            f.role = Some(RoleId::new(5));
        });
        let gained = |id| Event {
            role: Some(RoleId::new(id)),
            ..Event::new(When::Gained, UserId::new(1), "A")
        };
        assert!(role.fits(&gained(5)) && !role.fits(&gained(6)));
        assert!(!role.fits(&event("x", false)));
    }
}
