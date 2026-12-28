//! Rollen auf Zeit: Eine Rolle verschwindet von selbst wieder, auch nach einem Neustart.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serenity::all::{
    CommandInteraction, Context, CreateCommand, GuildId, Http, HttpError, Member, Permissions,
    RoleId, UserId,
};

use super::{
    describe, finish,
    kit::{
        self, allowed, embed, now, number, role, role_arg, seconds, text, user, user_arg, Guilds,
    },
    moderation::Actor,
    privacy::{day, Personal},
    reply,
    settings::Places,
    slash, str_arg, sub_args, subcommand, tr, Store,
};
use crate::{journal, manager::Bot};

const DAY: u64 = 86_400;
const MIN: u64 = 60;
const MAX: u64 = 365 * DAY;
/// So viele Mitglieder je Server gleichzeitig.
const MAX_PEOPLE: usize = 5_000;
const MAX_EACH: usize = 10;
/// So viele Rollen nimmt der Bot je Minute zurück, damit andere Aufgaben nicht warten.
const MAX_ROUND: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Grant {
    role: RoleId,
    until: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TempRoles {
    all: HashMap<UserId, Vec<Grant>>,
    /// Bekommen neue Mitglieder für so viele Tage.
    join: Option<(RoleId, u32)>,
}

pub type Data = Guilds<TempRoles>;

#[derive(Serialize, Deserialize)]
pub struct Form {
    role: Option<RoleId>,
    days: u32,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let join = store.temproles.read(guild, |t| t.join);
    Form {
        role: join.map(|(role, _)| role),
        days: join.map_or(7, |(_, days)| days),
    }
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    places.assignable(form.role)?;
    if !(1..=365).contains(&form.days) {
        return Err(tr("Erlaubt sind 1 bis 365 Tage.").into());
    }
    store
        .temproles
        .with(guild, |t| t.join = form.role.map(|role| (role, form.days)));
    Ok(())
}

impl Personal for TempRoles {
    fn about(&self, user: UserId) -> Vec<String> {
        let own = self.all.get(&user).into_iter().flatten();
        own.map(|g| {
            say!(
                "Rolle <@&{}> auf Zeit, bis {}" | "Role <@&{}> for a limited time, until {}",
                g.role,
                day(g.until)
            )
        })
        .collect()
    }

    /// Bliebe das Ende auf Wunsch weg, behielte jemand so die Rolle für immer.
    fn forget(&mut self, user: UserId, all: bool) {
        if all {
            self.all.remove(&user);
        }
    }

    fn people(&self) -> Vec<UserId> {
        self.all.keys().copied().collect()
    }
}

impl TempRoles {
    fn has(&self, user: UserId, role: RoleId) -> bool {
        let own = self.all.get(&user).into_iter().flatten();
        own.into_iter().any(|g| g.role == role)
    }

    /// Ob dafür noch Platz ist. Eine laufende Rolle bekommt nur ein neues Ende.
    fn has_room(&self, user: UserId, role: RoleId) -> bool {
        match self.all.get(&user) {
            Some(own) => own.len() < MAX_EACH || self.has(user, role),
            None => self.all.len() < MAX_PEOPLE,
        }
    }

    fn add(&mut self, user: UserId, role: RoleId, until: u64) {
        let own = self.all.entry(user).or_default();
        own.retain(|g| g.role != role);
        own.push(Grant { role, until });
    }

    fn drop(&mut self, user: UserId, role: RoleId) -> bool {
        let Some(own) = self.all.get_mut(&user) else {
            return false;
        };
        let before = own.len();
        own.retain(|g| g.role != role);
        let gone = own.len() < before;
        if own.is_empty() {
            self.all.remove(&user);
        }
        gone
    }

    fn due(&self, now: u64) -> Vec<(UserId, Grant)> {
        let each = self.all.iter();
        let each = each.flat_map(|(user, own)| own.iter().map(|g| (*user, *g)));
        let mut due: Vec<_> = each.filter(|(_, g)| g.until <= now).collect();
        due.sort_by_key(|(user, g)| (g.until, *user));
        due
    }
}

pub fn length_of(text: &str) -> Result<u64, String> {
    seconds(text)
        .filter(|s| (MIN..=MAX).contains(s))
        .ok_or_else(|| {
            tr("Schreib die Dauer als `30m`, `2h`, `3d` oder `1w`, höchstens ein Jahr.").into()
        })
}

/// Gibt die Rolle. Ob `actor` sie geben darf und wie hoch sie steht, prüft `check_role`.
pub async fn give(
    http: &Http,
    store: &Store,
    guild: GuildId,
    actor: &Actor,
    member: &Member,
    role: RoleId,
    seconds: u64,
) -> Result<String, String> {
    let user = member.user.id;
    let known = store.temproles.read(guild, |t| t.has(user, role));
    if member.roles.contains(&role) && !known {
        return Err(say!(
            "<@{user}> hat <@&{role}> schon dauerhaft."
                | "<@{user}> already has <@&{role}> for good."
        ));
    }
    if !store.temproles.read(guild, |t| t.has_room(user, role)) {
        return Err(tr("Es laufen schon zu viele Rollen auf Zeit.").into());
    }
    let why = actor.audit("temprole", "");
    http.add_member_role(guild, user, role, Some(&why))
        .await
        .map_err(|e| describe(&e))?;
    let until = now() + seconds;
    store.temproles.with(guild, |t| t.add(user, role, until));
    Ok(say!(
        "⏳ <@{user}> hat <@&{role}> bis <t:{until}:f>."
            | "⏳ <@{user}> has <@&{role}> until <t:{until}:f>."
    ))
}

/// Jemand hat die Rolle von Hand gegeben oder genommen, die Zeit zählt nicht mehr.
pub fn forget_role(store: &Store, guild: GuildId, user: UserId, role: RoleId) {
    if store.temproles.read(guild, |t| t.has(user, role)) {
        store.temproles.with(guild, |t| t.drop(user, role));
    }
}

pub fn definition() -> CreateCommand {
    slash("temprole", "Rollen auf Zeit")
        .default_member_permissions(Permissions::MANAGE_ROLES)
        .add_option(
            subcommand("add", "Gibt eine Rolle für eine Weile")
                .add_sub_option(user("Wer die Rolle bekommt"))
                .add_sub_option(role("Welche Rolle"))
                .add_sub_option(text("dauer", "Zum Beispiel 30m, 2h, 3d oder 1w", 20)),
        )
        .add_option(
            subcommand("end", "Nimmt eine Rolle auf Zeit sofort zurück")
                .add_sub_option(user("Wessen Rolle"))
                .add_sub_option(role("Welche Rolle")),
        )
        .add_option(subcommand("list", "Zeigt alle Rollen auf Zeit"))
        .add_option(
            subcommand("join", "Gibt allen neuen Mitgliedern eine Rolle auf Zeit")
                .add_sub_option(role("Leer lassen zum Abschalten").required(false))
                .add_sub_option(number("tage", "Wie lange, Standard: 7", 1, 365).required(false)),
        )
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MANAGE_ROLES) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Rollen verwalten“."), true).await;
    }
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    let role = role_arg(&options, "rolle");
    if sub == "list" {
        return kit::show(ctx, cmd, list(&store, guild), true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    if let Some(role) = role {
        if let Err(text) = super::reaction::check_role(ctx, cmd, guild, role).await {
            return finish(ctx, cmd, text).await;
        }
    }
    let target = user_arg(&options, "mitglied").map(|u| u.id);
    let result = match (sub, target, role) {
        ("join", _, role) => {
            let days = super::int_arg(&options, "tage").unwrap_or(7).clamp(1, 365) as u32;
            store
                .temproles
                .with(guild, |t| t.join = role.map(|r| (r.id, days)));
            Ok(match role {
                Some(r) => say!(
                    "Neue Mitglieder bekommen <@&{}> für {days} Tage."
                        | "New members get <@&{}> for {days} days.",
                    r.id
                ),
                None => tr("Neue Mitglieder bekommen keine Rolle auf Zeit mehr.").into(),
            })
        }
        ("add", Some(user), Some(role)) => {
            match (
                length_of(str_arg(&options, "dauer")),
                ctx.http.get_member(guild, user).await,
            ) {
                (Err(text), _) => Err(text),
                (_, Err(e)) => Err(describe(&e)),
                (Ok(seconds), Ok(member)) => {
                    let actor = Actor::of(cmd);
                    give(&ctx.http, &store, guild, &actor, &member, role.id, seconds).await
                }
            }
        }
        (_, Some(user), Some(role)) => {
            match store.temproles.with(guild, |t| t.drop(user, role.id)) {
                false => Err(tr("Diese Rolle auf Zeit gibt es nicht.").into()),
                true => {
                    let why = Actor::of(cmd).audit("temprole", "");
                    let done = ctx
                        .http
                        .remove_member_role(guild, user, role.id, Some(&why));
                    match done.await {
                        Ok(()) => Ok(say!(
                            "<@{user}> hat <@&{}> nicht mehr." | "<@{user}> no longer has <@&{}>.",
                            role.id
                        )),
                        Err(e) => Err(describe(&e)),
                    }
                }
            }
        }
        _ => Err(tr("Das Mitglied ist ungültig.").into()),
    };
    finish(ctx, cmd, result.unwrap_or_else(|text| text)).await
}

fn list(store: &Store, guild: GuildId) -> serenity::all::CreateEmbed {
    let own = store.temproles.get(guild);
    let all = own.due(u64::MAX);
    let lines = all
        .iter()
        .take(30)
        .map(|(user, g)| format!("<@{user}> · <@&{}> · <t:{}:R>", g.role, g.until));
    let mut body = lines.collect::<Vec<_>>().join("\n");
    if all.len() > 30 {
        body.push_str(&say!("\n+{} weitere" | "\n+{} more", all.len() - 30));
    }
    if body.is_empty() {
        body = tr("Gerade hat niemand eine Rolle auf Zeit.").into();
    }
    if let Some((role, days)) = own.join {
        body.push_str(&say!(
            "\n\nNeue Mitglieder: <@&{role}> für {days} Tage"
                | "\n\nNew members: <@&{role}> for {days} days"
        ));
    }
    embed(tr("⏳ Rollen auf Zeit"), body)
}

/// Neue bekommen ihre Rolle, Zurückgekehrte die, die noch läuft.
pub async fn on_join(ctx: &Context, bot: &Bot, member: &Member) {
    let (guild, user) = (member.guild_id, member.user.id);
    let store = bot.store();
    let now = now();
    let (mut all, join) = store.temproles.read(guild, |t| {
        (t.all.get(&user).cloned().unwrap_or_default(), t.join)
    });
    all.retain(|g| g.until > now);
    if let Some((role, days)) = join.filter(|_| !member.user.bot && all.is_empty()) {
        let until = now + u64::from(days) * DAY;
        if store.temproles.read(guild, |t| t.has_room(user, role)) {
            // Erst merken: Eine Rolle ohne Ende wäre schlimmer als ein Ende ohne Rolle.
            store.temproles.with(guild, |t| t.add(user, role, until));
            all.push(Grant { role, until });
        } else {
            tracing::warn!(bot = %bot.id, "Zu viele Rollen auf Zeit, ein neues Mitglied bekam keine.");
        }
    }
    for g in all {
        let why = Some(tr("Rolle auf Zeit"));
        let done = ctx.http.add_member_role(guild, user, g.role, why).await;
        journal::tell("temproles", "Rolle auf Zeit geben", done);
    }
}

/// Mitglied, Rolle oder Konto gibt es nicht mehr.
fn is_gone(e: &serenity::Error) -> bool {
    match e {
        serenity::Error::Http(HttpError::UnsuccessfulRequest(r)) => r.status_code.as_u16() == 404,
        _ => false,
    }
}

pub async fn on_minute(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    let now = now();
    let mut left = MAX_ROUND;
    for guild in store.temproles.ids() {
        let due = store.temproles.read(guild, |t| t.due(now));
        for (user, g) in due.into_iter().take(left) {
            left -= 1;
            let why = Some(tr("Rolle auf Zeit ist abgelaufen"));
            let done = ctx.http.remove_member_role(guild, user, g.role, why).await;
            let over = match &done {
                Ok(()) => true,
                // Einen Tag lang noch einmal versuchen, etwa bis der Bot wieder darüber steht.
                Err(e) => is_gone(e) || g.until + DAY < now && is_refused(e),
            };
            journal::tell("temproles", "Rolle auf Zeit zurücknehmen", done);
            if over {
                store.temproles.with(guild, |t| t.drop(user, g.role));
            }
        }
    }
}

fn is_refused(e: &serenity::Error) -> bool {
    matches!(
        e,
        serenity::Error::Http(HttpError::UnsuccessfulRequest(r)) if r.status_code.as_u16() == 403
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_end_in_order_and_can_be_extended() {
        let (a, b) = (UserId::new(1), UserId::new(2));
        let (x, y) = (RoleId::new(10), RoleId::new(11));
        let mut t = TempRoles::default();
        t.add(a, x, 100);
        t.add(a, y, 300);
        t.add(b, x, 50);
        assert!(t.due(49).is_empty());
        let due: Vec<_> = t.due(100).iter().map(|(u, g)| (*u, g.role)).collect();
        assert_eq!(due, [(b, x), (a, x)]);
        t.add(a, x, 500);
        assert_eq!(t.due(100).len(), 1);
        assert_eq!(t.due(u64::MAX).len(), 3);
        assert!(t.drop(b, x) && !t.drop(b, x));
        assert_eq!(t.people(), [a]);
        // Auf eigenen Wunsch bleibt das Ende gemerkt, sonst wäre die Rolle für immer.
        t.forget(a, false);
        assert_eq!(t.about(a).len(), 2);
        t.forget(a, true);
        assert!(t.about(a).is_empty());
    }

    #[test]
    fn there_is_a_limit_for_each_member() {
        let mut t = TempRoles::default();
        let a = UserId::new(1);
        for n in 1..=MAX_EACH as u64 {
            assert!(t.has_room(a, RoleId::new(n)));
            t.add(a, RoleId::new(n), 5);
        }
        assert!(!t.has_room(a, RoleId::new(99)));
        assert!(t.has_room(a, RoleId::new(1)), "nur ein neues Ende");
        assert!(t.has_room(UserId::new(2), RoleId::new(99)));
    }

    #[test]
    fn durations_have_limits() {
        assert_eq!(length_of("2h"), Ok(7200));
        assert_eq!(length_of("1w"), Ok(7 * DAY));
        for bad in ["", "30s", "366d", "bald", "99999999999999999999d"] {
            assert!(length_of(bad).is_err(), "{bad}");
        }
    }
}
