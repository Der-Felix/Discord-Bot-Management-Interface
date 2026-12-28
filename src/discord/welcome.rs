//! Begruessung und automatische Rolle fuer neue Mitglieder.

use crate::discord::{or_default, tr};
use std::{collections::HashMap, sync::Mutex};

use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, ChannelType, CommandInteraction, CommandOptionType, Context, CreateAllowedMentions,
    CreateAttachment, CreateCommand, CreateMessage, GuildId, Member, Permissions, ResolvedValue,
    RoleId, User, UserId,
};

use super::{
    card::{render as render_card, Card},
    describe, finish, option,
    reaction::check_role,
    reply,
    settings::{length, Places},
    shorten, slash, str_arg, sub_args, subcommand,
};
use crate::manager::{lock, Bot};

const DEFAULT: &str = "👋 Willkommen auf **{server}**, {user}!";
const BYE: &str = "👋 {user} hat den Server verlassen.";

#[derive(Default)]
pub struct Welcomes(Mutex<HashMap<GuildId, Welcome>>);

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Welcome {
    channel: Option<ChannelId>,
    text: String,
    role: Option<RoleId>,
    /// Zusätzlich als Bild mit Namen und Profilbild.
    picture: bool,
    /// Text der Direktnachricht, leer = keine.
    private: String,
    bye_channel: Option<ChannelId>,
    bye: String,
}

impl Welcomes {
    /// Einstellungen für das Formular, leere Texte als Vorschlag gefüllt.
    pub fn form(&self, guild: GuildId) -> Welcome {
        let mut w = self.get(guild);
        w.text = or_default(&w.text, DEFAULT).to_owned();
        w.bye = or_default(&w.bye, BYE).to_owned();
        w
    }

    pub fn apply(&self, guild: GuildId, form: Welcome, places: &Places) -> Result<(), String> {
        places.channel(form.channel)?;
        places.channel(form.bye_channel)?;
        places.assignable(form.role)?;
        let trim = |text: &str| -> Result<String, String> {
            length(text.trim(), 1000).map(|()| text.trim().to_owned())
        };
        let mut text = trim(&form.text)?;
        if text.is_empty() {
            text = DEFAULT.into();
        }
        let new = Welcome {
            text,
            private: trim(&form.private)?,
            bye: trim(&form.bye)?,
            ..form
        };
        self.change(guild, |w| *w = new);
        Ok(())
    }

    pub fn save(&self) -> Vec<(GuildId, Welcome)> {
        lock(&self.0).iter().map(|(g, w)| (*g, w.clone())).collect()
    }

    pub fn load(data: Vec<(GuildId, Welcome)>) -> Self {
        Self(Mutex::new(data.into_iter().collect()))
    }

    pub fn forget_guild(&self, guild: GuildId) {
        lock(&self.0).remove(&guild);
    }

    pub fn guilds(&self) -> Vec<GuildId> {
        lock(&self.0).keys().copied().collect()
    }

    fn get(&self, guild: GuildId) -> Welcome {
        lock(&self.0).get(&guild).cloned().unwrap_or_default()
    }

    fn change(&self, guild: GuildId, f: impl FnOnce(&mut Welcome)) {
        f(lock(&self.0).entry(guild).or_default());
    }
}

pub fn definition() -> CreateCommand {
    slash(
        "welcome",
        "Begrüßt neue Mitglieder und gibt ihnen eine Rolle",
    )
    .default_member_permissions(Permissions::MANAGE_GUILD)
    .add_option(
        subcommand("message", "Legt Kanal und Text der Begrüßung fest")
            .add_sub_option(
                option(
                    CommandOptionType::Channel,
                    "kanal",
                    "Kanal für die Begrüßung",
                )
                .channel_types(vec![ChannelType::Text, ChannelType::News]),
            )
            .add_sub_option(
                option(
                    CommandOptionType::String,
                    "text",
                    "Platzhalter: {user}, {server}, {anzahl}",
                )
                .required(false)
                .max_length(1000),
            ),
    )
    .add_option(
        subcommand("role", "Legt die Rolle für neue Mitglieder fest").add_sub_option(
            option(
                CommandOptionType::Role,
                "rolle",
                "Leer lassen, um sie abzuschalten",
            )
            .required(false),
        ),
    )
    .add_option(
        subcommand("picture", "Fügt der Begrüßung ein Bild hinzu").add_sub_option(option(
            CommandOptionType::Boolean,
            "an",
            "Bild senden?",
        )),
    )
    .add_option(
        subcommand("private", "Begrüßt zusätzlich per Direktnachricht").add_sub_option(
            option(
                CommandOptionType::String,
                "text",
                "Leer lassen zum Abschalten",
            )
            .required(false)
            .max_length(1000),
        ),
    )
    .add_option(
        subcommand("goodbye", "Verabschiedet, wer den Server verlässt")
            .add_sub_option(
                option(
                    CommandOptionType::Channel,
                    "kanal",
                    "Leer lassen zum Abschalten",
                )
                .channel_types(vec![ChannelType::Text, ChannelType::News])
                .required(false),
            )
            .add_sub_option(
                option(
                    CommandOptionType::String,
                    "text",
                    "Platzhalter: {user}, {server}, {anzahl}",
                )
                .required(false)
                .max_length(1000),
            ),
    )
    .add_option(subcommand(
        "test",
        "Zeigt dir die Begrüßung, wie sie aussehen wird",
    ))
    .add_option(subcommand("show", "Zeigt die Einstellungen"))
    .add_option(subcommand("off", "Schaltet Begrüßung und Rolle ab"))
}

fn render(text: &str, user: UserId, server: &str, count: u64) -> String {
    let text = text
        .replace("{user}", &format!("<@{user}>"))
        .replace("{anzahl}", &count.to_string())
        .replace("{count}", &count.to_string())
        .replace("{server}", server);
    shorten(&text, 2000)
}

fn preview(ctx: &Context, guild: GuildId, user: UserId, text: &str) -> String {
    let (name, count) = ctx
        .cache
        .guild(guild)
        .map(|g| (g.name.clone(), g.member_count))
        .unwrap_or_default();
    render(text, user, &name, count)
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let store = &store.welcome;
    let (sub, args) = sub_args(cmd.data.options());
    match sub {
        "message" => {
            let channel = args.iter().find_map(|o| match o.value {
                ResolvedValue::Channel(c) => Some(c.id),
                _ => None,
            });
            let text = str_arg(&args, "text").trim();
            store.change(guild, |w| {
                w.channel = channel;
                w.text = if text.is_empty() { DEFAULT } else { text }.to_owned();
            });
            let text = tr("Gespeichert. Mit `/welcome test` siehst du die Begrüßung vorab.");
            reply(ctx, cmd, text, true).await
        }
        "role" => {
            let role = args.iter().find_map(|o| match o.value {
                ResolvedValue::Role(r) => Some(r),
                _ => None,
            });
            cmd.defer_ephemeral(ctx).await?;
            if let Some(role) = role {
                if let Err(text) = check_role(ctx, cmd, guild, role).await {
                    return finish(ctx, cmd, text).await;
                }
            }
            store.change(guild, |w| w.role = role.map(|r| r.id));
            let text = match role {
                Some(role) => say!(
                    "Neue Mitglieder bekommen jetzt <@&{}>." | "New members now get <@&{}>.",
                    role.id
                ),
                None => tr("Neue Mitglieder bekommen keine Rolle mehr.").into(),
            };
            finish(ctx, cmd, text).await
        }
        "picture" => {
            let on = super::kit::bool_arg(&args, "an").unwrap_or(true);
            store.change(guild, |w| w.picture = on);
            let text = if on {
                tr("Die Begrüßung bekommt ein Bild.")
            } else {
                tr("Kein Bild mehr.")
            };
            reply(ctx, cmd, text, true).await
        }
        "private" => {
            store.change(guild, |w| w.private = str_arg(&args, "text").trim().into());
            reply(ctx, cmd, tr("Gespeichert."), true).await
        }
        "goodbye" => {
            store.change(guild, |w| {
                w.bye_channel = super::kit::channel_arg(&args, "kanal").map(|c| c.id);
                w.bye = str_arg(&args, "text").trim().into();
            });
            reply(ctx, cmd, tr("Gespeichert."), true).await
        }
        "test" => {
            let w = store.get(guild);
            let text = match w.channel {
                Some(_) => preview(ctx, guild, cmd.user.id, or_default(&w.text, DEFAULT)),
                None => tr("Lege zuerst mit `/welcome message` einen Kanal fest.").into(),
            };
            reply(ctx, cmd, text, true).await
        }
        "off" => {
            store.change(guild, |w| *w = Welcome::default());
            reply(ctx, cmd, tr("Begrüßung und Rolle sind abgeschaltet."), true).await
        }
        _ => {
            let w = store.get(guild);
            let channel = match w.channel {
                Some(c) => format!("<#{c}>\n{}", or_default(&w.text, DEFAULT)),
                None => tr("aus").into(),
            };
            let role = w.role.map_or(tr("aus").into(), |r| format!("<@&{r}>"));
            let text = say!(
                "**Rolle:** {role}\n**Begrüßung:** {channel}"
                    | "**Role:** {role}\n**Greeting:** {channel}"
            );
            reply(ctx, cmd, shorten(&text, 2000), true).await
        }
    }
}

pub async fn on_join(ctx: &Context, bot: &Bot, member: &Member) {
    if member.user.bot {
        return;
    }
    let guild = member.guild_id;
    let user = member.user.id;
    let w = bot.store().welcome.get(guild);
    if let Some(role) = w.role {
        let reason = Some(tr("Automatische Rolle"));
        if let Err(e) = ctx.http.add_member_role(guild, user, role, reason).await {
            tracing::warn!(bot = %bot.id, "Automatische Rolle: {}", describe(&e));
        }
    }
    if !w.private.is_empty() {
        // Viele erlauben keine Direktnachrichten, das ist kein Fehler.
        let text = preview(ctx, guild, user, &w.private);
        let _ = user.direct_message(ctx, super::kit::message(text)).await;
    }
    if let Some(channel) = w.channel {
        let mut message = CreateMessage::new()
            .content(preview(ctx, guild, user, or_default(&w.text, DEFAULT)))
            .allowed_mentions(CreateAllowedMentions::new().users([user]));
        if w.picture {
            let name = member
                .user
                .global_name
                .as_ref()
                .unwrap_or(&member.user.name);
            let card = Card {
                avatar: Some(member.user.face()),
                title: name.clone(),
                right: String::new(),
                lines: vec![tr("Willkommen auf dem Server!").into()],
                bar: None,
            };
            if let Some(png) = render_card(&card).await {
                message = message.add_file(CreateAttachment::bytes(png, "willkommen.png"));
            }
        }
        if let Err(e) = channel.send_message(ctx, message).await {
            tracing::warn!(bot = %bot.id, "Begrüßung: {}", describe(&e));
        }
    }
}

pub async fn on_leave(ctx: &Context, bot: &Bot, guild: GuildId, user: &User) {
    let w = bot.store().welcome.get(guild);
    let Some(channel) = w.bye_channel.filter(|_| !user.bot) else {
        return;
    };
    let text = or_default(&w.bye, BYE);
    // Discord zeigt Erwähnungen von Fremden nur als Zahl an, deshalb der Name.
    let name = user.global_name.as_deref().unwrap_or(&user.name);
    let text = text.replace("{user}", &format!("**{name}**"));
    let text = preview(ctx, guild, user.id, &text);
    crate::journal::tell(
        "welcome",
        "Abschied senden",
        channel.send_message(ctx, super::kit::message(text)).await,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled() {
        let text = render(
            "{user} ist Nr. {anzahl} auf {server}",
            UserId::new(5),
            "S",
            7,
        );
        assert_eq!(text, "<@5> ist Nr. 7 auf S");
        // Ein Servername darf keine weiteren Platzhalter einschleusen.
        assert_eq!(render("{server}", UserId::new(5), "{user}", 7), "{user}");
    }

    #[test]
    fn settings_are_kept_per_server() {
        let all = Welcomes::default();
        all.change(GuildId::new(1), |w| w.text = "Hallo".into());
        let json = serde_json::to_string(&all.save()).unwrap();
        let all = Welcomes::load(serde_json::from_str(&json).unwrap());
        assert_eq!(all.get(GuildId::new(1)).text, "Hallo");
        assert!(all.get(GuildId::new(2)) == Welcome::default());
    }
}
