//! Feste Nachrichten: Sie stehen immer ganz unten in einem Kanal.

use crate::discord::tr;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, CommandInteraction, Context, CreateCommand, GuildId, MessageId, Permissions,
};

use super::{
    describe,
    kit::{self, allowed, now, text, Guilds},
    reply, slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

pub(super) const MAX: usize = 20;
/// In einem lebhaften Kanal rutscht die Nachricht nicht nach jeder Zeile neu nach unten.
const PAUSE: u64 = 15;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sticky {
    /// Leer: Die Nachricht verschwindet beim nächsten Durchgang.
    text: String,
    last: Option<MessageId>,
    at: u64,
    /// Steht nicht mehr ganz unten.
    moved: bool,
}

pub type Stickies = BTreeMap<ChannelId, Sticky>;
pub type Data = Guilds<Stickies>;

/// Ersetzt alle festen Nachrichten. Was gleich bleibt, wird nicht neu gesendet.
pub(super) fn replace(all: &mut Stickies, new: BTreeMap<ChannelId, String>) {
    for (channel, own) in all.iter_mut() {
        if !new.contains_key(channel) {
            own.text.clear();
        }
    }
    for (channel, text) in new {
        let own = all.entry(channel).or_default();
        if own.text != text {
            *own = Sticky {
                text,
                last: own.last,
                at: 0,
                moved: true,
            };
        }
    }
}

pub(super) fn texts(all: &Stickies) -> impl Iterator<Item = (ChannelId, String)> + '_ {
    let active = all.iter().filter(|(_, s)| !s.text.is_empty());
    active.map(|(channel, s)| (*channel, s.text.clone()))
}

pub fn definition() -> CreateCommand {
    slash("sticky", "Hält eine Nachricht ganz unten im Kanal")
        .default_member_permissions(Permissions::MANAGE_MESSAGES)
        .add_option(
            subcommand("on", "Legt die Nachricht für diesen Kanal fest").add_sub_option(text(
                "text",
                "Was unten stehen soll",
                2000,
            )),
        )
        .add_option(subcommand("off", "Entfernt sie aus diesem Kanal"))
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MANAGE_MESSAGES) {
        let text = tr("Dafür brauchst du „Nachrichten verwalten“.");
        return reply(ctx, cmd, text, true).await;
    }
    let (sub, options) = sub_args(cmd.data.options());
    let wanted = (sub != "off").then(|| str_arg(&options, "text"));
    let done = put(&bot.store(), guild, cmd.channel_id, wanted);
    reply(ctx, cmd, done.unwrap_or_else(|text| text), true).await
}

/// Legt die Nachricht eines Kanals fest, ohne Text entfernt sie sie.
pub fn put(
    store: &Store,
    guild: GuildId,
    channel: ChannelId,
    text: Option<&str>,
) -> Result<String, String> {
    store.sticky.with(guild, |all| {
        let mut new: BTreeMap<_, _> = texts(all).collect();
        let Some(text) = text else {
            let gone = new.remove(&channel);
            gone.ok_or(tr("In diesem Kanal gibt es keine feste Nachricht."))?;
            replace(all, new);
            return Ok(tr("Die Nachricht verschwindet gleich.").into());
        };
        new.insert(channel, text.into());
        if new.len() > MAX {
            return Err(say!(
                "Höchstens {MAX} feste Nachrichten je Server."
                    | "At most {MAX} sticky messages per server."
            ));
        }
        replace(all, new);
        Ok(tr("📌 Die Nachricht erscheint gleich und bleibt immer unten.").into())
    })
}

pub fn on_message(bot: &Bot, guild: GuildId, channel: ChannelId) {
    let store = bot.store();
    if !store.sticky.get(guild).contains_key(&channel) {
        return;
    }
    store.sticky.with(guild, |all| {
        if let Some(own) = all.get_mut(&channel) {
            own.moved = true;
        }
    });
}

/// Was jetzt neu gesendet oder entfernt wird, mit der alten Nachricht.
fn due(all: &mut Stickies, now: u64) -> Vec<(ChannelId, Option<MessageId>, String)> {
    let mut out = vec![];
    all.retain(|channel, own| {
        let gone = own.text.is_empty();
        if gone || own.moved && now >= own.at + PAUSE {
            out.push((*channel, own.last.take(), own.text.clone()));
            own.moved = false;
            own.at = now;
        }
        !gone
    });
    out
}

pub async fn tick(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    for guild in store.sticky.ids() {
        let waiting = |s: &Sticky| s.moved || s.text.is_empty();
        if !store.sticky.get(guild).values().any(waiting) {
            continue;
        }
        for (channel, old, text) in store.sticky.with(guild, |all| due(all, now())) {
            if let Some(old) = old {
                let _ = channel.delete_message(ctx, old).await;
            }
            if text.is_empty() {
                continue;
            }
            match channel.send_message(ctx, kit::message(text)).await {
                Ok(sent) => store.sticky.with(guild, |all| {
                    if let Some(own) = all.get_mut(&channel) {
                        own.last = Some(sent.id);
                    }
                }),
                Err(e) => tracing::warn!(bot = %bot.id, "Feste Nachricht: {}", describe(&e)),
            }
        }
    }
}

/// Ein gelöschter Kanal braucht keine Nachricht mehr.
pub fn on_channel_delete(bot: &Bot, guild: GuildId, channel: ChannelId) {
    let store = bot.store();
    if store.sticky.get(guild).contains_key(&channel) {
        store.sticky.with(guild, |all| all.remove(&channel));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_move_down_but_not_too_often() {
        let (a, b) = (ChannelId::new(1), ChannelId::new(2));
        let mut all = Stickies::new();
        replace(&mut all, [(a, "A".into()), (b, "B".into())].into());
        assert_eq!(due(&mut all, 1000).len(), 2);
        assert!(due(&mut all, 1001).is_empty());
        all.get_mut(&a).unwrap().last = Some(MessageId::new(9));
        all.get_mut(&a).unwrap().moved = true;
        assert!(due(&mut all, 1014).is_empty());
        let next = due(&mut all, 1015);
        assert_eq!(next, [(a, Some(MessageId::new(9)), "A".into())]);

        // Gleicher Text bleibt stehen, ein entfernter verschwindet samt Eintrag.
        all.get_mut(&a).unwrap().last = Some(MessageId::new(10));
        replace(&mut all, [(a, "A".into())].into());
        assert_eq!(texts(&all).count(), 1);
        assert_eq!(due(&mut all, 1016), [(b, None, String::new())]);
        assert_eq!(all.len(), 1);
        replace(&mut all, [(a, "neu".into())].into());
        let next = due(&mut all, 1017);
        assert_eq!(next, [(a, Some(MessageId::new(10)), "neu".into())]);
    }
}
