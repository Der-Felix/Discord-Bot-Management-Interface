//! Rollenvergabe ueber Reaktionen.

use crate::discord::tr;
use std::{collections::HashMap, sync::Mutex};

use serenity::all::{
    CommandInteraction, CommandOptionType, Context, CreateCommand, GuildId, Member, MessageId,
    Permissions, Reaction, ReactionType, ResolvedValue, Role, RoleId,
};

use super::{
    describe, finish, option, reply, shorten, slash, str_arg, sub_args, subcommand, top_position,
};
use crate::manager::{lock, Bot};

const MAX_ENTRIES: usize = 500;

/// Schluessel: Server, Nachricht, Emoji. Wert: Rolle und Emoji zur Anzeige.
type Entries = HashMap<(GuildId, MessageId, String), (RoleId, String)>;

#[derive(Default)]
pub struct ReactionRoles(Mutex<Entries>);

/// Server, Nachricht, Emoji-Schluessel, Rolle und Emoji zur Anzeige.
pub type Saved = (GuildId, MessageId, String, RoleId, String);

impl ReactionRoles {
    pub fn save(&self) -> Vec<Saved> {
        lock(&self.0)
            .iter()
            .map(|((g, m, key), (role, emoji))| (*g, *m, key.clone(), *role, emoji.clone()))
            .collect()
    }

    pub fn forget_guild(&self, guild: GuildId) {
        lock(&self.0).retain(|(g, ..), _| *g != guild);
    }

    pub fn guilds(&self) -> Vec<GuildId> {
        lock(&self.0).keys().map(|(g, ..)| *g).collect()
    }

    pub fn load(data: Vec<Saved>) -> Self {
        let entries = data
            .into_iter()
            .map(|(g, m, key, role, emoji)| ((g, m, key), (role, emoji)));
        Self(Mutex::new(entries.collect()))
    }
}

/// Vergleichbarer Schluessel; Namen eigener Emojis und Variantenselektoren schwanken.
fn emoji_key(e: &ReactionType) -> String {
    match e {
        ReactionType::Custom { id, .. } => id.to_string(),
        ReactionType::Unicode(s) => s.replace('\u{fe0f}', ""),
        _ => String::new(),
    }
}

pub fn definition() -> CreateCommand {
    let id = || {
        option(
            CommandOptionType::String,
            "nachricht_id",
            "ID einer Nachricht in diesem Kanal",
        )
    };
    let emoji = || option(CommandOptionType::String, "emoji", "Emoji der Reaktion");
    slash("reactionrole", "Vergibt Rollen per Reaktion")
        .default_member_permissions(Permissions::MANAGE_ROLES)
        .add_option(
            subcommand("add", "Verknüpft ein Emoji mit einer Rolle")
                .add_sub_option(id())
                .add_sub_option(emoji())
                .add_sub_option(option(
                    CommandOptionType::Role,
                    "rolle",
                    "Zu vergebende Rolle",
                )),
        )
        .add_option(
            subcommand("remove", "Entfernt eine Verknüpfung")
                .add_sub_option(id())
                .add_sub_option(emoji()),
        )
        .add_option(subcommand("list", "Zeigt alle Verknüpfungen"))
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let store = &store.roles.0;
    let (sub, args) = sub_args(cmd.data.options());
    if sub == "list" {
        let mut lines: Vec<String> = lock(store)
            .iter()
            .filter(|((g, ..), _)| *g == guild)
            .map(|((_, m, _), (role, emoji))| format!("`{m}` {emoji} → <@&{role}>"))
            .collect();
        if lines.is_empty() {
            lines.push(tr("Keine Reaktionsrollen eingerichtet.").into());
        }
        return reply(ctx, cmd, shorten(&lines.join("\n"), 2000), true).await;
    }

    let message = str_arg(&args, "nachricht_id").trim().parse::<u64>().ok();
    let emoji = ReactionType::try_from(str_arg(&args, "emoji").trim()).ok();
    let (Some(message), Some(emoji)) = (message.filter(|m| *m != 0).map(MessageId::new), emoji)
    else {
        return reply(
            ctx,
            cmd,
            tr("Nachrichten-ID oder Emoji ist ungültig."),
            true,
        )
        .await;
    };
    let key = (guild, message, emoji_key(&emoji));

    if sub == "remove" {
        let text = match lock(store).remove(&key) {
            Some(_) => tr("Verknüpfung entfernt. Bereits vergebene Rollen bleiben."),
            None => tr("Diese Verknüpfung gibt es nicht."),
        };
        return reply(ctx, cmd, text, true).await;
    }

    let Some(role) = args.iter().find_map(|o| match o.value {
        ResolvedValue::Role(r) => Some(r),
        _ => None,
    }) else {
        return reply(ctx, cmd, tr("Die Rolle ist ungültig."), true).await;
    };
    cmd.defer_ephemeral(ctx).await?;
    if let Err(text) = check_role(ctx, cmd, guild, role).await {
        return finish(ctx, cmd, text).await;
    }
    if lock(store).len() >= MAX_ENTRIES {
        return finish(
            ctx,
            cmd,
            tr("Es sind zu viele Reaktionsrollen eingerichtet."),
        )
        .await;
    }
    // Prueft zugleich Nachricht, Emoji und Rechte.
    if let Err(e) = ctx
        .http
        .create_reaction(cmd.channel_id, message, &emoji)
        .await
    {
        let text = say!(
            "Ich kann auf diese Nachricht nicht reagieren. {}"
                | "I can't react to this message. {}",
            describe(&e)
        );
        return finish(ctx, cmd, text).await;
    }
    lock(store).insert(key, (role.id, emoji.to_string()));
    finish(
        ctx,
        cmd,
        say!(
            "{emoji} vergibt jetzt <@&{}>." | "{emoji} now gives <@&{}>.",
            role.id
        ),
    )
    .await
}

/// Niemand darf ueber den Bot Rollen verteilen, die er selbst nicht vergeben duerfte.
pub(super) async fn check_role(
    ctx: &Context,
    cmd: &CommandInteraction,
    guild: GuildId,
    role: &Role,
) -> Result<(), String> {
    check_member(ctx, cmd.member.as_deref(), guild, role).await
}

pub(super) async fn check_member(
    ctx: &Context,
    member: Option<&Member>,
    guild: GuildId,
    role: &Role,
) -> Result<(), String> {
    if role.managed || role.id.get() == guild.get() {
        return Err(tr("Diese Rolle kann nicht vergeben werden.").into());
    }
    let Some(member) = member else {
        return Err(tr("Mitgliedsdaten fehlen.").into());
    };
    let info = guild
        .to_partial_guild(&ctx.http)
        .await
        .map_err(|e| describe(&e))?;
    let may = member
        .permissions
        .is_some_and(|p| p.administrator() || p.manage_roles());
    let is_owner = info.owner_id == member.user.id;
    if !is_owner && (!may || top_position(&info, &member.roles) <= role.position) {
        return Err(tr("Du darfst diese Rolle nicht vergeben.").into());
    }
    let bot_id = ctx.cache.current_user().id;
    let me = ctx
        .http
        .get_member(guild, bot_id)
        .await
        .map_err(|e| describe(&e))?;
    if top_position(&info, &me.roles) <= role.position {
        return Err(tr("Meine höchste Rolle muss über dieser Rolle stehen.").into());
    }
    Ok(())
}

pub async fn on_reaction(ctx: &Context, bot: &Bot, r: &Reaction, added: bool) {
    let (Some(guild), Some(user)) = (r.guild_id, r.user_id) else {
        return;
    };
    let own_id = ctx.cache.current_user().id;
    if user == own_id || r.member.as_ref().is_some_and(|m| m.user.bot) {
        return;
    }
    let key = (guild, r.message_id, emoji_key(&r.emoji));
    let Some(role) = lock(&bot.store().roles.0).get(&key).map(|(role, _)| *role) else {
        return;
    };
    let reason = Some(tr("Reaktionsrolle"));
    let result = if added {
        ctx.http.add_member_role(guild, user, role, reason).await
    } else {
        ctx.http.remove_member_role(guild, user, role, reason).await
    };
    if let Err(e) = result {
        tracing::warn!(bot = %bot.id, "Reaktionsrolle: {}", describe(&e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_keys_are_stable() {
        let key = |s: &str| emoji_key(&ReactionType::try_from(s).unwrap());
        assert_eq!(key("❤\u{fe0f}"), key("❤"));
        assert_eq!(key("<:alt:123>"), key("<a:neu:123>"));
        assert_ne!(key("👍"), key("👎"));
    }
}
