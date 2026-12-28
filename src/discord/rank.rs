//! Was ein Mitglied auf einem Server gerade darf. Danach richtet sich, was ein Gast im
//! Dashboard einstellen kann.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use serenity::all::{GuildId, Http, HttpError, Member, PartialGuild, Permissions, Role, UserId};

use super::{describe, kit::now};
use crate::manager::lock;

/// So lange gilt eine Auskunft von Discord.
const FRESH: Duration = Duration::from_secs(30);
const MAX_KNOWN: usize = 5_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rank {
    owner: bool,
    /// Position der höchsten Rolle.
    top: u16,
    rights: Permissions,
}

impl Rank {
    /// `None`: Das Mitglied verwaltet den Server nicht.
    pub(super) fn of(guild: &PartialGuild, member: &Member) -> Option<Self> {
        let owner = guild.owner_id == member.user.id;
        let everyone = guild.roles.get(&guild.id.everyone_role());
        let own = member.roles.iter().filter_map(|id| guild.roles.get(id));
        let all = everyone.into_iter().chain(own);
        let (mut top, mut rights) = (0, Permissions::empty());
        for role in all {
            top = top.max(role.position);
            rights |= role.permissions;
        }
        // Im Timeout nimmt auch Discord einem Mitglied fast alle Rechte.
        let silenced = member
            .communication_disabled_until
            .is_some_and(|until| until.unix_timestamp() > now() as i64);
        let manages = rights.administrator() || rights.manage_guild() && !silenced;
        (owner || manages).then_some(Self { owner, top, rights })
    }

    /// Wie bei Discord selbst, und nie eine Rolle mit mehr Rechten, als der Gast hat.
    pub(super) fn may_give(&self, role: &Role) -> bool {
        let admin = self.rights.administrator();
        self.owner
            || role.position < self.top
                && (admin || self.rights.manage_roles() && self.rights.contains(role.permissions))
    }

    /// Ob der Gast das auf dem ganzen Server darf.
    pub(super) fn may(&self, need: Permissions) -> bool {
        self.owner || self.rights.administrator() || self.rights.contains(need)
    }

    #[cfg(test)]
    pub(super) fn with(rights: Permissions) -> Self {
        Self {
            owner: false,
            top: 5,
            rights,
        }
    }

    /// Ob der Gast über einem Mitglied steht, dessen höchste Rolle an dieser Stelle steht.
    pub(super) fn is_above(&self, position: u16) -> bool {
        self.owner || self.top > position
    }

    pub async fn fetch(
        http: &Http,
        bot: UserId,
        guild: GuildId,
        user: UserId,
    ) -> Result<Option<Self>, String> {
        type Known = HashMap<(UserId, GuildId, UserId), (Instant, Option<Rank>)>;
        static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
        let key = (bot, guild, user);
        let known = lock(&KNOWN).as_ref().and_then(|all| all.get(&key).copied());
        if let Some((_, rank)) = known.filter(|(at, _)| at.elapsed() < FRESH) {
            return Ok(rank);
        }
        let rank = match http.get_member(guild, user).await {
            Ok(member) => {
                let guild = http.get_guild(guild).await.map_err(|e| describe(&e))?;
                Self::of(&guild, &member)
            }
            // Hat den Server verlassen.
            Err(serenity::Error::Http(HttpError::UnsuccessfulRequest(e)))
                if e.status_code.as_u16() == 404 =>
            {
                None
            }
            Err(e) => return Err(describe(&e)),
        };
        let mut all = lock(&KNOWN);
        let all = all.get_or_insert_default();
        if all.len() >= MAX_KNOWN {
            all.retain(|_, (at, _)| at.elapsed() < FRESH);
        }
        if all.len() < MAX_KNOWN {
            all.insert(key, (Instant::now(), rank));
        }
        Ok(rank)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use serde_json::{json, Value};

    use super::*;

    const MANAGE_GUILD: u64 = 1 << 5;
    const MANAGE_ROLES: u64 = 1 << 28;
    const ADMIN: u64 = 1 << 3;
    const BAN: u64 = 1 << 2;

    pub fn role(id: u64, position: u16, rights: u64) -> Value {
        json!({"id": id.to_string(), "name": format!("rolle-{id}"), "position": position,
               "permissions": rights.to_string(), "color": 0, "colors": {"primary_color": 0}, "hoist": false, "managed": false,
               "mentionable": false, "flags": 0})
    }

    fn rank(user: u64, own: &[u64], timeout: Option<&str>) -> Option<Rank> {
        let guild: PartialGuild = serde_json::from_value(json!({
            "id": "1", "name": "Test", "owner_id": "7", "afk_timeout": 300,
            "verification_level": 0, "default_message_notifications": 0,
            "explicit_content_filter": 0, "mfa_level": 0, "system_channel_flags": 0,
            "premium_tier": 0, "preferred_locale": "de", "nsfw_level": 0,
            "premium_progress_bar_enabled": false, "features": [], "emojis": [], "stickers": [],
            "roles": [role(1, 0, 1 << 10), role(2, 5, MANAGE_GUILD),
                      role(3, 6, MANAGE_GUILD | MANAGE_ROLES), role(4, 9, ADMIN)],
        }))
        .unwrap();
        let member = json!({
            "user": {"id": user.to_string(), "username": "x", "discriminator": "0"},
            "roles": own.iter().map(u64::to_string).collect::<Vec<_>>(),
            "joined_at": "2024-01-01T00:00:00Z", "deaf": false, "mute": false, "flags": 0,
            "guild_id": "1", "communication_disabled_until": timeout,
        });
        Rank::of(&guild, &serde_json::from_value(member).unwrap())
    }

    fn gives(rank: Option<Rank>, position: u16, rights: u64) -> bool {
        let role = serde_json::from_value(role(50, position, rights)).unwrap();
        rank.unwrap().may_give(&role)
    }

    #[test]
    fn only_managers_get_a_rank() {
        assert!(rank(8, &[], None).is_none());
        assert!(rank(8, &[2], None).is_some());
        assert!(rank(8, &[4], None).is_some());
        assert!(rank(7, &[], None).is_some(), "Besitzer ohne Rolle");
        assert!(rank(8, &[99], None).is_none(), "gelöschte Rolle");
        let later = Some("2999-01-01T00:00:00Z");
        assert!(rank(8, &[2], later).is_none());
        assert!(rank(8, &[2], Some("2020-01-01T00:00:00Z")).is_some());
        assert!(rank(7, &[], later).is_some());
    }

    #[test]
    fn nobody_can_give_more_than_they_have() {
        // „Server verwalten“ allein reicht für keine Rolle.
        assert!(!gives(rank(8, &[2], None), 1, 0));
        let roles = rank(8, &[3], None);
        assert!(gives(roles, 5, 0));
        assert!(gives(roles, 5, MANAGE_GUILD));
        assert!(!gives(roles, 6, 0), "gleich hoch");
        assert!(!gives(roles, 5, BAN), "mehr Rechte als der Gast");
        assert!(!gives(roles, 5, ADMIN));
        let admin = rank(8, &[4], None);
        assert!(gives(admin, 8, ADMIN));
        assert!(!gives(admin, 9, 0));
        assert!(gives(rank(7, &[], None), 100, ADMIN));
    }
}
