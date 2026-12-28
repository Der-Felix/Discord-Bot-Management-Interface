//! Termine mit Zu- und Absagen.

use crate::discord::{local, tr, within};
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context, CreateActionRow,
    CreateAllowedMentions, CreateCommand, CreateEmbed, EditMessage, GuildId, Http, MessageId,
    Permissions, UserId,
};

use super::{
    custom::when,
    describe, finish, int_arg,
    kit::{self, allowed, button, embed, now, number, plain, rows, text, Guilds, RED},
    privacy::{day, Personal},
    reply, slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

const MAX_EVENTS: usize = 50;
/// So lange vorher werden die Teilnehmenden erinnert.
const REMIND: u64 = 15 * 60;

#[derive(Clone, Serialize, Deserialize)]
pub struct Meeting {
    channel: ChannelId,
    /// Fehlt, wenn dessen Daten gelöscht wurden.
    by: Option<UserId>,
    title: String,
    text: String,
    at: u64,
    max: Option<usize>,
    yes: Vec<UserId>,
    maybe: Vec<UserId>,
    no: Vec<UserId>,
    reminded: bool,
    cancelled: bool,
}

pub type Data = Guilds<BTreeMap<MessageId, Meeting>>;

impl Personal for BTreeMap<MessageId, Meeting> {
    fn about(&self, user: UserId) -> Vec<String> {
        let mut all = vec![];
        for e in self.values() {
            let (title, at) = (&e.title, day(e.at));
            if e.by == Some(user) {
                all.push(say!(
                    "Termin angelegt: {title} am {at}" | "Event created: {title} on {at}"
                ));
            }
            for (list, german, english) in [
                (&e.yes, "zugesagt", "going"),
                (&e.maybe, "vielleicht", "maybe"),
                (&e.no, "abgesagt", "not going"),
            ] {
                if list.contains(&user) {
                    let answer = local(german, english);
                    all.push(say!(
                        "Termin {title} am {at}: {answer}" | "Event {title} on {at}: {answer}"
                    ));
                }
            }
        }
        all
    }

    fn forget(&mut self, user: UserId, _: bool) {
        for e in self.values_mut() {
            for list in [&mut e.yes, &mut e.maybe, &mut e.no] {
                list.retain(|u| *u != user);
            }
            e.by = e.by.filter(|by| *by != user);
        }
    }

    fn people(&self) -> Vec<UserId> {
        let each = |e: &Meeting| {
            let lists = [&e.yes, &e.maybe, &e.no].into_iter().flatten();
            lists.copied().chain(e.by).collect::<Vec<_>>()
        };
        self.values().flat_map(each).collect()
    }
}

impl Meeting {
    fn answer(&mut self, user: UserId, what: &str) {
        for list in [&mut self.yes, &mut self.maybe, &mut self.no] {
            list.retain(|u| *u != user);
        }
        match what {
            "yes" => self.yes.push(user),
            "maybe" => self.maybe.push(user),
            _ => self.no.push(user),
        }
    }

    /// Wer dabei ist und wer auf der Warteliste steht.
    fn seats(&self) -> (&[UserId], &[UserId]) {
        self.yes
            .split_at(self.max.unwrap_or(usize::MAX).min(self.yes.len()))
    }

    fn embed(&self) -> CreateEmbed {
        let list = |users: &[UserId]| {
            let shown = users.iter().take(25).map(|u| format!("<@{u}>"));
            let mut text = shown.collect::<Vec<_>>().join("\n");
            if users.len() > 25 {
                text.push_str(&say!("\n+{} weitere" | "\n+{} more", users.len() - 25));
            }
            if text.is_empty() {
                "–".into()
            } else {
                text
            }
        };
        let (seats, waiting) = self.seats();
        let max = self.max.map_or(String::new(), |m| format!("/{m}"));
        let title = match self.cancelled {
            true => say!("❌ Abgesagt: {}" | "❌ Cancelled: {}", self.title),
            false => format!("📅 {}", self.title),
        };
        let mut e = embed(title, &self.text)
            .field(tr("Wann"), format!("<t:{0}:F> (<t:{0}:R>)", self.at), false)
            .field(
                say!("✅ Dabei ({}{max})" | "✅ Going ({}{max})", seats.len()),
                list(seats),
                true,
            )
            .field(
                say!("❔ Vielleicht ({})" | "❔ Maybe ({})", self.maybe.len()),
                list(&self.maybe),
                true,
            )
            .field(
                say!("🚫 Nicht dabei ({})" | "🚫 Not going ({})", self.no.len()),
                list(&self.no),
                true,
            )
            .field(
                tr("Von"),
                self.by.map_or("–".into(), |by| format!("<@{by}>")),
                false,
            );
        if !waiting.is_empty() {
            e = e.field(tr("⏳ Warteliste"), list(waiting), false);
        }
        if self.cancelled {
            e.colour(RED)
        } else {
            e
        }
    }

    fn buttons(&self) -> Vec<CreateActionRow> {
        if self.cancelled || self.at <= now() {
            return vec![];
        }
        rows(vec![
            button("event:yes", tr("Dabei"), ButtonStyle::Success),
            button("event:maybe", tr("Vielleicht"), ButtonStyle::Secondary),
            button("event:no", tr("Nicht dabei"), ButtonStyle::Danger),
        ])
    }
}

pub fn definitions() -> Vec<CreateCommand> {
    let event = slash("event", "Legt Termine mit Anmeldung an")
        .default_member_permissions(Permissions::MANAGE_EVENTS)
        .add_option(
            subcommand("create", "Legt einen Termin an")
                .add_sub_option(text("titel", "Was", 200))
                .add_sub_option(text("wann", "Zum Beispiel 24.12. 18:00 oder in 2h", 30))
                .add_sub_option(text("text", "Beschreibung", 1500).required(false))
                .add_sub_option(
                    number("plaetze", "Höchstzahl, danach Warteliste", 1, 1000).required(false),
                ),
        )
        .add_option(
            subcommand("cancel", "Sagt einen Termin ab").add_sub_option(text(
                "nachricht_id",
                "ID der Terminnachricht",
                20,
            )),
        );
    vec![event, slash("events", "Zeigt die nächsten Termine")]
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    if cmd.data.name == "events" || sub == "list" {
        let all = store.events.get(guild);
        let mut all: Vec<_> = all
            .iter()
            .filter(|(_, e)| !e.cancelled && e.at > now())
            .collect();
        all.sort_by_key(|(_, e)| e.at);
        let lines = all.iter().take(15).map(|(id, e)| {
            let link = format!("https://discord.com/channels/{guild}/{}/{id}", e.channel);
            say!(
                "<t:{}:f> · [{}]({link}) · {} dabei" | "<t:{}:f> · [{}]({link}) · {} going",
                e.at,
                plain(&e.title, 80),
                e.seats().0.len()
            )
        });
        let body = match lines.collect::<Vec<_>>().join("\n") {
            t if t.is_empty() => tr("Keine Termine geplant.").into(),
            t => t,
        };
        return kit::show(ctx, cmd, embed(tr("📅 Termine"), body), false).await;
    }
    let manages = allowed(cmd, Permissions::MANAGE_EVENTS);
    if sub == "cancel" {
        let id = str_arg(&options, "nachricht_id")
            .trim()
            .parse::<u64>()
            .unwrap_or(0);
        let found = store.events.with(guild, |all| {
            let e = all.get_mut(&MessageId::new(id.max(1)))?;
            (manages || e.by == Some(cmd.user.id)).then(|| {
                e.cancelled = true;
                e.clone()
            })
        });
        let Some(e) = found else {
            return reply(
                ctx,
                cmd,
                tr("Diesen Termin gibt es nicht oder er gehört dir nicht."),
                true,
            )
            .await;
        };
        reply(ctx, cmd, tr("Termin abgesagt."), true).await?;
        let edit = EditMessage::new().embed(e.embed()).components(vec![]);
        return e.channel.edit_message(ctx, id, edit).await.map(drop);
    }
    if !manages {
        return reply(ctx, cmd, tr("Dafür brauchst du „Events verwalten“."), true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let new = New {
        channel: cmd.channel_id,
        by: Some(cmd.user.id),
        title: str_arg(&options, "titel"),
        text: str_arg(&options, "text"),
        at: str_arg(&options, "wann"),
        max: int_arg(&options, "plaetze"),
    };
    let done = create(&ctx.http, &store, guild, new).await;
    finish(ctx, cmd, done.unwrap_or_else(|text| text)).await
}

/// Angaben zu einem neuen Termin.
pub struct New<'a> {
    pub channel: ChannelId,
    pub by: Option<UserId>,
    pub title: &'a str,
    pub text: &'a str,
    /// Wie im Befehl: `24.12. 18:00` oder `in 2h`.
    pub at: &'a str,
    pub max: Option<i64>,
}

pub async fn create(
    http: &Http,
    store: &Store,
    guild: GuildId,
    new: New<'_>,
) -> Result<String, String> {
    let at = when(new.at, now());
    let at = at.ok_or(tr("Schreib die Zeit als `24.12. 18:00` oder `in 2h`."))?;
    let event = Meeting {
        channel: new.channel,
        by: new.by,
        title: new.title.into(),
        text: new.text.into(),
        at,
        max: new.max.map(|n| n.max(1) as usize),
        yes: vec![],
        maybe: vec![],
        no: vec![],
        reminded: at < now() + REMIND,
        cancelled: false,
    };
    let message = kit::message("")
        .embed(event.embed())
        .components(event.buttons());
    let sent = new.channel.send_message(http, message).await;
    let sent = sent.map_err(|e| describe(&e))?;
    store.events.with(guild, |all| {
        all.insert(sent.id, event);
        if all.len() > MAX_EVENTS {
            all.pop_first();
        }
    });
    Ok(tr("✅ Termin angelegt.").into())
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let what = c.data.custom_id.strip_prefix("event:").unwrap_or_default();
    let event = bot.store().events.with(guild, |all| {
        let e = all.get_mut(&c.message.id)?;
        if !e.cancelled && e.at > now() {
            e.answer(c.user.id, what);
        }
        Some(e.clone())
    });
    match event {
        Some(e) => {
            let message = kit::response("", false)
                .embed(e.embed())
                .components(e.buttons());
            kit::replace(ctx, c, message).await
        }
        None => kit::whisper(ctx, c, tr("Diesen Termin gibt es nicht mehr.")).await,
    }
}

pub async fn tick(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    let now = now();
    for guild in store.events.ids() {
        let due: Vec<Meeting> = store.events.with(guild, |all| {
            // Abgelaufene Termine nach einem Tag vergessen.
            all.retain(|_, e| e.at + 86_400 > now);
            let due = all
                .values_mut()
                .filter(|e| !e.reminded && !e.cancelled && e.at <= now + REMIND);
            due.map(|e| {
                e.reminded = true;
                e.clone()
            })
            .collect()
        });
        for e in due {
            let users: Vec<_> = e.seats().0.iter().take(80).copied().collect();
            if users.is_empty() || e.at + 600 < now {
                continue;
            }
            let names = users
                .iter()
                .map(|u| format!("<@{u}>"))
                .collect::<Vec<_>>()
                .join(" ");
            let text = within(&store, guild, || {
                say!(
                    "⏰ **{}** beginnt <t:{}:R>. {names}" | "⏰ **{}** starts <t:{}:R>. {names}",
                    e.title,
                    e.at
                )
            });
            let mentions = CreateAllowedMentions::new().users(users);
            let message = kit::message(text).allowed_mentions(mentions);
            crate::journal::tell(
                "events",
                "Erinnerung an den Termin",
                e.channel.send_message(ctx, message).await,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_events_have_a_waiting_list() {
        let mut e = Meeting {
            channel: ChannelId::new(1),
            by: Some(UserId::new(1)),
            title: "x".into(),
            text: String::new(),
            at: 0,
            max: Some(2),
            yes: vec![],
            maybe: vec![],
            no: vec![],
            reminded: false,
            cancelled: false,
        };
        let u = UserId::new;
        for i in 1..=3 {
            e.answer(u(i), "yes");
            e.answer(u(i), "yes");
        }
        assert_eq!(e.seats(), (&[u(1), u(2)][..], &[u(3)][..]));
        // Sagt jemand ab, rückt die Warteliste nach.
        e.answer(u(1), "no");
        assert_eq!(e.seats(), (&[u(2), u(3)][..], &[][..]));
        e.max = None;
        assert_eq!(e.seats().0.len(), 2);
    }
}
