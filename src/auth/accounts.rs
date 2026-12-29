//! Benutzerverwaltung: Einladungen, Rechte je Bot und der Verlauf der Aenderungen.

use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::{types::Type, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use super::{
    add_account, add_session, check_name, groups, id, invalid, key, mails, personal, random,
    second, sessions, set_password, Auth, Denied, Result, Who,
};
use crate::discord::kit::now;

/// So viele eigene Bots darf ein Admin einem Konto hoechstens erlauben.
pub const MAX_OWN_BOTS: u32 = 1000;
const MAX_ACCOUNTS: i64 = 10_000;
const MAX_INVITES: i64 = 1000;
const MAX_HISTORY: i64 = 10_000;
/// Anmeldungen, Konten und Rechte.
const MAX_HISTORY_ACCOUNTS: i64 = 50_000;
/// So lange zaehlt dieselbe Aenderung an einem Bot als eine, in Sekunden.
const SAME: i64 = 600;
/// Neue Namen je Stunde und Konto.
const MAX_RENAMES: u32 = 5;
const NEW_PASSWORD: u64 = 86_400;
const FORGOTTEN: u64 = 30 * 60;
const HOUR: u64 = 3600;
const DAY: i64 = 86_400;
/// Laenger gelten Einladungen nicht.
const MAX_HOURS: u32 = 30 * 24;
const MAX_USES: u32 = 100;
/// Laengste Laufzeit eines befristeten Kontos in Tagen.
const MAX_DAYS: u32 = 3650;
/// So lange steht im Verlauf, von wo eine Aenderung kam, und so lange bleibt sie selbst.
const KEEP_SOURCE: i64 = 90 * 86_400;
const KEEP_HISTORY: i64 = 365 * 86_400;

/// Was ein Konto mit einem Bot darf. Jede Stufe enthaelt die davor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Status und Einstellungen sehen.
    View = 1,
    /// Starten, stoppen und einstellen.
    Edit = 2,
    /// Dazu Token, API-Schluessel, Freigaben und Loeschen.
    Owner = 3,
}

pub(super) fn read_level(row: &rusqlite::Row, column: usize) -> rusqlite::Result<Level> {
    Ok(match row.get(column)? {
        1 => Level::View,
        2 => Level::Edit,
        3 => Level::Owner,
        other => {
            let text = format!("unbekannte Stufe {other}").into();
            return Err(rusqlite::Error::FromSqlConversionFailure(
                column,
                Type::Integer,
                text,
            ));
        }
    })
}

pub(super) fn level(db: &Connection, account: &str, bot: &str) -> Result<Option<Level>> {
    let mut query = db.prepare_cached(
        "SELECT level FROM rights WHERE account = ?1 AND bot = ?2
         UNION ALL
         SELECT level FROM group_rights JOIN members USING (grp)
         WHERE account = ?1 AND bot IN (?2, '*')
         ORDER BY level DESC LIMIT 1",
    )?;
    let level = query.query_row([account, bot], |r| read_level(r, 0));
    Ok(level.optional()?)
}

/// Was ein Konto mit welchen Bots darf, auch durch seine Gruppen.
#[derive(Debug, Default)]
pub struct Rights {
    /// Gilt fuer alle Bots, auch fuer kuenftige.
    all: Option<Level>,
    bots: HashMap<String, Level>,
}

impl Rights {
    pub fn of(&self, bot: &str) -> Option<Level> {
        self.bots.get(bot).copied().max(self.all)
    }
}

#[derive(Debug, Serialize)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub admin: bool,
    /// Erlaubte eigene Bots.
    pub bots: u32,
    /// Vorhandene eigene Bots.
    pub own: u32,
    /// Bots anderer Leute.
    pub shared: u32,
    /// Das Konto wartet auf ein neues Passwort.
    pub locked: bool,
    /// Hat einen zweiten Faktor: Codes aus einer App oder einen Passkey.
    pub second: bool,
    /// Bestaetigte Adresse. Die sehen nur Admins.
    pub mail: Option<String>,
    pub disabled: bool,
    pub expires: Option<i64>,
    pub seen: i64,
    pub groups: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Invite {
    pub id: String,
    pub admin: bool,
    pub bots: u32,
    pub expires: i64,
    /// So oft gilt der Link noch.
    pub uses: u32,
    /// Sekunden, nach denen ein Konto daraus wieder ablaeuft.
    pub lasts: Option<i64>,
    pub mail: Option<String>,
    /// Wer eingeladen hat.
    pub by: Option<String>,
    pub groups: Vec<String>,
}

/// Alles, was sich an einem Konto einstellen laesst.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewRights {
    pub admin: bool,
    pub bots: u32,
    #[serde(default)]
    pub groups: BTreeSet<String>,
    #[serde(default)]
    pub disabled: bool,
    /// Zeitpunkt, ab dem das Konto nicht mehr geht.
    #[serde(default)]
    pub expires: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewInvite {
    pub admin: bool,
    pub bots: u32,
    #[serde(default)]
    pub groups: BTreeSet<String>,
    /// So lange gilt der Link.
    #[serde(default = "week")]
    pub hours: u32,
    #[serde(default = "once")]
    pub uses: u32,
    /// Tage, nach denen das Konto wieder ablaeuft.
    #[serde(default)]
    pub days: Option<u32>,
    /// Schickt den Link an diese Adresse, statt ihn anzuzeigen.
    #[serde(default)]
    pub mail: Option<String>,
}

fn week() -> u32 {
    7 * 24
}

fn once() -> u32 {
    1
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub at: i64,
    pub who: String,
    pub bot: String,
    pub what: String,
    pub source: String,
}

impl Auth {
    /// Admins, die nur ein Passwort schuetzt.
    pub async fn weak_admins(&self) -> Result<Vec<String>> {
        self.db(|db| {
            let mut query = db.prepare_cached(
                "SELECT name FROM accounts a WHERE admin = 1 AND disabled = 0
                 AND coalesce(expires, ?1 + 1) > ?1
                 AND NOT EXISTS (SELECT 1 FROM second WHERE account = a.id AND active = 1)
                 AND NOT EXISTS (SELECT 1 FROM passkeys WHERE account = a.id) ORDER BY key",
            )?;
            let all = query.query_map([now() as i64], |r| r.get(0))?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    pub async fn accounts(&self) -> Result<Vec<Account>> {
        self.db(|db| {
            let mut query = db.prepare_cached(
                "SELECT id, name, admin, bots, hash IS NULL,
                 (SELECT count(*) FROM rights WHERE account = id AND level = 3),
                 (SELECT count(*) FROM rights WHERE account = id AND level < 3),
                 EXISTS (SELECT 1 FROM second WHERE account = accounts.id AND active = 1)
                 OR EXISTS (SELECT 1 FROM passkeys WHERE account = accounts.id),
                 mail, disabled, expires, seen
                 FROM accounts ORDER BY key",
            )?;
            let mut groups = groups::lists(db, "SELECT account, grp FROM members")?;
            let all = query.query_map([], |r| {
                Ok(Account {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    admin: r.get(2)?,
                    bots: r.get(3)?,
                    locked: r.get(4)?,
                    own: r.get(5)?,
                    shared: r.get(6)?,
                    second: r.get(7)?,
                    mail: r.get(8)?,
                    disabled: r.get(9)?,
                    expires: r.get(10)?,
                    seen: r.get(11)?,
                    groups: groups.remove(&r.get::<_, String>(0)?).unwrap_or_default(),
                })
            })?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Offene Einladungen, ohne die Links fuer ein neues Passwort.
    pub async fn invites(&self) -> Result<Vec<Invite>> {
        self.db(|db| {
            let mut query = db.prepare_cached(
                "SELECT i.id, i.admin, i.bots, i.expires, i.uses, i.lasts, i.mail, a.name
                 FROM invites i LEFT JOIN accounts a ON a.id = i.by
                 WHERE i.account IS NULL AND i.expires > ?1 ORDER BY i.expires",
            )?;
            let mut groups = groups::lists(db, "SELECT invite, grp FROM invite_groups")?;
            let all = query.query_map([now() as i64], |r| {
                Ok(Invite {
                    id: r.get(0)?,
                    admin: r.get(1)?,
                    bots: r.get(2)?,
                    expires: r.get(3)?,
                    uses: r.get(4)?,
                    lasts: r.get(5)?,
                    mail: r.get(6)?,
                    by: r.get(7)?,
                    groups: groups.remove(&r.get::<_, String>(0)?).unwrap_or_default(),
                })
            })?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Liefert den Schluessel fuer den Link. Er laesst sich spaeter nicht mehr anzeigen.
    pub async fn invite(&self, by: &Who, new: NewInvite) -> Result<String> {
        check_bots(new.bots)?;
        if !(1..=MAX_HOURS).contains(&new.hours) {
            return invalid("Eine Einladung gilt 1 Stunde bis 30 Tage.");
        }
        if !(1..=MAX_USES).contains(&new.uses) {
            return invalid(format!("Ein Link gilt für 1 bis {MAX_USES} Personen."));
        }
        if new.uses > 1 && (new.admin || new.mail.is_some()) {
            return invalid("Diese Einladung kann nur für eine Person gelten.");
        }
        if new.days.is_some_and(|days| !(1..=MAX_DAYS).contains(&days)) {
            return invalid("Ein befristetes Konto läuft nach 1 Tag bis 10 Jahren ab.");
        }
        let mail = new.mail.as_deref().map(mails::check_address).transpose()?;
        let by = by.clone();
        self.change(move |tx| {
            may_grant(tx, &by, new.admin, new.bots, new.groups.iter())?;
            tx.execute("DELETE FROM invites WHERE expires <= ?1", [now() as i64])?;
            let open: i64 = tx.query_row("SELECT count(*) FROM invites", [], |r| r.get(0))?;
            if open >= MAX_INVITES {
                return invalid("Es sind zu viele Einladungen offen. Ziehe zuerst welche zurück.");
            }
            let token = add_invite(tx, None, u64::from(new.hours) * HOUR)?;
            let lasts = new.days.map(|days| i64::from(days) * DAY);
            tx.execute(
                "UPDATE invites SET admin = ?2, bots = ?3, uses = ?4, lasts = ?5, mail = ?6,
                 by = ?7 WHERE id = ?1",
                (
                    id(&token),
                    new.admin,
                    new.bots,
                    new.uses,
                    lasts,
                    mail,
                    by.id,
                ),
            )?;
            for group in &new.groups {
                let query = "INSERT INTO invite_groups VALUES (?1, ?2)";
                tx.execute(query, [&id(&token), group])?;
            }
            Ok(token)
        })
        .await
    }

    /// Wer kein Admin ist, zieht nur eigene Einladungen zurueck.
    pub async fn revoke_invite(&self, by: &Who, invite: String) -> Result<()> {
        let by = by.clone();
        self.change(move |tx| {
            let query = "DELETE FROM invites WHERE id = ?1 AND account IS NULL
                         AND (?2 OR by = ?3)";
            found(tx.execute(query, (invite, by.admin, by.id))?)
        })
        .await
    }

    /// Loest einen Link ein: Eine Einladung legt ein Konto an, sonst bekommt ein
    /// vorhandenes ein neues Passwort. Liefert die Sitzung und den Namen, bei einem neuen
    /// Passwort auch das Konto. Verlangt das Konto einen Code, gibt es noch keine Sitzung:
    /// Der Link allein reicht nicht.
    pub async fn join(
        &self,
        token: String,
        name: Option<String>,
        password: String,
    ) -> Result<(Option<String>, String, Option<String>)> {
        let invite = id(&token);
        let known = invite.clone();
        // Erst pruefen, dann rechnen: Ein falscher Link kostet den Server nichts.
        let open = move |db: &mut Connection| {
            let account = open_invite(db, &known)?.account;
            let name = account.as_deref().map(|id| name_of(db, id)).transpose()?;
            Ok(name)
        };
        let (name, whose) = match (self.db(open).await?, name) {
            (Some(old), _) => (None, old),
            (None, Some(name)) => {
                let name = check_name(&name)?;
                (Some(name.clone()), name)
            }
            (None, None) => return invalid("Gib einen Namen an."),
        };
        self.check_new(&password, &whose).await?;
        let hash = self.hash(password).await?;
        self.change(move |tx| {
            let Open {
                account,
                admin,
                bots,
                lasts,
                mail,
            } = open_invite(tx, &invite)?;
            let old = account.clone();
            let account = match (account, name) {
                (Some(account), _) => {
                    set_password(tx, &account, Some(&hash))?;
                    account
                }
                (None, Some(name)) => {
                    let query = "SELECT count(*) FROM accounts";
                    if tx.query_row(query, [], |r| r.get::<_, i64>(0))? >= MAX_ACCOUNTS {
                        return invalid("Es gibt schon zu viele Konten.");
                    }
                    let account = add_account(tx, &name, &hash, admin, bots)?;
                    // Der Link kam an dieser Adresse an, also gehoert sie dem neuen Konto.
                    tx.execute(
                        "UPDATE accounts SET expires = ?2, mail = iif(EXISTS
                         (SELECT 1 FROM accounts WHERE mail = ?3), NULL, ?3) WHERE id = ?1",
                        (&account, lasts.map(|lasts| now() as i64 + lasts), mail),
                    )?;
                    let query = "INSERT INTO members SELECT ?1, grp FROM invite_groups
                                 WHERE invite = ?2";
                    tx.execute(query, [&account, &invite])?;
                    account
                }
                (None, None) => return Err(Denied::Missing),
            };
            tx.execute("UPDATE invites SET uses = uses - 1 WHERE id = ?1", [invite])?;
            tx.execute("DELETE FROM invites WHERE uses < 1", [])?;
            let query = "SELECT name FROM accounts WHERE id = ?1";
            let name = tx.query_row(query, [&account], |r| r.get(0))?;
            let session = match second::has(tx, &account)? {
                true => None,
                false => Some(add_session(tx, &account)?),
            };
            Ok((session, name, old))
        })
        .await
    }

    /// Das alte Passwort gilt ab sofort nicht mehr, und die Passkeys auch nicht: Einer davon
    /// koennte von jemand anderem sein. Liefert Name und Schluessel.
    pub async fn renew_password(&self, account: String) -> Result<(String, String)> {
        self.change(move |tx| {
            let name = name_of(tx, &account)?;
            second::forget_keys(tx, &account)?;
            Ok((name, renew(tx, &account)?))
        })
        .await
    }

    /// Ein kurz gueltiger Link fuer Leute, die ihr Passwort vergessen haben. Das alte gilt
    /// weiter, sonst koennte jeder andere aussperren.
    pub(super) fn forgotten(tx: &Transaction, account: &str) -> Result<Option<String>> {
        let query = "SELECT 1 FROM invites WHERE account = ?1 AND expires > ?2";
        let longer = (now() + FORGOTTEN) as i64;
        // Der Link eines Admins gilt laenger und bleibt.
        if tx.prepare_cached(query)?.exists((account, longer))? {
            return Ok(None);
        }
        tx.execute("DELETE FROM invites WHERE account = ?1", [account])?;
        add_invite(tx, Some(account), FORGOTTEN).map(Some)
    }

    pub async fn rename(&self, account: String, name: String) -> Result<String> {
        let name = check_name(&name)?;
        // Sonst verdraengte jemand mit staendig neuen Namen den Verlauf.
        if !self.may_post(format!("name {account}"), MAX_RENAMES) {
            return invalid("Du hast deinen Namen gerade oft geändert. Warte eine Stunde.");
        }
        self.change(move |tx| {
            let query = "SELECT 1 FROM accounts WHERE key = ?1 AND id <> ?2";
            if tx.prepare(query)?.exists([&key(&name), &account])? {
                return invalid("Diesen Namen gibt es schon.");
            }
            personal::remember_former(tx, &name_of(tx, &account)?)?;
            let query = "UPDATE accounts SET name = ?2, key = ?3 WHERE id = ?1";
            found(tx.execute(query, [&account, &name, &key(&name)])?)?;
            Ok(name)
        })
        .await
    }

    /// Liefert den Namen des Kontos.
    pub async fn change_account(
        &self,
        by: &Who,
        account: String,
        new: NewRights,
    ) -> Result<String> {
        check_bots(new.bots)?;
        let by = by.clone();
        self.change(move |tx| {
            let query = "SELECT admin, bots, disabled, expires FROM accounts WHERE id = ?1";
            let old = tx.query_row(query, [&account], |r| {
                Ok(NewRights {
                    admin: r.get(0)?,
                    bots: r.get(1)?,
                    disabled: r.get(2)?,
                    expires: r.get(3)?,
                    groups: BTreeSet::new(),
                })
            });
            let mut old = old.optional()?.ok_or(Denied::Missing)?;
            old.groups = groups::of(tx, &account)?;
            if !by.admin {
                if old.admin || account == by.id || groups::manages(tx, &account)? {
                    return Err(Denied::Forbidden("Dieses Konto kann nur ein Admin ändern."));
                }
                let bots = if new.bots > old.bots { new.bots } else { 0 };
                may_grant(tx, &by, new.admin, bots, old.groups.union(&new.groups))?;
                let later = match (old.expires, new.expires) {
                    (Some(old), Some(new)) => new > old,
                    (old, new) => old.is_some() && new.is_none(),
                };
                if (later || old.disabled && !new.disabled) && has_more(tx, &account, &by.id)? {
                    let text = "Dieses Konto hat Bots, auf die du keinen Zugriff hast. \
                                Entsperren oder verlängern kann es nur ein Admin.";
                    return Err(Denied::Forbidden(text));
                }
            }
            if account == by.id && (new.disabled || new.expires.is_some()) {
                return invalid("Dein eigenes Konto kannst du nicht sperren oder befristen.");
            }
            if new.expires != old.expires && new.expires.is_some_and(|at| at <= now() as i64) {
                return invalid("Der Ablauf muss in der Zukunft liegen.");
            }
            // Beim Entsperren zaehlt die Zeit ohne Anmeldung von vorn.
            tx.execute(
                "UPDATE accounts SET admin = ?2, bots = ?3, expires = ?5,
                 seen = iif(disabled = 1 AND ?4 = 0, ?6, seen), disabled = ?4 WHERE id = ?1",
                (
                    &account,
                    new.admin,
                    new.bots,
                    new.disabled,
                    new.expires,
                    now() as i64,
                ),
            )?;
            groups::put(tx, &account, &new.groups)?;
            if new.disabled {
                tx.execute("DELETE FROM sessions WHERE account = ?1", [&account])?;
            }
            if new.disabled || !new.admin && !groups::manages(tx, &account)? {
                tx.execute("DELETE FROM invites WHERE by = ?1", [&account])?;
            }
            keep_admin(tx)?;
            name_of(tx, &account)
        })
        .await
    }

    /// Die Bots des Kontos bleiben und gehoeren danach nur noch den Admins.
    pub async fn remove_account(&self, account: String) -> Result<String> {
        self.change(move |tx| {
            let name = name_of(tx, &account)?;
            tx.execute("DELETE FROM accounts WHERE id = ?1", [account])?;
            keep_admin(tx)?;
            personal::remember_former(tx, &name)?;
            Ok(name)
        })
        .await
    }

    /// Alle Bots, auf die ein Konto Zugriff hat.
    pub async fn rights(&self, account: String) -> Result<Rights> {
        self.db(move |db| {
            let mut query = db.prepare_cached(
                "SELECT bot, max(level) FROM (
                     SELECT bot, level FROM rights WHERE account = ?1
                     UNION ALL
                     SELECT bot, level FROM group_rights JOIN members USING (grp)
                     WHERE account = ?1
                 ) GROUP BY bot",
            )?;
            let all = query.query_map([account], |r| Ok((r.get(0)?, read_level(r, 1)?)))?;
            let mut bots: HashMap<String, Level> = all.collect::<rusqlite::Result<_>>()?;
            Ok(Rights {
                all: bots.remove(groups::ALL),
                bots,
            })
        })
        .await
    }

    /// Macht einen neuen Bot zum Eigentum des Kontos, wenn es noch einen haben darf.
    pub async fn claim(&self, who: Who, bot: String) -> Result<()> {
        self.change(move |tx| {
            let query = "SELECT count(*) FROM rights WHERE account = ?1 AND level = 3";
            let own: u32 = tx.query_row(query, [&who.id], |r| r.get(0))?;
            if !who.admin && own >= who.bots {
                return invalid(match who.bots {
                    0 => "Dein Konto darf keine eigenen Bots anlegen. Frag einen Admin.".into(),
                    1 => "Dein Konto darf nur einen eigenen Bot haben.".into(),
                    n => format!("Dein Konto darf höchstens {n} eigene Bots haben."),
                });
            }
            let query = "INSERT INTO rights VALUES (?1, ?2, ?3)";
            tx.execute(query, (&who.id, bot, Level::Owner as i64))?;
            Ok(())
        })
        .await
    }

    /// Wer ausser den Admins Zugriff auf einen Bot hat.
    pub async fn shares(&self, bot: String) -> Result<Vec<(String, Level)>> {
        self.db(move |db| {
            let mut query = db.prepare_cached(
                "SELECT a.name, r.level FROM rights r JOIN accounts a ON a.id = r.account
                 WHERE r.bot = ?1 ORDER BY r.level DESC, a.key",
            )?;
            let all = query.query_map([bot], |r| Ok((r.get(0)?, read_level(r, 1)?)))?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Freigaben und Besitz je Konto, ohne Gruppen. Wer kein Admin ist, bekommt nur die
    /// eigenen und die der Bots, die ihm gehoeren, also was `/rights` ihm auch zeigt.
    pub async fn shares_for(&self, who: &Who) -> Result<HashMap<String, HashMap<String, Level>>> {
        let (admin, account) = (who.admin, who.id.clone());
        self.db(move |db| {
            let mut query = db.prepare_cached(
                "SELECT account, bot, level FROM rights WHERE ?1 OR account = ?2
                 OR bot IN (SELECT bot FROM rights WHERE account = ?2 AND level = 3)",
            )?;
            let mut rows = query.query((admin, account))?;
            let mut all: HashMap<String, HashMap<String, Level>> = HashMap::new();
            while let Some(row) = rows.next()? {
                let own = all.entry(row.get(0)?).or_default();
                own.insert(row.get(1)?, read_level(row, 2)?);
            }
            Ok(all)
        })
        .await
    }

    /// Gibt einen Bot frei oder nimmt die Freigabe zurueck. Ueber den Besitz entscheiden
    /// nur Admins. Liefert den Namen, wie er im Konto steht.
    pub async fn share(
        &self,
        by_admin: bool,
        bot: String,
        name: String,
        new: Option<Level>,
    ) -> Result<String> {
        self.change(move |tx| {
            let query = "SELECT id, name FROM accounts WHERE key = ?1";
            let account = tx.query_row(query, [key(&name)], |r| Ok((r.get(0)?, r.get(1)?)));
            let Some((account, name)): Option<(String, String)> = account.optional()? else {
                return invalid("Ein Konto mit diesem Namen gibt es nicht.");
            };
            let owner = Some(Level::Owner);
            if !by_admin && (new == owner || level(tx, &account, &bot)? == owner) {
                return invalid("Wem ein Bot gehört, kann nur ein Admin ändern.");
            }
            match new {
                Some(new) => tx.execute(
                    "INSERT INTO rights VALUES (?1, ?2, ?3) ON CONFLICT DO UPDATE SET level = ?3",
                    (account, bot, new as i64),
                )?,
                None => tx.execute(
                    "DELETE FROM rights WHERE account = ?1 AND bot = ?2",
                    (account, bot),
                )?,
            };
            Ok(name)
        })
        .await
    }

    pub async fn forget_bot(&self, bot: String) -> Result<()> {
        self.change(move |tx| {
            tx.execute("DELETE FROM rights WHERE bot = ?1", [&bot])?;
            tx.execute("DELETE FROM group_rights WHERE bot = ?1", [&bot])?;
            tx.execute("DELETE FROM open_bots WHERE bot = ?1", [bot])?;
            Ok(())
        })
        .await
    }

    /// Entfernt Rechte an Bots, die es nicht mehr gibt, zum Beispiel nach einem Absturz.
    pub async fn keep_bots(&self, bots: Vec<String>) -> Result<()> {
        let bots: HashSet<_> = bots.into_iter().collect();
        self.change(move |tx| {
            let query = "SELECT bot FROM rights UNION SELECT bot FROM group_rights
                         WHERE bot <> '*' UNION SELECT bot FROM open_bots";
            let mut query = tx.prepare(query)?;
            let known = query.query_map([], |r| r.get::<_, String>(0))?;
            for bot in known.collect::<rusqlite::Result<Vec<_>>>()? {
                if !bots.contains(&bot) {
                    tx.execute("DELETE FROM rights WHERE bot = ?1", [&bot])?;
                    tx.execute("DELETE FROM group_rights WHERE bot = ?1", [&bot])?;
                    tx.execute("DELETE FROM open_bots WHERE bot = ?1", [bot])?;
                }
            }
            Ok(())
        })
        .await
    }

    /// Haelt fest, wer was geaendert hat. Scheitert das, gilt die Aenderung trotzdem.
    pub async fn log(&self, who: &Who, bot: &str, what: impl Into<String>) {
        self.record(&who.name, bot, what, &who.source).await;
    }

    pub async fn record(&self, who: &str, bot: &str, what: impl Into<String>, source: &str) {
        let at = now() as i64;
        let (who, bot, source) = (who.to_owned(), bot.to_owned(), source.to_owned());
        let entry = (at, who, bot, what.into(), source);
        // Auch ins Systemprotokoll: Das kann dieses Programm nicht nachtraeglich aendern.
        // `?` maskiert Zeilenumbrueche, niemand kann damit Eintraege vortaeuschen.
        tracing::info!(
            target: "bot_manager::verlauf",
            konto = ?entry.1, bot = ?entry.2, von = ?entry.4, "{:?}", entry.3
        );
        let done = self.change(move |tx| {
            // Wer an einem Bot zehnmal dasselbe aendert, steht einmal da.
            tx.execute(
                "DELETE FROM history WHERE rowid > (SELECT max(rowid) FROM history) - 100
                 AND at > ?1 - ?6 AND who = ?2 AND bot = ?3 AND bot <> '' AND what = ?4
                 AND source = ?5",
                (at, &entry.1, &entry.2, &entry.3, &entry.4, SAME),
            )?;
            tx.execute("INSERT INTO history VALUES (?1, ?2, ?3, ?4, ?5)", entry)?;
            let query = "UPDATE history SET source = '' WHERE at < ?1 AND source <> ''";
            tx.execute(query, [at - KEEP_SOURCE])?;
            personal::forget_names(tx, at - KEEP_SOURCE)?;
            tx.execute("DELETE FROM history WHERE at < ?1", [at - KEEP_HISTORY])?;
            // Getrennt, damit Aenderungen an Bots keine an Konten verdraengen.
            for (accounts, most) in [(false, MAX_HISTORY), (true, MAX_HISTORY_ACCOUNTS)] {
                tx.execute(
                    "DELETE FROM history WHERE (bot = '') = ?1 AND rowid <=
                     (SELECT rowid FROM history WHERE (bot = '') = ?1
                      ORDER BY rowid DESC LIMIT 1 OFFSET ?2)",
                    (accounts, most),
                )?;
            }
            Ok(())
        });
        // Der Grund steht schon im Protokoll.
        let _ = done.await;
    }

    /// Die letzten Aenderungen, die neueste zuerst.
    pub async fn history(&self) -> Result<Vec<Entry>> {
        self.db(|db| {
            let mut query = db.prepare_cached(
                "SELECT at, who, bot, what, source FROM history ORDER BY rowid DESC LIMIT 200",
            )?;
            let all = query.query_map([], |r| {
                Ok(Entry {
                    at: r.get(0)?,
                    who: r.get(1)?,
                    bot: r.get(2)?,
                    what: r.get(3)?,
                    source: r.get(4)?,
                })
            })?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }
}

fn check_bots(bots: u32) -> Result<()> {
    match bots {
        0..=MAX_OWN_BOTS => Ok(()),
        _ => invalid(format!(
            "Mehr als {MAX_OWN_BOTS} eigene Bots sind nicht möglich."
        )),
    }
}

/// Ob ein Konto an irgendeinem Bot mehr darf als ein anderes.
fn has_more(db: &Connection, account: &str, than: &str) -> Result<bool> {
    let mut query = db.prepare_cached("SELECT bot FROM rights WHERE account = ?1")?;
    let bots = query.query_map([account], |r| r.get::<_, String>(0))?;
    for bot in bots.collect::<rusqlite::Result<Vec<_>>>()? {
        if level(db, account, &bot)? > level(db, than, &bot)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Wer eine Einladung erstellt hat, muss das alles noch immer vergeben duerfen.
fn still_grants(db: &Connection, invite: &str, by: &str, admin: bool, bots: u32) -> Result<bool> {
    let query = "SELECT admin, max(bots, coalesce((SELECT max(g.bots) FROM groups g
                 JOIN members ON grp = g.id WHERE account = accounts.id), 0))
                 FROM accounts WHERE id = ?1";
    let (is_admin, most): (bool, u32) =
        db.query_row(query, [by], |r| Ok((r.get(0)?, r.get(1)?)))?;
    if sessions::is_blocked(db, by)? {
        return Ok(false);
    }
    if is_admin {
        return Ok(true);
    }
    let mut query = db.prepare_cached("SELECT grp FROM invite_groups WHERE invite = ?1")?;
    let groups = query.query_map([invite], |r| r.get(0))?;
    let groups: Vec<String> = groups.collect::<rusqlite::Result<_>>()?;
    let own = groups::of(db, by)?;
    for group in &groups {
        if !own.contains(group) || groups::is_manager(db, group)? {
            return Ok(false);
        }
    }
    Ok(!admin && bots <= most && groups::manages(db, by)?)
}

/// Wer kein Admin ist, vergibt nur, was er selbst hat, und keine weiteren Verwalter.
fn may_grant<'a>(
    db: &Connection,
    by: &Who,
    admin: bool,
    bots: u32,
    groups: impl Iterator<Item = &'a String>,
) -> Result<()> {
    if by.admin {
        return Ok(());
    }
    if admin {
        return Err(Denied::Forbidden("Admins kann nur ein Admin ernennen."));
    }
    if bots > by.bots {
        let text = "Du kannst nicht mehr eigene Bots erlauben, als du selbst haben darfst.";
        return Err(Denied::Forbidden(text));
    }
    let own = groups::of(db, &by.id)?;
    for group in groups {
        if !own.contains(group) || groups::is_manager(db, group)? {
            let text = "Du kannst nur Gruppen vergeben, in denen du selbst bist.";
            return Err(Denied::Forbidden(text));
        }
    }
    Ok(())
}

pub(super) fn found(rows: usize) -> Result<()> {
    match rows {
        0 => Err(Denied::Missing),
        _ => Ok(()),
    }
}

pub(super) fn name_of(db: &Connection, account: &str) -> Result<String> {
    let query = "SELECT name FROM accounts WHERE id = ?1";
    let name = db.query_row(query, [account], |r| r.get(0)).optional()?;
    name.ok_or(Denied::Missing)
}

/// Ohne Admin koennte niemand mehr Konten verwalten.
fn keep_admin(db: &Connection) -> Result<()> {
    let mut query = db.prepare_cached(
        "SELECT 1 FROM accounts WHERE admin = 1 AND disabled = 0 AND expires IS NULL",
    )?;
    match query.exists([])? {
        true => Ok(()),
        false => invalid("Mindestens ein Admin ohne Sperre und Ablauf muss bleiben."),
    }
}

/// Loescht das Passwort und liefert den Schluessel fuer ein neues.
pub(super) fn renew(db: &Connection, account: &str) -> Result<String> {
    set_password(db, account, None)?;
    add_invite(db, Some(account), NEW_PASSWORD)
}

fn add_invite(db: &Connection, account: Option<&str>, lasts: u64) -> Result<String> {
    let token = random()?;
    let expires = (now() + lasts) as i64;
    db.execute(
        "INSERT INTO invites (id, account, admin, bots, expires) VALUES (?1, ?2, 0, 0, ?3)",
        (id(&token), account, expires),
    )?;
    Ok(token)
}

/// Eine gueltige Einladung oder ein Link fuer ein neues Passwort.
struct Open {
    account: Option<String>,
    admin: bool,
    bots: u32,
    lasts: Option<i64>,
    mail: Option<String>,
}

fn open_invite(db: &Connection, invite: &str) -> Result<Open> {
    let query = "SELECT account, admin, bots, lasts, mail, by FROM invites
                 WHERE id = ?1 AND expires > ?2";
    let found = db.query_row(query, (invite, now() as i64), |r| {
        let open = Open {
            account: r.get(0)?,
            admin: r.get(1)?,
            bots: r.get(2)?,
            lasts: r.get(3)?,
            mail: r.get(4)?,
        };
        Ok((open, r.get::<_, Option<String>>(5)?))
    });
    let text = "Dieser Link ist abgelaufen oder schon benutzt. Lass dir einen neuen geben.";
    let Some((open, by)) = found.optional()? else {
        return invalid(text);
    };
    match by {
        Some(by) if !still_grants(db, invite, &by, open.admin, open.bots)? => invalid(text),
        _ => Ok(open),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::lock;

    const PASSWORD: &str = "ein langes Passwort";

    async fn who(auth: &Auth, token: &str) -> Who {
        auth.who(token.into(), None).await.unwrap().unwrap().0
    }

    async fn level_of(auth: &Auth, token: &str, bot: &str) -> Option<Level> {
        let found = auth.who(token.into(), Some(bot.into())).await.unwrap();
        found.and_then(|(_, level)| level)
    }

    async fn join(auth: &Auth, token: &str, name: &str) -> Result<(String, String)> {
        let name = Some(name.to_owned());
        let (session, name, _) = auth.join(token.into(), name, PASSWORD.into()).await?;
        Ok((session.unwrap(), name))
    }

    fn plain(admin: bool, bots: u32) -> NewInvite {
        NewInvite {
            admin,
            bots,
            groups: BTreeSet::new(),
            hours: week(),
            uses: 1,
            days: None,
            mail: None,
        }
    }

    async fn offer(auth: &Auth, by: &str, admin: bool, bots: u32) -> Result<String> {
        auth.invite(&who(auth, by).await, plain(admin, bots)).await
    }

    fn set(admin: bool, bots: u32) -> NewRights {
        NewRights {
            admin,
            bots,
            ..Default::default()
        }
    }

    /// Ein Admin und ein Konto, das zwei Bots anlegen darf.
    async fn two() -> (Auth, String, String) {
        let auth = Auth::in_memory();
        let admin = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let invite = offer(&auth, &admin, false, 2).await.unwrap();
        let anna = join(&auth, &invite, "Anna").await.unwrap();
        assert_eq!(anna.1, "Anna");
        (auth, admin, anna.0)
    }

    fn is_invalid<T>(result: Result<T>) -> bool {
        matches!(result, Err(Denied::Invalid(_)))
    }

    #[tokio::test]
    async fn invites_work_once_and_expire() {
        let (auth, admin, anna) = two().await;
        let me = who(&auth, &anna).await;
        assert_eq!((me.admin, me.bots), (false, 2));

        let link = offer(&auth, &admin, true, 0).await.unwrap();
        let more = offer(&auth, &admin, false, MAX_OWN_BOTS + 1).await;
        assert!(is_invalid(more));
        // Ein vergebener Name verbraucht die Einladung nicht.
        assert!(is_invalid(join(&auth, &link, "ANNA").await));
        assert!(is_invalid(
            auth.join(link.clone(), None, PASSWORD.into()).await
        ));
        let bert = join(&auth, &link, "Bert").await.unwrap().0;
        assert!(who(&auth, &bert).await.admin);
        assert!(is_invalid(join(&auth, &link, "Carl").await));
        assert!(is_invalid(join(&auth, "", "Carl").await));

        let gone = offer(&auth, &admin, false, 0).await.unwrap();
        let listed = auth.invites().await.unwrap().remove(0);
        // Aus der Liste laesst sich kein Link bauen.
        assert!(is_invalid(join(&auth, &listed.id, "Carl").await));
        let chief = who(&auth, &admin).await;
        auth.revoke_invite(&chief, listed.id.clone()).await.unwrap();
        let again = auth.revoke_invite(&chief, listed.id).await;
        assert_eq!(again, Err(Denied::Missing));
        assert!(is_invalid(join(&auth, &gone, "Carl").await));

        let old = offer(&auth, &admin, false, 0).await.unwrap();
        lock(&auth.db)
            .execute("UPDATE invites SET expires = ?1", [now() as i64])
            .unwrap();
        assert!(is_invalid(join(&auth, &old, "Carl").await));
        assert!(auth.invites().await.unwrap().is_empty());
        assert_eq!(auth.accounts().await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn a_new_password_ends_the_old_one_at_once() {
        let (auth, admin, anna) = two().await;
        let me = who(&auth, &anna).await;
        let (name, link) = auth.renew_password(me.id.clone()).await.unwrap();
        assert_eq!(name, "Anna");
        assert!(auth.who(anna, None).await.unwrap().is_none());
        let old = auth
            .sign_in("a", "Anna".into(), PASSWORD.into(), None)
            .await;
        assert_eq!(old, Err(Denied::Wrong));
        assert!(auth.accounts().await.unwrap()[0].locked);
        assert!(auth.invites().await.unwrap().is_empty());

        // Ein zweiter Link ersetzt den ersten.
        let (_, newer) = auth.renew_password(me.id.clone()).await.unwrap();
        let new = "das neue Passwort".to_owned();
        assert!(is_invalid(auth.join(link, None, new.clone()).await));
        let (token, name, _) = auth.join(newer, None, new.clone()).await.unwrap();
        assert_eq!(
            (who(&auth, &token.unwrap()).await.id, name.as_str()),
            (me.id, "Anna")
        );
        auth.sign_in("a", "Anna".into(), new, None).await.unwrap();
        // Andere Konten merken davon nichts.
        assert!(who(&auth, &admin).await.admin);
    }

    #[tokio::test]
    async fn rights_are_per_bot_and_end_with_the_account() {
        let (auth, admin, anna) = two().await;
        let me = who(&auth, &anna).await;
        let chief = who(&auth, &admin).await;
        auth.claim(chief.clone(), "x".into()).await.unwrap();
        assert_eq!(level_of(&auth, &admin, "fremd").await, Some(Level::Owner));
        assert_eq!(level_of(&auth, &anna, "x").await, None);

        // Gleichzeitig angelegte Bots kommen nicht über die Grenze.
        let claims = ["a", "b", "c", "d"].map(|bot| auth.claim(me.clone(), bot.into()));
        let claims = futures::future::join_all(claims).await;
        assert_eq!(claims.iter().filter(|c| c.is_ok()).count(), 2);

        let share = |by, name: &str, level| auth.share(by, "x".into(), name.into(), level);
        assert_eq!(
            share(false, "anna", Some(Level::View)).await.unwrap(),
            "Anna"
        );
        assert_eq!(level_of(&auth, &anna, "x").await, Some(Level::View));
        share(false, "Anna", Some(Level::Edit)).await.unwrap();
        assert_eq!(level_of(&auth, &anna, "x").await, Some(Level::Edit));
        assert!(is_invalid(share(false, "niemand", Some(Level::View)).await));
        assert!(is_invalid(share(false, "Anna", Some(Level::Owner)).await));
        assert!(is_invalid(share(false, "Chef", None).await));
        let names = auth.shares("x".into()).await.unwrap();
        let expected = [("Chef", Level::Owner), ("Anna", Level::Edit)];
        assert_eq!(names, expected.map(|(n, l)| (n.to_owned(), l)));
        share(false, "Anna", None).await.unwrap();
        assert_eq!(level_of(&auth, &anna, "x").await, None);
        share(true, "Anna", Some(Level::Owner)).await.unwrap();

        auth.keep_bots(vec!["x".into()]).await.unwrap();
        assert_eq!(auth.rights(me.id.clone()).await.unwrap().bots.len(), 1);
        auth.forget_bot("x".into()).await.unwrap();
        assert!(auth.rights(me.id.clone()).await.unwrap().bots.is_empty());

        auth.claim(me.clone(), "e".into()).await.unwrap();
        assert_eq!(auth.remove_account(me.id.clone()).await.unwrap(), "Anna");
        assert!(auth.who(anna, None).await.unwrap().is_none());
        assert!(auth.rights(me.id.clone()).await.unwrap().bots.is_empty());
        assert_eq!(auth.remove_account(me.id).await, Err(Denied::Missing));
    }

    #[tokio::test]
    async fn managers_see_only_shares_they_may_know() {
        let (auth, admin, anna) = two().await;
        let (chief, anna) = (who(&auth, &admin).await, who(&auth, &anna).await);
        let token = offer(&auth, &admin, false, 0).await.unwrap();
        let bert = who(&auth, &join(&auth, &token, "Bert").await.unwrap().0).await;
        for (bot, name, level) in [
            ("a", "Anna", Level::Owner),
            ("a", "Bert", Level::View),
            ("b", "Anna", Level::Edit),
            ("b", "Bert", Level::Owner),
            ("c", "Bert", Level::Edit),
        ] {
            let done = auth.share(true, bot.into(), name.into(), Some(level));
            done.await.unwrap();
        }
        let all = auth.shares_for(&chief).await.unwrap();
        assert_eq!((all[&anna.id].len(), all[&bert.id].len()), (2, 3));
        // „b“ darf Anna nur verwalten. Wem er gehoert, erfaehrt sie nicht.
        let seen = auth.shares_for(&anna).await.unwrap();
        assert_eq!(seen[&anna.id], all[&anna.id]);
        assert_eq!(seen[&bert.id], HashMap::from([("a".into(), Level::View)]));
    }

    #[tokio::test]
    async fn an_admin_always_remains() {
        let (auth, admin, anna) = two().await;
        let (chief, me) = (who(&auth, &admin).await, who(&auth, &anna).await);
        assert!(is_invalid(
            auth.change_account(&chief, chief.id.clone(), set(false, 0))
                .await
        ));
        assert!(is_invalid(auth.remove_account(chief.id.clone()).await));
        auth.change_account(&chief, me.id.clone(), set(true, 0))
            .await
            .unwrap();
        let me = who(&auth, &anna).await;
        assert!(me.admin, "gilt sofort");
        auth.change_account(&me, chief.id.clone(), set(false, 3))
            .await
            .unwrap();
        assert_eq!(who(&auth, &admin).await.bots, 3);

        assert!(is_invalid(
            auth.rename(chief.id.clone(), "anna".into()).await
        ));
        assert_eq!(auth.rename(chief.id, "CHEF".into()).await.unwrap(), "CHEF");
        assert_eq!(who(&auth, &admin).await.name, "CHEF");
    }

    #[tokio::test]
    async fn a_reset_also_ends_passkeys() {
        let auth = Auth::in_memory();
        let chief = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let chief = who(&auth, &chief).await;
        auth.execute(
            "INSERT INTO passkeys SELECT 'k', id, 'Fremd', 'localhost', -7, x'00', 0, 0, NULL
             FROM accounts;
             INSERT INTO spares SELECT id, 'x' FROM accounts",
        );
        let (_, link) = auth.renew_password(chief.id).await.unwrap();
        let count = |table: &str| {
            let query = format!("SELECT count(*) FROM {table}");
            let count = lock(&auth.db).query_row(&query, [], |r| r.get::<_, i64>(0));
            count.unwrap()
        };
        assert_eq!((count("passkeys"), count("spares")), (0, 0));
        // Danach gibt es wieder eine Sitzung, und das Konto wird benachrichtigt.
        let (token, _, old) = auth.join(link, None, PASSWORD.into()).await.unwrap();
        assert!(token.is_some() && old.is_some());
    }

    #[tokio::test]
    async fn names_change_only_now_and_then() {
        let auth = Auth::in_memory();
        let chief = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let chief = who(&auth, &chief).await.id;
        for n in 0..MAX_RENAMES {
            auth.rename(chief.clone(), format!("Chef {n}"))
                .await
                .unwrap();
        }
        assert!(is_invalid(auth.rename(chief, "Chef".into()).await));
    }

    #[tokio::test]
    async fn history_keeps_the_newest_entries() {
        let auth = Auth::in_memory();
        for n in 0..5 {
            let what = format!("Änderung {n}");
            auth.record("Anna", "Nova", what, "203.0.113.7").await;
        }
        let all = auth.history().await.unwrap();
        assert_eq!((all.len(), all[0].what.as_str()), (5, "Änderung 4"));
        lock(&auth.db)
            .execute(
                "UPDATE history SET rowid = rowid + ?1 WHERE rowid = 5",
                [MAX_HISTORY - 1],
            )
            .unwrap();
        // Dieselbe Aenderung kurz danach steht nur einmal da, an Konten jede.
        for _ in 0..3 {
            auth.record("Anna", "Nova", "neu", "203.0.113.7").await;
        }
        assert_eq!(auth.history().await.unwrap().len(), 6);
        for _ in 0..2 {
            auth.record("Anna", "", "Konto", "203.0.113.7").await;
        }
        assert_eq!(auth.history().await.unwrap().len(), 8);
        // Viele Aenderungen an Bots verdraengen keine an Konten.
        auth.execute(
            "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10100)
             INSERT INTO history SELECT unixepoch(), 'Bert', 'Luna', 'x' || i, '' FROM n",
        );
        auth.record("Anna", "Nova", "neu", "203.0.113.7").await;
        let count = |what: &str| {
            let query = format!("SELECT count(*) FROM history WHERE {what}");
            let count = lock(&auth.db).query_row(&query, [], |r| r.get::<_, i64>(0));
            count.unwrap()
        };
        assert_eq!(count("bot <> ''"), MAX_HISTORY);
        assert_eq!(count("bot = ''"), 2);
        auth.execute("DELETE FROM history WHERE who = 'Bert' OR bot = ''");
        auth.record("Anna", "", "alt", "203.0.113.7").await;
        // Von wo etwas kam, steht dort nur eine Weile.
        lock(&auth.db)
            .execute("UPDATE history SET at = at - ?1", [KEEP_SOURCE + 1])
            .unwrap();
        auth.record("Anna", "Nova", "neuer", "203.0.113.7").await;
        let all = auth.history().await.unwrap();
        let sources: Vec<_> = all.iter().map(|e| e.source.as_str()).collect();
        assert_eq!(sources, ["203.0.113.7", "", ""]);
    }
}
