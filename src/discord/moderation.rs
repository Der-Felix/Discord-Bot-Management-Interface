//! Timeouts und Aufraeumen von Nachrichten.

use crate::discord::tr;
use serenity::all::{
    CommandInteraction, CommandOptionType, Context, CreateCommand, EditMember, GetMessages,
    GuildId, Member, Message, MessageId, MessageType, Permissions, ResolvedOption, ResolvedValue,
    Timestamp, User, UserId,
};

use super::{describe, finish, int_arg, option, reply, shorten, slash, str_arg, top_position};

/// Discord erlaubt hoechstens 28 Tage.
const MAX_MINUTES: i64 = 28 * 24 * 60;
/// Obergrenze von Discord je Abruf und je Sammelloeschung.
const MAX_CLEAR: u8 = 100;
/// Aeltere Nachrichten lehnt die Sammelloeschung ab; 5 Minuten Reserve.
const MAX_AGE_SECS: i64 = 14 * 24 * 60 * 60 - 300;
/// Discord erlaubt 512 Zeichen im Audit-Log.
const MAX_AUDIT: usize = 512;

pub fn definitions() -> Vec<CreateCommand> {
    let member = || option(CommandOptionType::User, "mitglied", "Betroffenes Mitglied");
    let reason = || {
        option(
            CommandOptionType::String,
            "grund",
            "Erscheint im Audit-Log des Servers",
        )
        .required(false)
        .max_length(300)
    };
    vec![
        slash("timeout", "Schaltet ein Mitglied vorübergehend stumm")
            .default_member_permissions(Permissions::MODERATE_MEMBERS)
            .add_option(member())
            .add_option(
                option(
                    CommandOptionType::Integer,
                    "minuten",
                    "Dauer in Minuten (höchstens 40320 = 28 Tage)",
                )
                .min_int_value(1)
                .max_int_value(MAX_MINUTES as u64),
            )
            .add_option(reason()),
        slash("untimeout", "Hebt den Timeout eines Mitglieds auf")
            .default_member_permissions(Permissions::MODERATE_MEMBERS)
            .add_option(member())
            .add_option(reason()),
        slash("clear", "Löscht die letzten Nachrichten in diesem Kanal")
            .default_member_permissions(Permissions::MANAGE_MESSAGES)
            .add_option(
                option(
                    CommandOptionType::Integer,
                    "anzahl",
                    "Wie viele Nachrichten (1 bis 100)",
                )
                .min_int_value(1)
                .max_int_value(MAX_CLEAR.into()),
            )
            .add_option(
                option(
                    CommandOptionType::User,
                    "mitglied",
                    "Nur Nachrichten dieses Mitglieds (aus den letzten 100)",
                )
                .required(false),
            ),
    ]
}

pub async fn command(
    ctx: &Context,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let (user_needs, bot_needs) = needs(&cmd.data.name);
    // Serveradmins koennen Befehle in den Integrationseinstellungen fuer andere
    // Rollen freigeben; das Discord-Recht gilt hier trotzdem.
    let user_has = cmd.member.as_ref().and_then(|m| m.permissions);
    if !user_has.is_some_and(|p| grants(p, user_needs)) {
        return reply(ctx, cmd, tr("Dafür fehlt dir das nötige Recht."), true).await;
    }
    if cmd.app_permissions.is_some_and(|p| !grants(p, bot_needs)) {
        let text = say!(
            "Mir fehlen Rechte. Nötig sind: {bot_needs}."
                | "I'm missing permissions. I need: {bot_needs}."
        );
        return reply(ctx, cmd, text, true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let options = cmd.data.options();
    let result = match cmd.data.name.as_str() {
        "clear" => clear(ctx, cmd, &options).await,
        name => timeout(ctx, cmd, guild, &options, name == "timeout").await,
    };
    finish(ctx, cmd, result.unwrap_or_else(|text| text)).await
}

/// Noetige Rechte: (aufrufendes Mitglied, Bot).
fn needs(command: &str) -> (Permissions, Permissions) {
    if command == "clear" {
        let bot = Permissions::VIEW_CHANNEL
            | Permissions::READ_MESSAGE_HISTORY
            | Permissions::MANAGE_MESSAGES;
        (Permissions::MANAGE_MESSAGES, bot)
    } else {
        (Permissions::MODERATE_MEMBERS, Permissions::MODERATE_MEMBERS)
    }
}

fn grants(have: Permissions, need: Permissions) -> bool {
    have.administrator() || have.contains(need)
}

fn user_arg<'a>(options: &[ResolvedOption<'a>]) -> Option<&'a User> {
    options.iter().find_map(|o| match o.value {
        ResolvedValue::User(u, _) => Some(u),
        _ => None,
    })
}

pub(super) fn audit(cmd: &CommandInteraction, reason: &str) -> String {
    let who = say!(
        "/{} durch {} ({})" | "/{} by {} ({})",
        cmd.data.name,
        cmd.user.tag(),
        cmd.user.id
    );
    match reason.trim() {
        "" => who,
        reason => shorten(&format!("{who}: {reason}"), MAX_AUDIT),
    }
}

async fn timeout(
    ctx: &Context,
    cmd: &CommandInteraction,
    guild: GuildId,
    options: &[ResolvedOption<'_>],
    mute: bool,
) -> Result<String, String> {
    let user = user_arg(options).ok_or(tr("Das Mitglied ist ungültig."))?;
    let member = check_target(ctx, cmd, guild, user.id).await?;
    let audit = audit(cmd, str_arg(options, "grund"));
    // Uhr von Discord statt der eigenen: Bei 28 Tagen zaehlt jede Sekunde.
    let now = cmd.id.created_at().unix_timestamp();

    let edit = EditMember::new().audit_log_reason(&audit);
    let (edit, text) = if mute {
        let until = timeout_end(now, int_arg(options, "minuten").unwrap_or(1));
        let time =
            Timestamp::from_unix_timestamp(until).map_err(|_| tr("Die Dauer ist ungültig."))?;
        (
            edit.disable_communication_until_datetime(time),
            say!(
                "🔇 <@{}> ist bis <t:{until}:f> stummgeschaltet."
                    | "🔇 <@{}> is muted until <t:{until}:f>.",
                user.id
            ),
        )
    } else {
        let active = member
            .communication_disabled_until
            .is_some_and(|t| t.unix_timestamp() > now);
        if !active {
            return Err(say!(
                "<@{}> hat keinen Timeout." | "<@{}> has no timeout.",
                user.id
            ));
        }
        (
            edit.enable_communication(),
            say!(
                "🔊 Der Timeout von <@{}> ist aufgehoben."
                    | "🔊 The timeout of <@{}> has been lifted.",
                user.id
            ),
        )
    };
    guild
        .edit_member(&ctx.http, user.id, edit)
        .await
        .map_err(|e| describe(&e))?;
    Ok(text)
}

fn timeout_end(now: i64, minutes: i64) -> i64 {
    now + minutes.clamp(1, MAX_MINUTES) * 60
}

/// Rollenhierarchie wie in Discord: Aufrufende und Bot muessen ueber dem Ziel stehen.
pub(super) async fn check_target(
    ctx: &Context,
    cmd: &CommandInteraction,
    guild: GuildId,
    target: UserId,
) -> Result<Member, String> {
    let bot_id = ctx.cache.current_user().id;
    if target == cmd.user.id || target == bot_id {
        return Err(tr("Das geht weder bei dir selbst noch bei mir.").into());
    }
    let caller = cmd.member.as_ref().ok_or(tr("Mitgliedsdaten fehlen."))?;
    let info = guild
        .to_partial_guild(&ctx.http)
        .await
        .map_err(|e| describe(&e))?;
    let member = match ctx.http.get_member(guild, target).await {
        Ok(m) => m,
        Err(serenity::Error::Http(e)) if e.status_code().is_some_and(|s| s.as_u16() == 404) => {
            return Err(tr("Diese Person ist nicht auf dem Server.").into());
        }
        Err(e) => return Err(describe(&e)),
    };
    let is_admin = member
        .roles
        .iter()
        .filter_map(|r| info.roles.get(r))
        .any(|r| r.permissions.administrator());
    if info.owner_id == target || is_admin {
        return Err(tr("Das geht nicht bei Inhabern und Administratoren.").into());
    }
    let position = top_position(&info, &member.roles);
    let caller_top = top_position(&info, &caller.roles);
    if !outranks(info.owner_id == cmd.user.id, caller_top, position) {
        return Err(tr("Deine höchste Rolle muss über der des Mitglieds stehen.").into());
    }
    let me = ctx
        .http
        .get_member(guild, bot_id)
        .await
        .map_err(|e| describe(&e))?;
    let bot_top = top_position(&info, &me.roles);
    if !outranks(info.owner_id == bot_id, bot_top, position) {
        return Err(tr("Meine höchste Rolle muss über der des Mitglieds stehen.").into());
    }
    Ok(member)
}

fn outranks(is_owner: bool, own: u16, target: u16) -> bool {
    is_owner || own > target
}

async fn clear(
    ctx: &Context,
    cmd: &CommandInteraction,
    options: &[ResolvedOption<'_>],
) -> Result<String, String> {
    let count = int_arg(options, "anzahl")
        .unwrap_or(1)
        .clamp(1, MAX_CLEAR.into()) as usize;
    let author = user_arg(options).map(|u| u.id);
    // Nur was vor dem Befehl geschrieben wurde.
    let query = GetMessages::new()
        .before(MessageId::new(cmd.id.get()))
        .limit(MAX_CLEAR);
    let channel = cmd.channel_id;
    let messages = channel
        .messages(&ctx.http, query)
        .await
        .map_err(|e| describe(&e))?;
    let oldest = cmd.id.created_at().unix_timestamp() - MAX_AGE_SECS;
    let ids = select(messages.iter().map(Candidate::from), author, oldest, count);

    let audit = audit(cmd, "");
    let hint = tr("Angepinnte und über 14 Tage alte Nachrichten bleiben erhalten.");
    let done = match ids.as_slice() {
        [] => {
            return Err(say!(
                "Keine löschbaren Nachrichten gefunden. {hint}"
                    | "No messages to delete found. {hint}"
            ))
        }
        // Die Sammelloeschung verlangt mindestens zwei Nachrichten.
        [id] => ctx.http.delete_message(channel, *id, Some(&audit)).await,
        ids => {
            let body = serde_json::json!({ "messages": ids });
            ctx.http.delete_messages(channel, &body, Some(&audit)).await
        }
    };
    done.map_err(|e| describe(&e))?;
    let mut text = match ids.len() {
        1 => tr("🧹 1 Nachricht gelöscht.").to_owned(),
        n => say!("🧹 {n} Nachrichten gelöscht." | "🧹 {n} messages deleted."),
    };
    if ids.len() < count {
        text = say!(
            "{text} Mehr passende gab es nicht. {hint}"
                | "{text} There were no more matching ones. {hint}"
        );
    }
    Ok(text)
}

struct Candidate {
    id: MessageId,
    author: UserId,
    /// Angepinnt oder von Discord nicht loeschbar.
    keep: bool,
}

impl From<&Message> for Candidate {
    fn from(m: &Message) -> Self {
        // Eine einzige solche Systemnachricht liesse die Sammelloeschung scheitern.
        let system = matches!(
            m.kind,
            MessageType::ThreadStarterMessage | MessageType::GroupNameUpdate
        );
        Self {
            id: m.id,
            author: m.author.id,
            keep: m.pinned || system,
        }
    }
}

/// `messages` kommt von Discord mit der neuesten zuerst.
fn select(
    messages: impl Iterator<Item = Candidate>,
    author: Option<UserId>,
    oldest: i64,
    count: usize,
) -> Vec<MessageId> {
    messages
        .filter(|m| !m.keep && author.is_none_or(|a| a == m.author))
        .filter(|m| m.id.created_at().unix_timestamp() > oldest)
        .map(|m| m.id)
        .take(count)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_are_required() {
        let (user, bot) = needs("clear");
        assert!(grants(Permissions::ADMINISTRATOR, bot));
        assert!(grants(user | Permissions::SEND_MESSAGES, user));
        assert!(!grants(user, bot), "Bot braucht auch den Verlauf");
        for command in ["timeout", "untimeout"] {
            let (user, bot) = needs(command);
            assert!(!grants(Permissions::MANAGE_MESSAGES, user));
            assert!(!grants(Permissions::empty(), bot));
        }
    }

    #[test]
    fn hierarchy_is_strict() {
        assert!(outranks(false, 5, 4));
        assert!(!outranks(false, 5, 5));
        assert!(!outranks(false, 0, 0));
        assert!(outranks(true, 0, 9));
    }

    #[test]
    fn timeout_is_limited_to_28_days() {
        assert_eq!(timeout_end(1000, 10), 1600);
        assert_eq!(timeout_end(0, i64::MAX), 28 * 86_400);
        assert_eq!(timeout_end(0, -5), 60);
    }

    #[test]
    fn clear_skips_pinned_old_and_foreign_messages() {
        // Snowflake zu einer Zeit in Sekunden seit der Discord-Epoche.
        let id = |secs: u64| MessageId::new((secs * 1000) << 22);
        let oldest = id(1000).created_at().unix_timestamp();
        let pick = |author: Option<u64>, count| {
            let all = [
                (5000, 1, false),
                (4000, 2, false),
                (3000, 1, true),
                (2000, 1, false),
                (1000, 1, false),
            ];
            let all = all.into_iter().map(|(secs, author, keep)| Candidate {
                id: id(secs),
                author: UserId::new(author),
                keep,
            });
            select(all, author.map(UserId::new), oldest, count)
        };
        assert_eq!(pick(None, 100), [id(5000), id(4000), id(2000)]);
        assert_eq!(pick(None, 2), [id(5000), id(4000)]);
        assert_eq!(pick(Some(1), 2), [id(5000), id(2000)]);
    }
}
