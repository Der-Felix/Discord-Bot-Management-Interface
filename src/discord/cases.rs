//! Kicken, Bannen, Verwarnen und Sperren von Kanälen.

use crate::discord::tr;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, CommandInteraction, CommandOptionType, Context, CreateCommand, CreateCommandOption,
    EditChannel, EditMember, GuildId, Http, Member, PermissionOverwrite, PermissionOverwriteType,
    Permissions, RoleId, UserId,
};

use super::{
    describe, finish, int_arg,
    kit::{self, allowed, choices, embed, now, number, text, user, user_arg, Guilds, YELLOW},
    logs,
    moderation::{check_target, Actor},
    option,
    privacy::{day, Personal},
    protection::{punish, right, PUNISHMENTS},
    reply,
    settings::Places,
    setup::lacking,
    shorten, slash, str_arg, sub_args, subcommand, Store,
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
    /// Name des Kontos, wenn die Verwarnung aus dem Dashboard kommt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    account: Option<String>,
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

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    if form.after > 20 {
        return Err(tr("Erlaubt sind höchstens 20 Verwarnungen.").into());
    }
    if !PUNISHMENTS.iter().any(|(_, kind)| *kind == form.punishment) {
        return Err(tr("Diese Strafe gibt es nicht.").into());
    }
    let rule = (form.after > 0).then_some((form.after, form.punishment));
    if let Some((_, kind)) = &rule {
        if store.cases.with(guild, |c| c.automatic != rule) {
            places.may(right(kind))?;
        }
    }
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
    let reason = str_arg(&options, "grund");
    let on = Scene {
        http: &ctx.http,
        me: ctx.cache.current_user().id,
        guild,
        actor: &Actor::of(cmd),
    };
    let target = || {
        let user = user_arg(&options, "mitglied").ok_or(tr("Das Mitglied ist ungültig."));
        user.map(|u| u.id)
    };
    match cmd.data.name.as_str() {
        "kick" => on.kick(target()?, reason).await,
        "ban" => {
            let days = int_arg(&options, "loeschen").unwrap_or(0);
            on.ban(target()?, days, reason).await
        }
        "nick" => on.nick(target()?, str_arg(&options, "name")).await,
        "unban" => {
            let id = str_arg(&options, "id").trim().parse::<u64>().ok();
            let id = id
                .filter(|i| *i != 0 && *i != u64::MAX)
                .ok_or(tr("Die Nutzer-ID ist ungültig."))?;
            on.unban(UserId::new(id), reason).await
        }
        "warn" => warn(ctx, bot, cmd, &on).await,
        "slowmode" => {
            let seconds = int_arg(&options, "sekunden").unwrap_or(0);
            on.slowmode(cmd.channel_id, seconds).await
        }
        name => on.lock(cmd.channel_id, name == "lock").await,
    }
}

/// Wer auf welchem Server etwas tut. Auch das Dashboard handelt hierüber.
pub struct Scene<'a> {
    pub http: &'a Http,
    /// Der Bot selbst.
    pub me: UserId,
    pub guild: GuildId,
    pub actor: &'a Actor,
}

fn fail(e: serenity::Error) -> String {
    describe(&e)
}

impl Scene<'_> {
    pub async fn check(&self, user: UserId) -> Result<Member, String> {
        check_target(self.http, self.me, self.guild, self.actor, user).await
    }

    pub async fn kick(&self, user: UserId, reason: &str) -> Result<String, String> {
        let member = self.check(user).await?;
        let why = self.actor.audit("kick", reason);
        let done = self.http.kick_member(self.guild, user, Some(&why)).await;
        done.map_err(fail)?;
        Ok(say!(
            "👢 {} wurde gekickt." | "👢 {} was kicked.",
            member.user.tag()
        ))
    }

    pub async fn ban(&self, user: UserId, days: i64, reason: &str) -> Result<String, String> {
        // Bannen geht auch, wenn die Person den Server schon verlassen hat.
        let is_gone = match self.http.get_member(self.guild, user).await {
            Ok(_) => false,
            Err(serenity::Error::Http(e)) if e.status_code().is_some_and(|s| s == 404) => true,
            Err(e) => return Err(fail(e)),
        };
        let name = match is_gone {
            true => format!("<@{user}>"),
            false => self.check(user).await?.user.tag(),
        };
        let why = self.actor.audit("ban", reason);
        let days = days.clamp(0, 7) as u8;
        let done = self.http.ban_user(self.guild, user, days, Some(&why)).await;
        done.map_err(fail)?;
        Ok(say!("🔨 {name} wurde gebannt." | "🔨 {name} was banned."))
    }

    pub async fn unban(&self, user: UserId, reason: &str) -> Result<String, String> {
        let why = self.actor.audit("unban", reason);
        let done = self.http.remove_ban(self.guild, user, Some(&why)).await;
        done.map_err(fail)?;
        Ok(say!(
            "🕊️ <@{user}> ist nicht mehr gebannt." | "🕊️ <@{user}> is no longer banned."
        ))
    }

    pub async fn nick(&self, user: UserId, name: &str) -> Result<String, String> {
        self.check(user).await?;
        let why = self.actor.audit("nick", "");
        let edit = EditMember::new()
            .nickname(name.trim())
            .audit_log_reason(&why);
        let done = self.guild.edit_member(self.http, user, edit).await;
        done.map_err(fail)?;
        Ok(tr("Spitzname geändert.").into())
    }

    pub async fn slowmode(&self, channel: ChannelId, seconds: i64) -> Result<String, String> {
        let seconds = seconds.clamp(0, 21_600) as u16;
        let why = self.actor.audit("slowmode", "");
        let edit = EditChannel::new()
            .rate_limit_per_user(seconds)
            .audit_log_reason(&why);
        channel.edit(self.http, edit).await.map_err(fail)?;
        Ok(match seconds {
            0 => tr("Der Kanal ist nicht mehr gebremst.").into(),
            s => say!("🐢 Eine Nachricht alle {s} Sekunden." | "🐢 One message every {s} seconds."),
        })
    }

    /// Ändert nur das Schreibrecht und lässt die übrigen Ausnahmen des Kanals stehen.
    pub async fn lock(&self, channel: ChannelId, lock: bool) -> Result<String, String> {
        let everyone = PermissionOverwriteType::Role(RoleId::new(self.guild.get()));
        let found = self.http.get_channel(channel).await.map_err(fail)?.guild();
        let old = found.and_then(|c| {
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
        let done = channel.create_permission(self.http, overwrite).await;
        done.map_err(fail)?;
        Ok(match lock {
            true => tr("🔒 Kanal gesperrt."),
            false => tr("🔓 Kanal wieder frei."),
        }
        .into())
    }

    /// Verwarnt, schreibt ins Protokoll, sagt es dem Mitglied und straft, wenn es genug sind.
    pub async fn warn(
        &self,
        bot: &Bot,
        server: &str,
        user: UserId,
        reason: &str,
    ) -> Result<String, String> {
        self.check(user).await?;
        let (http, guild, actor) = (self.http, self.guild, self.actor);
        let reason = kit::plain(reason, 300);
        let warning = Warning {
            by: actor.id,
            account: actor.account_name(),
            at: now(),
            reason: reason.clone(),
        };
        let (count, due) = bot.store().cases.with(guild, |c| c.warn(user, warning));
        let body = say!(
            "<@{user}> durch {}\n**Grund:** {reason}\nVerwarnung Nr. {count}"
                | "<@{user}> by {}\n**Reason:** {reason}\nWarning no. {count}",
            actor.shown()
        );
        let entry = embed(tr("⚠️ Verwarnt"), body).colour(YELLOW);
        logs::write(http, bot, guild, "moderation", entry).await;

        let note = kit::message(say!(
            "⚠️ Du wurdest auf **{server}** verwarnt: {reason}"
                | "⚠️ You were warned on **{server}**: {reason}"
        ));
        // Viele erlauben keine Direktnachrichten, das ist kein Fehler.
        let told = user.direct_message(http, note).await.is_ok();
        let mut text = say!(
            "⚠️ <@{user}> hat jetzt {count} Verwarnungen."
                | "⚠️ <@{user}> now has {count} warnings."
        );
        if !told {
            text.push_str(tr(" Die Direktnachricht kam nicht an."));
        }
        if let Some(kind) = due {
            let why = say!("{count} Verwarnungen (automatisch)" | "{count} warnings (automatic)");
            match punish(http, guild, user, &kind, &why).await {
                Ok(()) => text.push_str(tr(" Die automatische Strafe wurde ausgeführt.")),
                Err(e) => text.push_str(&say!(
                    " Automatische Strafe: {}" | " Automatic penalty: {}",
                    describe(&e)
                )),
            }
        }
        Ok(text)
    }
}

async fn warn(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    on: &Scene<'_>,
) -> Result<String, String> {
    let guild = on.guild;
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    if sub == "auto" {
        let count = int_arg(&options, "anzahl").unwrap_or(3) as usize;
        let kind = str_arg(&options, "strafe");
        if kind != "off" && !allowed(cmd, right(kind)) {
            return Err(lacking(right(kind)));
        }
        let rule = (kind != "off").then(|| (count, kind.to_owned()));
        store.cases.with(guild, |c| c.automatic = rule);
        return Ok(tr("Gespeichert.").into());
    }
    let user = user_arg(&options, "mitglied").ok_or(tr("Das Mitglied ist ungültig."))?;
    match sub {
        "add" => {
            let server = ctx.cache.guild(guild).map(|g| g.name.clone());
            let server = server.unwrap_or_default();
            let reason = str_arg(&options, "grund");
            on.warn(bot, &server, user.id, reason).await
        }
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
                    let by = w.by.map(|by| format!("<@{by}>")).or(w.account);
                    let by = by.unwrap_or_else(|| "–".into());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_trigger_the_automatic_punishment() {
        let mut cases = Cases::default();
        let user = UserId::new(1);
        let warning = || Warning {
            by: Some(UserId::new(2)),
            account: None,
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
