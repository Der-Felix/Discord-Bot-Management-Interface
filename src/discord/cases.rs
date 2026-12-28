//! Kicken, Bannen, Verwarnen und Sperren von Kanälen.

use crate::discord::tr;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serenity::all::{
    CommandInteraction, CommandOptionType, Context, CreateCommand, CreateCommandOption,
    EditChannel, GuildId, PermissionOverwrite, PermissionOverwriteType, Permissions,
    ResolvedOption, RoleId, UserId,
};

use super::{
    describe, finish, int_arg,
    kit::{self, allowed, choices, embed, now, number, text, user, user_arg, Guilds, YELLOW},
    logs,
    moderation::{audit, check_target},
    option,
    privacy::{day, Personal},
    protection::{punish, PUNISHMENTS},
    reply, shorten, slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

const MAX_WARNINGS: usize = 50;
const AUTOMATIC: [(&str, &str); 4] = [
    ("Eine Stunde stummschalten", "timeout"),
    ("Kicken", "kick"),
    ("Bannen", "ban"),
    ("Nichts", "off"),
];

#[derive(Clone, Serialize, Deserialize)]
struct Warning {
    /// Fehlt, wenn dessen Daten gelöscht wurden.
    by: Option<UserId>,
    at: u64,
    reason: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cases {
    warnings: HashMap<UserId, Vec<Warning>>,
    /// Strafe ab so vielen Verwarnungen.
    automatic: Option<(usize, String)>,
}

pub type Data = Guilds<Cases>;

#[derive(Serialize, Deserialize)]
pub struct Form {
    /// Strafe ab so vielen Verwarnungen, 0 = keine.
    after: usize,
    punishment: String,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let rule = store.cases.with(guild, |c| c.automatic.clone());
    let (after, punishment) = rule.unwrap_or((0, "timeout".into()));
    Form { after, punishment }
}

pub fn apply(store: &Store, guild: GuildId, form: Form) -> Result<(), String> {
    if form.after > 20 {
        return Err(tr("Erlaubt sind höchstens 20 Verwarnungen.").into());
    }
    if !PUNISHMENTS.iter().any(|(_, kind)| *kind == form.punishment) {
        return Err(tr("Diese Strafe gibt es nicht.").into());
    }
    let rule = (form.after > 0).then_some((form.after, form.punishment));
    store.cases.with(guild, |c| c.automatic = rule);
    Ok(())
}

impl Personal for Cases {
    fn about(&self, user: UserId) -> Vec<String> {
        let own = self.warnings.get(&user).into_iter().flatten();
        own.map(|w| {
            say!(
                "Verwarnung vom {}: {}" | "Warning from {}: {}",
                day(w.at),
                w.reason
            )
        })
        .collect()
    }

    fn forget(&mut self, user: UserId, all: bool) {
        if all {
            self.warnings.remove(&user);
        }
        let given = self.warnings.values_mut().flatten();
        given
            .filter(|w| w.by == Some(user))
            .for_each(|w| w.by = None);
    }

    fn people(&self) -> Vec<UserId> {
        let by = self.warnings.values().flatten().filter_map(|w| w.by);
        self.warnings.keys().copied().chain(by).collect()
    }
}

impl Guilds<Cases> {
    /// Entfernt Verwarnungen, die älter sind.
    pub fn expire(&self, guild: GuildId, oldest: u64) {
        let old = |w: &Warning| w.at < oldest;
        if self.read(guild, |c| c.warnings.values().flatten().any(old)) {
            self.with(guild, |c| {
                c.warnings
                    .values_mut()
                    .for_each(|all| all.retain(|w| !old(w)));
                c.warnings.retain(|_, all| !all.is_empty());
            });
        }
    }
}

impl Cases {
    /// Neue Anzahl und die fällige Strafe.
    fn warn(&mut self, user: UserId, warning: Warning) -> (usize, Option<String>) {
        let all = self.warnings.entry(user).or_default();
        all.push(warning);
        if all.len() > MAX_WARNINGS {
            all.remove(0);
        }
        let count = all.len();
        let due = self.automatic.as_ref().filter(|(n, _)| count >= *n);
        (count, due.map(|(_, kind)| kind.clone()))
    }
}

fn reason() -> CreateCommandOption {
    text("grund", "Erscheint im Audit-Log", 300).required(false)
}

pub fn definitions() -> Vec<CreateCommand> {
    let member = || user("Betroffenes Mitglied");
    vec![
        slash("kick", "Wirft ein Mitglied vom Server")
            .default_member_permissions(Permissions::KICK_MEMBERS)
            .add_option(member())
            .add_option(reason()),
        slash("ban", "Bannt ein Mitglied")
            .default_member_permissions(Permissions::BAN_MEMBERS)
            .add_option(member())
            .add_option(reason())
            .add_option(
                number("loeschen", "Nachrichten der letzten Tage löschen", 0, 7).required(false),
            ),
        slash("unban", "Hebt einen Bann auf")
            .default_member_permissions(Permissions::BAN_MEMBERS)
            .add_option(text("id", "Nutzer-ID der gebannten Person", 20))
            .add_option(reason()),
        slash("warn", "Verwarnungen mit Verlauf")
            .default_member_permissions(Permissions::MODERATE_MEMBERS)
            .add_option(
                subcommand("add", "Verwarnt ein Mitglied")
                    .add_sub_option(member())
                    .add_sub_option(text("grund", "Wofür", 300)),
            )
            .add_option(
                subcommand("list", "Zeigt die Verwarnungen eines Mitglieds")
                    .add_sub_option(member()),
            )
            .add_option(
                subcommand("remove", "Löscht eine oder alle Verwarnungen")
                    .add_sub_option(member())
                    .add_sub_option(
                        number("nummer", "Nummer aus der Liste, leer = alle", 1, 50)
                            .required(false),
                    ),
            )
            .add_option(
                subcommand(
                    "auto",
                    "Bestraft ab einer Anzahl von Verwarnungen automatisch",
                )
                .add_sub_option(number("anzahl", "Ab so vielen", 1, 20))
                .add_sub_option(choices(text("strafe", "Was passiert", 10), &AUTOMATIC)),
            ),
        slash("slowmode", "Bremst den Kanal")
            .default_member_permissions(Permissions::MANAGE_CHANNELS)
            .add_option(number(
                "sekunden",
                "Pause zwischen Nachrichten, 0 schaltet ab",
                0,
                21_600,
            )),
        slash("lock", "Sperrt diesen Kanal für alle ohne Sonderrechte")
            .default_member_permissions(Permissions::MANAGE_CHANNELS),
        slash("unlock", "Gibt diesen Kanal wieder frei")
            .default_member_permissions(Permissions::MANAGE_CHANNELS),
        slash("nick", "Ändert den Spitznamen eines Mitglieds")
            .default_member_permissions(Permissions::MANAGE_NICKNAMES)
            .add_option(member())
            .add_option(
                option(
                    CommandOptionType::String,
                    "name",
                    "Leer lassen zum Zurücksetzen",
                )
                .max_length(32)
                .required(false),
            ),
    ]
}

fn need(command: &str) -> Permissions {
    match command {
        "kick" => Permissions::KICK_MEMBERS,
        "ban" | "unban" => Permissions::BAN_MEMBERS,
        "warn" => Permissions::MODERATE_MEMBERS,
        "nick" => Permissions::MANAGE_NICKNAMES,
        _ => Permissions::MANAGE_CHANNELS,
    }
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, need(&cmd.data.name)) {
        return reply(ctx, cmd, tr("Dafür fehlt dir das nötige Recht."), true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let result = run(ctx, bot, cmd, guild).await;
    finish(ctx, cmd, result.unwrap_or_else(|text| text)).await
}

async fn run(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> Result<String, String> {
    let options = cmd.data.options();
    let why = audit(cmd, str_arg(&options, "grund"));
    let fail = |e: serenity::Error| describe(&e);
    match cmd.data.name.as_str() {
        "kick" | "ban" | "nick" => {
            let user = user_arg(&options, "mitglied").ok_or(tr("Das Mitglied ist ungültig."))?;
            // Bannen geht auch, wenn die Person den Server schon verlassen hat.
            let gone = cmd.data.name == "ban" && guild.member(ctx, user.id).await.is_err();
            if !gone {
                check_target(ctx, cmd, guild, user.id).await?;
            }
            match cmd.data.name.as_str() {
                "kick" => {
                    guild
                        .kick_with_reason(ctx, user.id, &why)
                        .await
                        .map_err(fail)?;
                    Ok(say!(
                        "👢 {} wurde gekickt." | "👢 {} was kicked.",
                        user.tag()
                    ))
                }
                "ban" => {
                    let days = int_arg(&options, "loeschen").unwrap_or(0).clamp(0, 7) as u8;
                    guild
                        .ban_with_reason(ctx, user.id, days, &why)
                        .await
                        .map_err(fail)?;
                    Ok(say!(
                        "🔨 {} wurde gebannt." | "🔨 {} was banned.",
                        user.tag()
                    ))
                }
                _ => {
                    let edit = serenity::all::EditMember::new()
                        .nickname(str_arg(&options, "name").trim())
                        .audit_log_reason(&why);
                    guild.edit_member(ctx, user.id, edit).await.map_err(fail)?;
                    Ok(tr("Spitzname geändert.").into())
                }
            }
        }
        "unban" => {
            let id = str_arg(&options, "id").trim().parse::<u64>().ok();
            let id = id
                .filter(|i| *i != 0)
                .ok_or(tr("Die Nutzer-ID ist ungültig."))?;
            ctx.http
                .remove_ban(guild, UserId::new(id), Some(&why))
                .await
                .map_err(fail)?;
            Ok(say!(
                "🕊️ <@{id}> ist nicht mehr gebannt." | "🕊️ <@{id}> is no longer banned."
            ))
        }
        "warn" => warn(ctx, bot, cmd, guild).await,
        "slowmode" => {
            let seconds = int_arg(&options, "sekunden").unwrap_or(0).clamp(0, 21_600) as u16;
            let edit = EditChannel::new()
                .rate_limit_per_user(seconds)
                .audit_log_reason(&why);
            cmd.channel_id.edit(ctx, edit).await.map_err(fail)?;
            Ok(match seconds {
                0 => tr("Der Kanal ist nicht mehr gebremst.").into(),
                s => say!(
                    "🐢 Eine Nachricht alle {s} Sekunden." | "🐢 One message every {s} seconds."
                ),
            })
        }
        name => lock(ctx, cmd, guild, name == "lock").await.map_err(fail),
    }
}

/// Ändert nur das Schreibrecht und lässt die übrigen Ausnahmen des Kanals stehen.
async fn lock(
    ctx: &Context,
    cmd: &CommandInteraction,
    guild: GuildId,
    lock: bool,
) -> serenity::Result<String> {
    let everyone = PermissionOverwriteType::Role(RoleId::new(guild.get()));
    let channel = cmd.channel_id.to_channel(ctx).await?.guild();
    let old = channel.and_then(|c| {
        let mut all = c.permission_overwrites.into_iter();
        all.find(|o| o.kind == everyone)
    });
    let (mut allow, mut deny) = old.map_or_else(Default::default, |o| (o.allow, o.deny));
    allow.remove(Permissions::SEND_MESSAGES);
    deny.set(Permissions::SEND_MESSAGES, lock);
    let overwrite = PermissionOverwrite {
        allow,
        deny,
        kind: everyone,
    };
    cmd.channel_id.create_permission(ctx, overwrite).await?;
    Ok(match lock {
        true => tr("🔒 Kanal gesperrt."),
        false => tr("🔓 Kanal wieder frei."),
    }
    .into())
}

async fn warn(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> Result<String, String> {
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    if sub == "auto" {
        let count = int_arg(&options, "anzahl").unwrap_or(3) as usize;
        let kind = str_arg(&options, "strafe");
        let rule = (kind != "off").then(|| (count, kind.to_owned()));
        store.cases.with(guild, |c| c.automatic = rule);
        return Ok(tr("Gespeichert.").into());
    }
    let user = user_arg(&options, "mitglied").ok_or(tr("Das Mitglied ist ungültig."))?;
    match sub {
        "add" => add(ctx, bot, cmd, guild, user.id, &options).await,
        "remove" => {
            let number = int_arg(&options, "nummer").map(|n| n as usize);
            let removed = store.cases.with(guild, |c| match number {
                None => c.warnings.remove(&user.id).is_some(),
                Some(n) => c
                    .warnings
                    .get_mut(&user.id)
                    .filter(|w| n <= w.len())
                    .map(|w| w.remove(n - 1))
                    .is_some(),
            });
            Ok(match removed {
                true => tr("Verwarnung gelöscht."),
                false => tr("Diese Verwarnung gibt es nicht."),
            }
            .into())
        }
        _ => {
            let all = store
                .cases
                .with(guild, |c| c.warnings.get(&user.id).cloned());
            let lines = all
                .unwrap_or_default()
                .into_iter()
                .enumerate()
                .map(|(i, w)| {
                    let by = w.by.map_or("–".into(), |by| format!("<@{by}>"));
                    say!(
                        "{}. <t:{}:d> von {by}: {}" | "{}. <t:{}:d> by {by}: {}",
                        i + 1,
                        w.at,
                        w.reason
                    )
                });
            Ok(match lines.collect::<Vec<_>>().join("\n") {
                t if t.is_empty() => say!(
                    "<@{}> hat keine Verwarnungen." | "<@{}> has no warnings.",
                    user.id
                ),
                t => shorten(
                    &say!(
                        "**Verwarnungen von <@{}>**\n{t}" | "**Warnings of <@{}>**\n{t}",
                        user.id
                    ),
                    2000,
                ),
            })
        }
    }
}

async fn add(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
    user: UserId,
    options: &[ResolvedOption<'_>],
) -> Result<String, String> {
    check_target(ctx, cmd, guild, user).await?;
    let reason = kit::plain(str_arg(options, "grund"), 300);
    let warning = Warning {
        by: Some(cmd.user.id),
        at: now(),
        reason: reason.clone(),
    };
    let (count, due) = bot.store().cases.with(guild, |c| c.warn(user, warning));
    let body = say!(
        "<@{user}> durch <@{}>\n**Grund:** {reason}\nVerwarnung Nr. {count}"
            | "<@{user}> by <@{}>\n**Reason:** {reason}\nWarning no. {count}",
        cmd.user.id
    );
    let entry = embed(tr("⚠️ Verwarnt"), body).colour(YELLOW);
    logs::write(ctx, bot, guild, "moderation", entry).await;

    let server = ctx
        .cache
        .guild(guild)
        .map(|g| g.name.clone())
        .unwrap_or_default();
    let note = kit::message(say!(
        "⚠️ Du wurdest auf **{server}** verwarnt: {reason}"
            | "⚠️ You were warned on **{server}**: {reason}"
    ));
    // Viele erlauben keine Direktnachrichten, das ist kein Fehler.
    let told = user.direct_message(ctx, note).await.is_ok();
    let mut text = say!(
        "⚠️ <@{user}> hat jetzt {count} Verwarnungen." | "⚠️ <@{user}> now has {count} warnings."
    );
    if !told {
        text.push_str(tr(" Die Direktnachricht kam nicht an."));
    }
    if let Some(kind) = due {
        let why = say!("{count} Verwarnungen (automatisch)" | "{count} warnings (automatic)");
        match punish(ctx, guild, user, &kind, &why).await {
            Ok(()) => text.push_str(tr(" Die automatische Strafe wurde ausgeführt.")),
            Err(e) => text.push_str(&say!(
                " Automatische Strafe: {}" | " Automatic penalty: {}",
                describe(&e)
            )),
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_trigger_the_automatic_punishment() {
        let mut cases = Cases::default();
        let user = UserId::new(1);
        let warning = || Warning {
            by: Some(UserId::new(2)),
            at: 0,
            reason: "x".into(),
        };
        assert_eq!(cases.warn(user, warning()), (1, None));
        cases.automatic = Some((3, "kick".into()));
        assert_eq!(cases.warn(user, warning()), (2, None));
        assert_eq!(cases.warn(user, warning()), (3, Some("kick".into())));
        for _ in 0..100 {
            cases.warn(user, warning());
        }
        assert_eq!(cases.warnings[&user].len(), MAX_WARNINGS);
    }
}
