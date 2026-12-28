//! Support-Tickets: private Kanäle mit Übernahme und Protokoll.

use crate::discord::{tr, within};
use std::{collections::HashMap, time::Duration};

use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, ChannelType, CommandInteraction, CommandOptionType,
    ComponentInteraction, Context, CreateActionRow, CreateAttachment, CreateChannel, CreateCommand,
    CreateCommandOption, CreateInputText, CreateInteractionResponse, CreateMessage, CreateModal,
    GetMessages, GuildId, Http, InputTextStyle, ModalInteraction, PermissionOverwrite,
    PermissionOverwriteType, Permissions, RoleId, UserId,
};

use super::{
    describe, finish,
    kit::{
        self, allowed, button, channel, channel_arg, embed, inputs, may, now, plain, role,
        role_arg, rows, text, user, user_arg, Guilds,
    },
    manage::group,
    option,
    privacy::{day, Personal},
    reply,
    settings::{length, Places},
    slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

const MAX_OPEN: usize = 3;
const MAX_LINES: usize = 2000;

#[derive(Clone, Serialize, Deserialize)]
struct Ticket {
    user: UserId,
    number: u32,
    at: u64,
    claimed: Option<UserId>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tickets {
    team: Option<RoleId>,
    category: Option<ChannelId>,
    log: Option<ChannelId>,
    count: u32,
    open: HashMap<ChannelId, Ticket>,
}

pub type Data = Guilds<Tickets>;

impl Personal for Tickets {
    fn about(&self, user: UserId) -> Vec<String> {
        let mut all = vec![];
        for t in self.open.values() {
            if t.user == user {
                all.push(say!(
                    "Offenes Ticket Nr. {} vom {}" | "Open ticket no. {} from {}",
                    t.number,
                    day(t.at)
                ));
            }
            if t.claimed == Some(user) {
                all.push(say!(
                    "Kümmert sich um Ticket Nr. {}" | "Takes care of ticket no. {}",
                    t.number
                ));
            }
        }
        all
    }

    fn forget(&mut self, user: UserId, all: bool) {
        if all {
            self.open.retain(|_, t| t.user != user);
            for t in self.open.values_mut() {
                t.claimed = t.claimed.filter(|by| *by != user);
            }
        }
    }

    fn people(&self) -> Vec<UserId> {
        let each = |t: &Ticket| [Some(t.user), t.claimed].into_iter().flatten();
        self.open.values().flat_map(each).collect()
    }
}

pub fn definition() -> CreateCommand {
    slash("ticket", "Support-Tickets")
        .add_option(subcommand("close", "Schließt dieses Ticket"))
        .add_option(subcommand("claim", "Übernimmt dieses Ticket"))
        .add_option(
            subcommand("add", "Holt jemanden in dieses Ticket")
                .add_sub_option(user("Wer dazukommt")),
        )
        .add_option(
            subcommand("remove", "Entfernt jemanden aus diesem Ticket")
                .add_sub_option(user("Wer geht")),
        )
}

pub fn manage() -> Vec<CreateCommandOption> {
    vec![group("ticket", "Support-Tickets").add_sub_option(
        subcommand("setup", "Sendet die Schaltfläche zum Öffnen")
            .add_sub_option(channel("Kanal mit der Schaltfläche"))
            .add_sub_option(role("Team, das die Tickets sieht"))
            .add_sub_option(
                option(
                    CommandOptionType::Channel,
                    "kategorie",
                    "Hier entstehen die Tickets",
                )
                .channel_types(vec![ChannelType::Category])
                .required(false),
            )
            .add_sub_option(
                option(
                    CommandOptionType::Channel,
                    "protokoll",
                    "Verlauf geschlossener Tickets",
                )
                .channel_types(vec![ChannelType::Text])
                .required(false),
            )
            .add_sub_option(text("text", "Text über der Schaltfläche", 1000).required(false)),
    )]
}

fn person(user: UserId) -> PermissionOverwrite {
    PermissionOverwrite {
        allow: Permissions::VIEW_CHANNEL
            | Permissions::SEND_MESSAGES
            | Permissions::ATTACH_FILES
            | Permissions::READ_MESSAGE_HISTORY,
        deny: Permissions::empty(),
        kind: PermissionOverwriteType::Member(user),
    }
}

fn controls() -> Vec<CreateActionRow> {
    rows(vec![
        button("ticket:claim", tr("Übernehmen"), ButtonStyle::Primary),
        button("ticket:close", tr("Schließen"), ButtonStyle::Danger),
    ])
}

/// Nachricht mit der Schaltfläche zum Öffnen.
fn panel(text: &str) -> CreateMessage {
    let body = match text.trim() {
        "" => tr("Du brauchst Hilfe? Öffne ein Ticket. Nur du und das Team sehen es."),
        t => t,
    };
    kit::message("")
        .embed(embed(tr("🎫 Support"), body))
        .components(rows(vec![button(
            "ticket:open",
            tr("Ticket öffnen"),
            ButtonStyle::Primary,
        )]))
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    team: Option<RoleId>,
    category: Option<ChannelId>,
    log: Option<ChannelId>,
    /// Hierhin kommt beim Speichern eine neue Schaltfläche.
    panel: Option<ChannelId>,
    text: String,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let t = store.tickets.get(guild);
    Form {
        team: t.team,
        category: t.category,
        log: t.log,
        ..Form::default()
    }
}

pub async fn apply(
    store: &Store,
    http: &Http,
    guild: GuildId,
    form: Form,
    places: &Places,
) -> Result<(), String> {
    places.role(form.team)?;
    places.category(form.category)?;
    places.channel(form.log)?;
    places.channel(form.panel)?;
    length(form.text.trim(), 1000)?;
    if let Some(channel) = form.panel {
        if form.team.is_none() {
            return Err("Wähle zuerst die Rolle deines Teams.".into());
        }
        send_panel(store, http, guild, channel, &form.text).await?;
    }
    store.tickets.with(guild, |t| {
        t.team = form.team;
        t.category = form.category;
        t.log = form.log;
    });
    Ok(())
}

pub async fn send_panel(
    store: &Store,
    http: &Http,
    guild: GuildId,
    channel: ChannelId,
    text: &str,
) -> Result<(), String> {
    let message = within(store, guild, || panel(text));
    let sent = channel.send_message(http, message).await;
    sent.map(drop).map_err(|e| describe(&e))
}

/// Ohne Team kann niemand die Tickets beantworten.
pub fn is_ready(store: &Store, guild: GuildId) -> bool {
    store.tickets.read(guild, |t| t.team.is_some())
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    if sub == "setup" {
        if !allowed(cmd, Permissions::MANAGE_GUILD) {
            return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
        }
        let (Some(target), Some(team)) =
            (channel_arg(&options, "kanal"), role_arg(&options, "rolle"))
        else {
            return reply(ctx, cmd, tr("Kanal oder Rolle ist ungültig."), true).await;
        };
        let panel = panel(str_arg(&options, "text"));
        cmd.defer_ephemeral(ctx).await?;
        if let Err(e) = target.id.send_message(ctx, panel).await {
            return finish(ctx, cmd, describe(&e)).await;
        }
        store.tickets.with(guild, |t| {
            t.team = Some(team.id);
            t.category = channel_arg(&options, "kategorie").map(|c| c.id);
            t.log = channel_arg(&options, "protokoll").map(|c| c.id);
        });
        let text = tr("Tickets sind eingerichtet. Ich brauche dafür „Kanäle verwalten“ und „Rollen verwalten“.");
        return finish(ctx, cmd, text).await;
    }
    let tickets = store.tickets.get(guild);
    let Some(ticket) = tickets.open.get(&cmd.channel_id) else {
        return reply(ctx, cmd, tr("Das geht nur in einem Ticket."), true).await;
    };
    let team = is_team(&tickets, cmd.member.as_deref());
    if !team && (sub != "close" || ticket.user != cmd.user.id) {
        return reply(ctx, cmd, tr("Das darf nur das Team."), true).await;
    }
    match sub {
        "close" => {
            reply(ctx, cmd, tr("🔒 Das Ticket wird geschlossen."), false).await?;
            close(ctx, bot, guild, cmd.channel_id, cmd.user.id).await
        }
        "claim" => {
            claim(bot, guild, cmd.channel_id, cmd.user.id);
            reply(
                ctx,
                cmd,
                say!(
                    "🙋 <@{}> kümmert sich darum." | "🙋 <@{}> is taking care of it.",
                    cmd.user.id
                ),
                false,
            )
            .await
        }
        _ => {
            let Some(user) = user_arg(&options, "mitglied") else {
                return reply(ctx, cmd, tr("Das Mitglied ist ungültig."), true).await;
            };
            let kind = PermissionOverwriteType::Member(user.id);
            let (done, text) = match sub {
                "add" => (
                    cmd.channel_id.create_permission(ctx, person(user.id)).await,
                    say!(
                        "➕ <@{}> ist jetzt dabei." | "➕ <@{}> has joined.",
                        user.id
                    ),
                ),
                _ => (
                    cmd.channel_id.delete_permission(ctx, kind).await,
                    say!(
                        "➖ <@{}> ist nicht mehr dabei." | "➖ <@{}> is no longer part of it.",
                        user.id
                    ),
                ),
            };
            let text = done.map_or_else(|e| describe(&e), |()| text);
            reply(ctx, cmd, text, false).await
        }
    }
}

fn is_team(t: &Tickets, member: Option<&serenity::all::Member>) -> bool {
    let has_role = |m: &serenity::all::Member| t.team.is_some_and(|r| m.roles.contains(&r));
    may(member, Permissions::MANAGE_GUILD) || member.is_some_and(has_role)
}

fn claim(bot: &Bot, guild: GuildId, channel: ChannelId, user: UserId) {
    bot.store().tickets.with(guild, |t| {
        if let Some(ticket) = t.open.get_mut(&channel) {
            ticket.claimed = Some(user);
        }
    });
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let tickets = bot.store().tickets.get(guild);
    if c.data.custom_id == "ticket:open" {
        if tickets.team.is_none() {
            return kit::whisper(ctx, c, tr("Tickets sind nicht eingerichtet.")).await;
        }
        let own = tickets.open.values().filter(|t| t.user == c.user.id);
        if own.count() >= MAX_OPEN {
            let text = say!(
                "Du hast schon {MAX_OPEN} offene Tickets."
                    | "You already have {MAX_OPEN} open tickets."
            );
            return kit::whisper(ctx, c, text).await;
        }
        let input = CreateInputText::new(InputTextStyle::Paragraph, tr("Worum geht es?"), "topic")
            .max_length(1000);
        let modal = CreateModal::new("ticket:topic", tr("Ticket öffnen"))
            .components(vec![CreateActionRow::InputText(input)]);
        return c
            .create_response(ctx, CreateInteractionResponse::Modal(modal))
            .await;
    }
    let Some(ticket) = tickets.open.get(&c.channel_id) else {
        return kit::whisper(ctx, c, tr("Dieses Ticket ist schon geschlossen.")).await;
    };
    let team = is_team(&tickets, c.member.as_ref());
    let public = |text: String| CreateInteractionResponse::Message(kit::response(text, false));
    match c.data.custom_id.as_str() {
        "ticket:close" if team || ticket.user == c.user.id => {
            c.create_response(ctx, public(tr("🔒 Das Ticket wird geschlossen.").into()))
                .await?;
            close(ctx, bot, guild, c.channel_id, c.user.id).await
        }
        "ticket:claim" if team => {
            claim(bot, guild, c.channel_id, c.user.id);
            let text = say!(
                "🙋 <@{}> kümmert sich darum." | "🙋 <@{}> is taking care of it.",
                c.user.id
            );
            c.create_response(ctx, public(text)).await
        }
        _ => kit::whisper(ctx, c, tr("Das darf nur das Team.")).await,
    }
}

pub async fn on_modal(ctx: &Context, bot: &Bot, m: &ModalInteraction) -> serenity::Result<()> {
    let Some(guild) = m.guild_id else {
        return Ok(());
    };
    m.defer_ephemeral(ctx).await?;
    let topic = inputs(m).into_iter().next().unwrap_or_default();
    let text = match open(ctx, bot, guild, m.user.id, &topic).await {
        Ok(channel) => say!("Dein Ticket: <#{channel}>" | "Your ticket: <#{channel}>"),
        Err(e) => say!(
            "Das Ticket konnte nicht erstellt werden. {}" | "The ticket could not be created. {}",
            describe(&e)
        ),
    };
    let edit = serenity::all::EditInteractionResponse::new().content(text);
    m.edit_response(ctx, edit).await.map(drop)
}

async fn open(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    user: UserId,
    topic: &str,
) -> serenity::Result<ChannelId> {
    let store = bot.store();
    let (tickets, number) = store.tickets.with(guild, |t| {
        t.count += 1;
        (t.clone(), t.count)
    });
    let me = ctx.cache.current_user().id;
    let mut own = person(me);
    own.allow |= Permissions::MANAGE_CHANNELS;
    let mut access = vec![
        PermissionOverwrite {
            allow: Permissions::empty(),
            deny: Permissions::VIEW_CHANNEL,
            kind: PermissionOverwriteType::Role(RoleId::new(guild.get())),
        },
        person(user),
        own,
    ];
    if let Some(team) = tickets.team {
        access.push(PermissionOverwrite {
            kind: PermissionOverwriteType::Role(team),
            ..person(user)
        });
    }
    let mut new = CreateChannel::new(format!("ticket-{number:04}")).permissions(access);
    if let Some(category) = tickets.category {
        new = new.category(category);
    }
    let channel = guild.create_channel(ctx, new).await?.id;
    let ticket = Ticket {
        user,
        number,
        at: now(),
        claimed: None,
    };
    store
        .tickets
        .with(guild, |t| t.open.insert(channel, ticket));
    let team = tickets.team.map_or(String::new(), |r| format!(" <@&{r}>"));
    let mentions = serenity::all::CreateAllowedMentions::new()
        .users(vec![user])
        .roles(tickets.team);
    let message = CreateMessage::new()
        .content(format!("<@{user}>{team}"))
        .allowed_mentions(mentions)
        .embed(embed(
            say!("Ticket {number:04}" | "Ticket {number:04}"),
            topic,
        ))
        .components(controls());
    channel.send_message(ctx, message).await?;
    Ok(channel)
}

async fn close(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    channel: ChannelId,
    by: UserId,
) -> serenity::Result<()> {
    let store = bot.store();
    // Vor dem ersten `await` entfernen, damit ein zweiter Klick nichts doppelt schließt.
    let found = store.tickets.with(guild, |t| {
        t.open.remove(&channel).map(|ticket| (ticket, t.log))
    });
    let Some((ticket, log)) = found else {
        return Ok(());
    };
    if let Some(log) = log {
        let text = transcript(ctx, channel).await;
        let claimed = ticket
            .claimed
            .map_or("niemand".into(), |u| format!("<@{u}>"));
        let body = say!(
            "Von <@{}>, geöffnet <t:{}:f>\nBearbeitet: {claimed}\nGeschlossen: <@{by}>"
                | "By <@{}>, opened <t:{}:f>\nHandled by: {claimed}\nClosed: <@{by}>",
            ticket.user,
            ticket.at
        );
        let name = format!("ticket-{:04}.txt", ticket.number);
        let message = kit::message("")
            .embed(embed(
                say!("Ticket {:04}" | "Ticket {:04}", ticket.number),
                body,
            ))
            .add_file(CreateAttachment::bytes(text.into_bytes(), name));
        if let Err(e) = log.send_message(ctx, message).await {
            // Ohne Protokoll ginge der Verlauf verloren, also bleibt das Ticket offen.
            store
                .tickets
                .with(guild, |t| t.open.insert(channel, ticket));
            let text = say!(
                "Das Protokoll konnte nicht gespeichert werden, das Ticket bleibt offen. {}"
                    | "The transcript could not be saved, the ticket stays open. {}",
                describe(&e)
            );
            return channel
                .send_message(ctx, kit::message(text))
                .await
                .map(drop);
        }
    }
    tokio::time::sleep(Duration::from_secs(4)).await;
    channel.delete(ctx).await.map(drop)
}

async fn transcript(ctx: &Context, channel: ChannelId) -> String {
    let mut lines = vec![];
    let mut before = None;
    while lines.len() < MAX_LINES {
        let mut query = GetMessages::new().limit(100);
        if let Some(id) = before {
            query = query.before(id);
        }
        let Ok(page) = channel.messages(ctx, query).await else {
            break;
        };
        let Some(last) = page.last() else {
            break;
        };
        before = Some(last.id);
        for m in &page {
            let mut text = m.content.clone();
            for e in &m.embeds {
                text.push_str(&format!(
                    " [{}]",
                    e.description.as_deref().unwrap_or_default()
                ));
            }
            for a in &m.attachments {
                text.push_str(&say!(
                    " [Datei: {}]" | " [File: {}]",
                    plain(&a.filename, 100)
                ));
            }
            lines.push(format!("[{}] {}: {text}", m.timestamp, m.author.tag()));
        }
        if page.len() < 100 {
            break;
        }
    }
    lines.reverse();
    lines.join("\n")
}

/// Von Hand gelöschte Ticketkanäle zählen nicht mehr als offen.
pub fn on_channel_delete(bot: &Bot, guild: GuildId, channel: ChannelId) {
    bot.store().tickets.with(guild, |t| t.open.remove(&channel));
}
