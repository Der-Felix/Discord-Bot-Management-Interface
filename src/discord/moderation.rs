//! Timeouts und Aufraeumen von Nachrichten.

use crate::discord::tr;
use serenity::all::{
    ChannelId, CommandInteraction, CommandOptionType, Context, CreateCommand, EditMember,
    GetMessages, GuildId, Http, Member, Message, MessageId, MessageType, PartialGuild, Permissions,
    ResolvedOption, ResolvedValue, RoleId, Timestamp, User, UserId,
};

use super::{
    describe, finish, int_arg, kit::plain, option, rank::Rank, reply, shorten, slash, str_arg,
    top_position,
};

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
    let (actor, me) = (Actor::of(cmd), ctx.cache.current_user().id);
    let author = user_arg(&options).map(|u| u.id);
    let result = match (cmd.data.name.as_str(), author) {
        // Nur was vor dem Befehl geschrieben wurde.
        ("clear", author) => {
            let what = (int_arg(&options, "anzahl").unwrap_or(1), author);
            let before = MessageId::new(cmd.id.get());
            clear(&ctx.http, cmd.channel_id, &actor, what, before).await
        }
        (_, None) => Err(tr("Das Mitglied ist ungültig.").into()),
        (name, Some(user)) => {
            let minutes = int_arg(&options, "minuten").unwrap_or(1);
            let minutes = (name == "timeout").then_some(minutes);
            let what = (minutes, str_arg(&options, "grund"));
            // Uhr von Discord statt der eigenen: Bei 28 Tagen zaehlt jede Sekunde.
            let now = cmd.id.created_at().unix_timestamp();
            timeout(&ctx.http, me, guild, &actor, user, what, now).await
        }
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

/// Wer etwas auslöst. Davon hängt ab, über wem er steht und was im Audit-Log steht.
#[derive(Clone, Debug)]
pub struct Actor {
    /// Nummer bei Discord. Ein Konto im Dashboard hat keine.
    pub id: Option<UserId>,
    name: String,
    power: Power,
}

#[derive(Clone, Debug)]
enum Power {
    /// Rollen eines Mitglieds, das einen Befehl schreibt.
    Roles(Vec<RoleId>),
    /// Ein Gast im Dashboard.
    Guest(Rank),
    /// Ein Konto im Dashboard mit Recht zum Einstellen. Für den Bot gilt die Rangfolge trotzdem.
    Account,
}

impl Actor {
    pub fn of(cmd: &CommandInteraction) -> Self {
        let roles = cmd.member.as_ref().map(|m| m.roles.clone());
        Self {
            id: Some(cmd.user.id),
            name: format!("{} ({})", cmd.user.tag(), cmd.user.id),
            power: Power::Roles(roles.unwrap_or_default()),
        }
    }

    pub fn guest(id: UserId, name: &str, rank: Rank) -> Self {
        Self {
            id: Some(id),
            name: plain(name, 100),
            power: Power::Guest(rank),
        }
    }

    pub fn account(name: &str) -> Self {
        Self {
            id: None,
            name: plain(name, 100),
            power: Power::Account,
        }
    }

    /// Eintrag für das Audit-Log.
    pub fn audit(&self, command: &str, reason: &str) -> String {
        let who = say!("/{command} durch {}" | "/{command} by {}", self.name);
        match reason.trim() {
            "" => shorten(&who, MAX_AUDIT),
            reason => shorten(&format!("{who}: {reason}"), MAX_AUDIT),
        }
    }

    /// Für Nachrichten in Discord.
    pub fn shown(&self) -> String {
        match self.id {
            Some(id) => format!("<@{id}>"),
            None => format!("**{}**", self.name),
        }
    }

    /// Name eines Kontos ohne Nummer bei Discord.
    pub fn account_name(&self) -> Option<String> {
        self.id.is_none().then(|| self.name.clone())
    }

    fn is_above(&self, info: &PartialGuild, position: u16) -> bool {
        match &self.power {
            Power::Roles(roles) => {
                let is_owner = self.id == Some(info.owner_id);
                outranks(is_owner, top_position(info, roles), position)
            }
            Power::Guest(rank) => rank.is_above(position),
            Power::Account => true,
        }
    }
}

/// Schaltet stumm oder hebt den Timeout auf (`minutes` fehlt). `now` ist die Uhr von Discord.
pub async fn timeout(
    http: &Http,
    me: UserId,
    guild: GuildId,
    actor: &Actor,
    user: UserId,
    (minutes, reason): (Option<i64>, &str),
    now: i64,
) -> Result<String, String> {
    let member = check_target(http, me, guild, actor, user).await?;
    let name = if minutes.is_some() {
        "timeout"
    } else {
        "untimeout"
    };
    let audit = actor.audit(name, reason);

    let edit = EditMember::new().audit_log_reason(&audit);
    let (edit, text) = if let Some(minutes) = minutes {
        let until = timeout_end(now, minutes);
        let time =
            Timestamp::from_unix_timestamp(until).map_err(|_| tr("Die Dauer ist ungültig."))?;
        (
            edit.disable_communication_until_datetime(time),
            say!(
                "🔇 <@{user}> ist bis <t:{until}:f> stummgeschaltet."
                    | "🔇 <@{user}> is muted until <t:{until}:f>."
            ),
        )
    } else {
        let active = member
            .communication_disabled_until
            .is_some_and(|t| t.unix_timestamp() > now);
        if !active {
            return Err(say!(
                "<@{user}> hat keinen Timeout." | "<@{user}> has no timeout."
            ));
        }
        (
            edit.enable_communication(),
            say!(
                "🔊 Der Timeout von <@{user}> ist aufgehoben."
                    | "🔊 The timeout of <@{user}> has been lifted."
            ),
        )
    };
    guild
        .edit_member(http, user, edit)
        .await
        .map_err(|e| describe(&e))?;
    Ok(text)
}

fn timeout_end(now: i64, minutes: i64) -> i64 {
    now + minutes.clamp(1, MAX_MINUTES) * 60
}

/// Rollenhierarchie wie in Discord: Aufrufende und Bot muessen ueber dem Ziel stehen.
pub(super) async fn check_target(
    http: &Http,
    me: UserId,
    guild: GuildId,
    actor: &Actor,
    target: UserId,
) -> Result<Member, String> {
    if actor.id == Some(target) || target == me {
        return Err(tr("Das geht weder bei dir selbst noch bei mir.").into());
    }
    let info = guild
        .to_partial_guild(http)
        .await
        .map_err(|e| describe(&e))?;
    let member = match http.get_member(guild, target).await {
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
    if !actor.is_above(&info, position) {
        return Err(tr("Deine höchste Rolle muss über der des Mitglieds stehen.").into());
    }
    let own = http.get_member(guild, me).await.map_err(|e| describe(&e))?;
    let bot_top = top_position(&info, &own.roles);
    if !outranks(info.owner_id == me, bot_top, position) {
        return Err(tr("Meine höchste Rolle muss über der des Mitglieds stehen.").into());
    }
    Ok(member)
}

fn outranks(is_owner: bool, own: u16, target: u16) -> bool {
    is_owner || own > target
}

/// Löscht höchstens `count` Nachrichten, die vor `before` geschrieben wurden.
pub async fn clear(
    http: &Http,
    channel: ChannelId,
    actor: &Actor,
    (count, author): (i64, Option<UserId>),
    before: MessageId,
) -> Result<String, String> {
    let count = count.clamp(1, MAX_CLEAR.into()) as usize;
    let query = GetMessages::new().before(before).limit(MAX_CLEAR);
    let messages = channel
        .messages(http, query)
        .await
        .map_err(|e| describe(&e))?;
    let oldest = before.created_at().unix_timestamp() - MAX_AGE_SECS;
    let ids = select(messages.iter().map(Candidate::from), author, oldest, count);

    let audit = actor.audit("clear", "");
    let hint = tr("Angepinnte und über 14 Tage alte Nachrichten bleiben erhalten.");
    let done = match ids.as_slice() {
        [] => {
            return Err(say!(
                "Keine löschbaren Nachrichten gefunden. {hint}"
                    | "No messages to delete found. {hint}"
            ))
        }
        // Die Sammelloeschung verlangt mindestens zwei Nachrichten.
        [id] => http.delete_message(channel, *id, Some(&audit)).await,
        ids => {
            let body = serde_json::json!({ "messages": ids });
            http.delete_messages(channel, &body, Some(&audit)).await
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
