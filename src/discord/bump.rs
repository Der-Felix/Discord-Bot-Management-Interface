//! Bump-Erinnerung: erkennt einen Bump bei DISBOARD, dankt und erinnert nach zwei Stunden.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, CommandInteraction, CommandOptionType, Context, CreateAllowedMentions,
    CreateCommand, CreateCommandOption, Embed, GuildId, HttpError, Message, MessageId,
    MessageInteractionMetadata, MessageUpdateEvent, Permissions, RoleId, UserId,
};

use super::{
    kit::{self, allowed, bool_arg, embed, now, ranking, role, role_arg, Guilds},
    manage::group,
    option,
    privacy::Personal,
    reply,
    settings::Places,
    slash, sub_args, subcommand, tr, Store,
};
use crate::{journal, manager::Bot};

const DISBOARD: UserId = UserId::new(302_050_872_383_242_240);
const WAIT: u64 = 2 * 3600;
/// So lange nach der fälligen Zeit lohnt sich die Erinnerung noch, etwa nach einem Ausfall.
const LATE: u64 = 12 * 3600;
const MAX_PEOPLE: usize = 10_000;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Bump {
    on: bool,
    /// Wird erinnert. Ohne Rolle kommt die Erinnerung ohne Erwähnung.
    role: Option<RoleId>,
    /// Hier erscheint die Erinnerung, sonst dort, wo gebumpt wurde.
    channel: Option<ChannelId>,
    thanks: bool,
    counts: HashMap<UserId, u64>,
    due: Option<(ChannelId, u64)>,
    /// Letzte gezählte Nachricht. Discord meldet sie oft zweimal.
    last: Option<MessageId>,
}

impl Default for Bump {
    fn default() -> Self {
        Self {
            on: false,
            role: None,
            channel: None,
            thanks: true,
            counts: HashMap::new(),
            due: None,
            last: None,
        }
    }
}

pub type Data = Guilds<Bump>;

#[derive(Serialize, Deserialize)]
pub struct Form {
    on: bool,
    role: Option<RoleId>,
    channel: Option<ChannelId>,
    thanks: bool,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    store.bump.read(guild, |b| Form {
        on: b.on,
        role: b.role,
        channel: b.channel,
        thanks: b.thanks,
    })
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    places.channel(form.channel)?;
    places.role(form.role)?;
    store.bump.with(guild, |b| {
        b.on = form.on;
        b.role = form.role;
        b.channel = form.channel;
        b.thanks = form.thanks;
        if !b.on {
            b.due = None;
        }
    });
    Ok(())
}

impl Personal for Bump {
    fn about(&self, user: UserId) -> Vec<String> {
        let own = self.counts.get(&user).into_iter();
        own.map(|n| say!("Bumps bei DISBOARD: {n}" | "Bumps on DISBOARD: {n}"))
            .collect()
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.counts.remove(&user);
    }

    fn people(&self) -> Vec<UserId> {
        self.counts.keys().copied().collect()
    }
}

impl Bump {
    /// Zählt einen Bump und plant die Erinnerung. `None`: schon gezählt oder abgeschaltet.
    fn count(
        &mut self,
        message: MessageId,
        user: Option<UserId>,
        channel: ChannelId,
        now: u64,
    ) -> Option<u64> {
        if !self.on || self.last == Some(message) {
            return None;
        }
        self.last = Some(message);
        self.due = Some((self.channel.unwrap_or(channel), now + WAIT));
        let Some(user) = user else {
            return Some(0);
        };
        if self.counts.len() >= MAX_PEOPLE && !self.counts.contains_key(&user) {
            return Some(0);
        }
        let own = self.counts.entry(user).or_default();
        *own += 1;
        Some(*own)
    }

    /// Nimmt eine fällige Erinnerung heraus. Zu alte verfallen.
    fn take_due(&mut self, now: u64) -> Option<ChannelId> {
        let (channel, at) = self.due.filter(|(_, at)| *at <= now)?;
        self.due = None;
        (at + LATE > now).then_some(channel)
    }
}

/// DISBOARD antwortet mit einem festen Bild. Der Text wechselt mit der Sprache des Servers.
fn is_success(image: Option<&str>, text: &str) -> bool {
    const DONE: [&str; 5] = [
        "bump done",
        "bump erfolgreich",
        "bump effectu",
        "bump realizado",
        "bump gedaan",
    ];
    let text = text.to_lowercase();
    image.is_some_and(|url| url.contains("bot-command-image-bump"))
        || DONE.iter().any(|done| text.contains(done))
}

fn any_success(embeds: &[Embed]) -> bool {
    embeds.iter().any(|e| {
        let image = e.image.as_ref().map(|i| i.url.as_str());
        is_success(image, e.description.as_deref().unwrap_or_default())
    })
}

fn caller(from: Option<&MessageInteractionMetadata>) -> Option<UserId> {
    match from {
        Some(MessageInteractionMetadata::Command(c)) => Some(c.user.id),
        _ => None,
    }
}

pub async fn on_message(ctx: &Context, bot: &Bot, guild: GuildId, m: &Message) {
    if m.author.id == DISBOARD && any_success(&m.embeds) {
        let user = caller(m.interaction_metadata.as_deref());
        bumped(ctx, bot, guild, (m.channel_id, m.id), user).await;
    }
}

/// DISBOARD antwortet zuerst mit „denkt nach“ und trägt das Ergebnis später ein.
pub async fn on_update(ctx: &Context, bot: &Bot, event: &MessageUpdateEvent) {
    let (Some(guild), Some(author)) = (event.guild_id, event.author.as_ref()) else {
        return;
    };
    if author.id == DISBOARD && event.embeds.as_deref().is_some_and(any_success) {
        let from = event
            .interaction_metadata
            .as_ref()
            .and_then(|m| m.as_deref());
        bumped(ctx, bot, guild, (event.channel_id, event.id), caller(from)).await;
    }
}

async fn bumped(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    (channel, message): (ChannelId, MessageId),
    user: Option<UserId>,
) {
    let store = bot.store();
    let at = now();
    let count = store
        .bump
        .with(guild, |b| b.count(message, user, channel, at));
    let Some(count) = count else {
        return;
    };
    if !store.bump.read(guild, |b| b.thanks) {
        return;
    }
    let next = at + WAIT;
    let text = match user {
        Some(user) if count > 0 => say!(
            "Danke fürs Bumpen, <@{user}>! Das war dein {count}. Bump. Der nächste geht <t:{next}:R>."
                | "Thanks for bumping, <@{user}>! That makes {count} so far. The next one is possible <t:{next}:R>."
        ),
        _ => say!(
            "Danke fürs Bumpen! Der nächste geht <t:{next}:R>."
                | "Thanks for bumping! The next one is possible <t:{next}:R>."
        ),
    };
    let done = channel.send_message(ctx, kit::message(text)).await;
    journal::tell("bump", "Dank fürs Bumpen", done);
}

pub async fn on_minute(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    for guild in store.bump.ids() {
        let now = now();
        if !store
            .bump
            .read(guild, |b| b.due.is_some_and(|d| d.1 <= now))
        {
            continue;
        }
        let (old, role) = store.bump.read(guild, |b| (b.due, b.role));
        let Some(channel) = store.bump.with(guild, |b| b.take_due(now)) else {
            continue;
        };
        let message = super::within(&store, guild, || {
            let ping = role.map_or(String::new(), |r| format!("<@&{r}> "));
            let text = say!(
                "{ping}⏰ Der Server kann wieder gebumpt werden: `/bump`"
                    | "{ping}⏰ The server can be bumped again: `/bump`"
            );
            kit::message(text).allowed_mentions(CreateAllowedMentions::new().roles(role))
        });
        let done = channel.send_message(ctx, message).await;
        // Bei einem Ausfall des Netzes später noch einmal, bei einer Absage nicht.
        if let Err(e) = &done {
            let refused = matches!(e, serenity::Error::Http(HttpError::UnsuccessfulRequest(r))
                if r.status_code.is_client_error());
            if !refused {
                store.bump.with(guild, |b| b.due = b.due.or(old));
            }
        }
        journal::tell("bump", "Erinnerung ans Bumpen", done);
    }
}

pub fn on_channel_delete(bot: &Bot, guild: GuildId, channel: ChannelId) {
    let store = bot.store();
    if store.bump.read(guild, |b| b.channel == Some(channel)) {
        store.bump.with(guild, |b| b.channel = None);
    }
}

pub fn definition() -> CreateCommand {
    slash(
        "bumps",
        "Wer am meisten gebumpt hat und wann es wieder geht",
    )
}

pub fn manage() -> Vec<CreateCommandOption> {
    vec![group("bumps", "Bump-Erinnerung")
        .add_sub_option(
            subcommand("setup", "Erinnert zwei Stunden nach jedem Bump")
                .add_sub_option(role("Wird erinnert").required(false))
                .add_sub_option(
                    kit::channel("Hier erscheint die Erinnerung, sonst am Ort des Bumps")
                        .required(false),
                )
                .add_sub_option(
                    option(
                        CommandOptionType::Boolean,
                        "danke",
                        "Bedankt sich nach dem Bump",
                    )
                    .required(false),
                ),
        )
        .add_sub_option(subcommand("off", "Erinnert nicht mehr"))]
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
        let b = store.bump.get(guild);
        let next = match b.due {
            Some((_, at)) => say!("Nächster Bump: <t:{at}:R>" | "Next bump: <t:{at}:R>"),
            None if b.on => tr("Der Server kann gebumpt werden: `/bump`").into(),
            None => tr("Die Erinnerung ist abgeschaltet.").into(),
        };
        let list = ranking(b.counts.into_iter().collect(), "Bumps");
        let shown = embed(tr("🚀 Fleißigste Bumper"), format!("{list}\n\n{next}"));
        return kit::show(ctx, cmd, shown, false).await;
    }
    if !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
    }
    let text = if sub == "setup" {
        store.bump.with(guild, |b| {
            b.on = true;
            b.role = role_arg(&options, "rolle")
                .map(|r| r.id)
                .filter(|r| r.get() != guild.get());
            b.channel = kit::channel_arg(&options, "kanal").map(|c| c.id);
            b.thanks = bool_arg(&options, "danke").unwrap_or(true);
        });
        tr("✅ Zwei Stunden nach jedem Bump erinnere ich an den nächsten.")
    } else {
        store.bump.with(guild, |b| {
            b.on = false;
            b.due = None;
        });
        tr("Ich erinnere nicht mehr ans Bumpen.")
    };
    reply(ctx, cmd, text, true).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_successful_bump_counts() {
        let image = "https://disboard.org/images/bot-command-image-bump.png";
        assert!(is_success(Some(image), ""));
        assert!(is_success(
            None,
            "Bump done! :thumbsup:\nCheck it out on DISBOARD"
        ));
        assert!(is_success(None, "Bump erfolgreich! :thumbsup:"));
        for no in [
            "Please wait another 57 minutes until the server can be bumped",
            "",
        ] {
            assert!(!is_success(Some("https://disboard.org/x.png"), no));
        }
    }

    #[test]
    fn a_bump_counts_once_and_reminds_after_two_hours() {
        let (id, user, here) = (MessageId::new(1), UserId::new(2), ChannelId::new(3));
        let mut b = Bump::default();
        assert_eq!(b.count(id, Some(user), here, 100), None, "abgeschaltet");
        b.on = true;
        assert_eq!(b.count(id, Some(user), here, 100), Some(1));
        assert_eq!(b.count(id, Some(user), here, 100), None, "zweimal gemeldet");
        assert_eq!(b.take_due(100 + WAIT - 1), None);
        assert_eq!(b.take_due(100 + WAIT), Some(here));
        assert_eq!(b.take_due(100 + WAIT), None);

        b.channel = Some(ChannelId::new(9));
        assert_eq!(b.count(MessageId::new(2), None, here, 100), Some(0));
        assert_eq!(b.due, Some((ChannelId::new(9), 100 + WAIT)));
        // Der Bot war zu lange aus.
        assert_eq!(b.take_due(100 + WAIT + LATE), None);
        assert_eq!(b.due, None);

        assert_eq!(b.about(user).len(), 1);
        b.forget(user, false);
        assert!(b.people().is_empty());
    }
}
