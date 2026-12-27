//! Benutzerverwaltung: Einladungen, Rechte je Bot und der Verlauf der Aenderungen.

use std::collections::HashMap;

use rusqlite::{types::Type, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{
    add_account, add_session, check_length, check_name, id, invalid, key, random, set_password,
    Auth, Denied, Result, Who,
};
use crate::discord::kit::now;

/// So viele eigene Bots darf ein Admin einem Konto hoechstens erlauben.
pub const MAX_OWN_BOTS: u32 = 100;
const MAX_ACCOUNTS: i64 = 500;
const MAX_INVITES: i64 = 100;
const MAX_HISTORY: i64 = 1000;
const INVITE: u64 = 7 * 86_400;
const NEW_PASSWORD: u64 = 86_400;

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

fn read_level(row: &rusqlite::Row, column: usize) -> rusqlite::Result<Level> {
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
    let mut query =
        db.prepare_cached("SELECT level FROM rights WHERE account = ?1 AND bot = ?2")?;
    let level = query.query_row([account, bot], |r| read_level(r, 0));
    Ok(level.optional()?)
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
}

#[derive(Debug, Serialize)]
pub struct Invite {
    pub id: String,
    pub admin: bool,
    pub bots: u32,
    pub expires: i64,
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub at: i64,
    pub who: String,
    pub bot: String,
    pub what: String,
}

impl Auth {
    pub async fn accounts(&self) -> Result<Vec<Account>> {
        self.db(|db| {
            let mut query = db.prepare_cached(
                "SELECT id, name, admin, bots, hash IS NULL,
                 (SELECT count(*) FROM rights WHERE account = id AND level = 3),
                 (SELECT count(*) FROM rights WHERE account = id AND level < 3)
                 FROM accounts ORDER BY key",
            )?;
            let all = query.query_map([], |r| {
                Ok(Account {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    admin: r.get(2)?,
                    bots: r.get(3)?,
                    locked: r.get(4)?,
                    own: r.get(5)?,
                    shared: r.get(6)?,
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
                "SELECT id, admin, bots, expires FROM invites
                 WHERE account IS NULL AND expires > ?1 ORDER BY expires",
            )?;
            let all = query.query_map([now() as i64], |r| {
                Ok(Invite {
                    id: r.get(0)?,
                    admin: r.get(1)?,
                    bots: r.get(2)?,
                    expires: r.get(3)?,
                })
            })?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Liefert den Schluessel fuer den Link. Er laesst sich spaeter nicht mehr anzeigen.
    pub async fn invite(&self, admin: bool, bots: u32) -> Result<String> {
        check_bots(bots)?;
        self.change(move |tx| {
            tx.execute("DELETE FROM invites WHERE expires <= ?1", [now() as i64])?;
            let open: i64 = tx.query_row("SELECT count(*) FROM invites", [], |r| r.get(0))?;
            if open >= MAX_INVITES {
                return invalid("Es sind zu viele Einladungen offen. Ziehe zuerst welche zurück.");
            }
            add_invite(tx, None, admin, bots, INVITE)
        })
        .await
    }

    pub async fn revoke_invite(&self, invite: String) -> Result<()> {
        self.change(move |tx| {
            let query = "DELETE FROM invites WHERE id = ?1 AND account IS NULL";
            found(tx.execute(query, [invite])?)
        })
        .await
    }

    /// Loest einen Link ein: Eine Einladung legt ein Konto an, sonst bekommt ein
    /// vorhandenes ein neues Passwort. Liefert die Sitzung und den Namen.
    pub async fn join(
        &self,
        token: String,
        name: Option<String>,
        password: String,
    ) -> Result<(String, String)> {
        let invite = id(&token);
        let known = invite.clone();
        // Erst pruefen, dann rechnen: Ein falscher Link kostet den Server nichts.
        let account = self.db(move |db| open_invite(db, &known)).await?.0;
        let name = match (&account, name) {
            (Some(_), _) => None,
            (None, Some(name)) => Some(check_name(&name)?),
            (None, None) => return invalid("Gib einen Namen an."),
        };
        check_length(&password)?;
        let hash = self.hash(password).await?;
        self.change(move |tx| {
            let (account, admin, bots) = open_invite(tx, &invite)?;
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
                    add_account(tx, &name, &hash, admin, bots)?
                }
                (None, None) => return Err(Denied::Missing),
            };
            tx.execute("DELETE FROM invites WHERE id = ?1", [invite])?;
            let query = "SELECT name FROM accounts WHERE id = ?1";
            let name = tx.query_row(query, [&account], |r| r.get(0))?;
            Ok((add_session(tx, &account)?, name))
        })
        .await
    }

    /// Das alte Passwort gilt ab sofort nicht mehr. Liefert Name und Schluessel.
    pub async fn renew_password(&self, account: String) -> Result<(String, String)> {
        self.change(move |tx| {
            let name = name_of(tx, &account)?;
            Ok((name, renew(tx, &account)?))
        })
        .await
    }

    pub async fn rename(&self, account: String, name: String) -> Result<String> {
        let name = check_name(&name)?;
        self.change(move |tx| {
            let query = "SELECT 1 FROM accounts WHERE key = ?1 AND id <> ?2";
            if tx.prepare(query)?.exists([&key(&name), &account])? {
                return invalid("Diesen Namen gibt es schon.");
            }
            let query = "UPDATE accounts SET name = ?2, key = ?3 WHERE id = ?1";
            found(tx.execute(query, [&account, &name, &key(&name)])?)?;
            Ok(name)
        })
        .await
    }

    /// Liefert den Namen des Kontos.
    pub async fn change_account(&self, account: String, admin: bool, bots: u32) -> Result<String> {
        check_bots(bots)?;
        self.change(move |tx| {
            let query = "UPDATE accounts SET admin = ?2, bots = ?3 WHERE id = ?1";
            found(tx.execute(query, (&account, admin, bots))?)?;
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
            Ok(name)
        })
        .await
    }

    /// Alle Bots, auf die ein Konto Zugriff hat.
    pub async fn rights(&self, account: String) -> Result<HashMap<String, Level>> {
        self.db(move |db| {
            let mut query =
                db.prepare_cached("SELECT bot, level FROM rights WHERE account = ?1")?;
            let all = query.query_map([account], |r| Ok((r.get(0)?, read_level(r, 1)?)))?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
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
            tx.execute("DELETE FROM rights WHERE bot = ?1", [bot])?;
            Ok(())
        })
        .await
    }

    /// Entfernt Rechte an Bots, die es nicht mehr gibt, zum Beispiel nach einem Absturz.
    pub async fn keep_bots(&self, bots: Vec<String>) -> Result<()> {
        self.change(move |tx| {
            let mut query = tx.prepare("SELECT DISTINCT bot FROM rights")?;
            let known = query.query_map([], |r| r.get::<_, String>(0))?;
            for bot in known.collect::<rusqlite::Result<Vec<_>>>()? {
                if !bots.contains(&bot) {
                    tx.execute("DELETE FROM rights WHERE bot = ?1", [bot])?;
                }
            }
            Ok(())
        })
        .await
    }

    /// Haelt fest, wer was geaendert hat. Scheitert das, gilt die Aenderung trotzdem.
    pub async fn record(&self, who: &str, bot: &str, what: impl Into<String>) {
        let entry = (now() as i64, who.to_owned(), bot.to_owned(), what.into());
        let done = self.change(move |tx| {
            tx.execute("INSERT INTO history VALUES (?1, ?2, ?3, ?4)", entry)?;
            tx.execute(
                "DELETE FROM history WHERE rowid <= (SELECT max(rowid) FROM history) - ?1",
                [MAX_HISTORY],
            )?;
            Ok(())
        });
        // Der Grund steht schon im Protokoll.
        let _ = done.await;
    }

    /// Die letzten Aenderungen, die neueste zuerst.
    pub async fn history(&self) -> Result<Vec<Entry>> {
        self.db(|db| {
            let mut query = db.prepare_cached(
                "SELECT at, who, bot, what FROM history ORDER BY rowid DESC LIMIT 200",
            )?;
            let all = query.query_map([], |r| {
                Ok(Entry {
                    at: r.get(0)?,
                    who: r.get(1)?,
                    bot: r.get(2)?,
                    what: r.get(3)?,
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

fn found(rows: usize) -> Result<()> {
    match rows {
        0 => Err(Denied::Missing),
        _ => Ok(()),
    }
}

fn name_of(db: &Connection, account: &str) -> Result<String> {
    let query = "SELECT name FROM accounts WHERE id = ?1";
    let name = db.query_row(query, [account], |r| r.get(0)).optional()?;
    name.ok_or(Denied::Missing)
}

/// Ohne Admin koennte niemand mehr Konten verwalten.
fn keep_admin(db: &Connection) -> Result<()> {
    let mut query = db.prepare_cached("SELECT 1 FROM accounts WHERE admin = 1")?;
    match query.exists([])? {
        true => Ok(()),
        false => invalid("Mindestens ein Admin muss bleiben."),
    }
}

/// Loescht das Passwort und liefert den Schluessel fuer ein neues.
pub(super) fn renew(db: &Connection, account: &str) -> Result<String> {
    set_password(db, account, None)?;
    add_invite(db, Some(account), false, 0, NEW_PASSWORD)
}

fn add_invite(
    db: &Connection,
    account: Option<&str>,
    admin: bool,
    bots: u32,
    lasts: u64,
) -> Result<String> {
    let token = random()?;
    let expires = (now() + lasts) as i64;
    db.execute(
        "INSERT INTO invites VALUES (?1, ?2, ?3, ?4, ?5)",
        (id(&token), account, admin, bots, expires),
    )?;
    Ok(token)
}

fn open_invite(db: &Connection, invite: &str) -> Result<(Option<String>, bool, u32)> {
    let query = "SELECT account, admin, bots FROM invites WHERE id = ?1 AND expires > ?2";
    let found = db.query_row(query, (invite, now() as i64), |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    });
    found.optional()?.ok_or_else(|| {
        Denied::Invalid(
            "Dieser Link ist abgelaufen oder schon benutzt. Lass dir einen neuen geben.".into(),
        )
    })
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
        auth.join(token.into(), name, PASSWORD.into()).await
    }

    /// Ein Admin und ein Konto, das zwei Bots anlegen darf.
    async fn two() -> (Auth, String, String) {
        let auth = Auth::in_memory();
        let admin = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let invite = auth.invite(false, 2).await.unwrap();
        let anna = join(&auth, &invite, "Anna").await.unwrap();
        assert_eq!(anna.1, "Anna");
        (auth, admin, anna.0)
    }

    fn is_invalid<T>(result: Result<T>) -> bool {
        matches!(result, Err(Denied::Invalid(_)))
    }

    #[tokio::test]
    async fn invites_work_once_and_expire() {
        let (auth, _, anna) = two().await;
        let me = who(&auth, &anna).await;
        assert_eq!((me.admin, me.bots), (false, 2));

        let link = auth.invite(true, 0).await.unwrap();
        assert!(is_invalid(auth.invite(false, 101).await));
        // Ein vergebener Name verbraucht die Einladung nicht.
        assert!(is_invalid(join(&auth, &link, "ANNA").await));
        assert!(is_invalid(
            auth.join(link.clone(), None, PASSWORD.into()).await
        ));
        let bert = join(&auth, &link, "Bert").await.unwrap().0;
        assert!(who(&auth, &bert).await.admin);
        assert!(is_invalid(join(&auth, &link, "Carl").await));
        assert!(is_invalid(join(&auth, "", "Carl").await));

        let gone = auth.invite(false, 0).await.unwrap();
        let listed = auth.invites().await.unwrap().remove(0);
        // Aus der Liste laesst sich kein Link bauen.
        assert!(is_invalid(join(&auth, &listed.id, "Carl").await));
        auth.revoke_invite(listed.id.clone()).await.unwrap();
        assert_eq!(auth.revoke_invite(listed.id).await, Err(Denied::Missing));
        assert!(is_invalid(join(&auth, &gone, "Carl").await));

        let old = auth.invite(false, 0).await.unwrap();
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
        let old = auth.sign_in("a", "Anna".into(), PASSWORD.into()).await;
        assert_eq!(old, Err(Denied::Wrong));
        assert!(auth.accounts().await.unwrap()[0].locked);
        assert!(auth.invites().await.unwrap().is_empty());

        // Ein zweiter Link ersetzt den ersten.
        let (_, newer) = auth.renew_password(me.id.clone()).await.unwrap();
        let new = "das neue Passwort".to_owned();
        assert!(is_invalid(auth.join(link, None, new.clone()).await));
        let (token, name) = auth.join(newer, None, new.clone()).await.unwrap();
        assert_eq!(
            (who(&auth, &token).await.id, name.as_str()),
            (me.id, "Anna")
        );
        auth.sign_in("a", "Anna".into(), new).await.unwrap();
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
        assert_eq!(auth.rights(me.id.clone()).await.unwrap().len(), 1);
        auth.forget_bot("x".into()).await.unwrap();
        assert!(auth.rights(me.id.clone()).await.unwrap().is_empty());

        auth.claim(me.clone(), "e".into()).await.unwrap();
        assert_eq!(auth.remove_account(me.id.clone()).await.unwrap(), "Anna");
        assert!(auth.who(anna, None).await.unwrap().is_none());
        assert!(auth.rights(me.id.clone()).await.unwrap().is_empty());
        assert_eq!(auth.remove_account(me.id).await, Err(Denied::Missing));
    }

    #[tokio::test]
    async fn an_admin_always_remains() {
        let (auth, admin, anna) = two().await;
        let (chief, me) = (who(&auth, &admin).await, who(&auth, &anna).await);
        assert!(is_invalid(
            auth.change_account(chief.id.clone(), false, 0).await
        ));
        assert!(is_invalid(auth.remove_account(chief.id.clone()).await));
        auth.change_account(me.id.clone(), true, 0).await.unwrap();
        assert!(who(&auth, &anna).await.admin, "gilt sofort");
        auth.change_account(chief.id.clone(), false, 3)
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
    async fn history_keeps_the_newest_entries() {
        let auth = Auth::in_memory();
        for n in 0..5 {
            auth.record("Anna", "Nova", format!("Änderung {n}")).await;
        }
        let all = auth.history().await.unwrap();
        assert_eq!((all.len(), all[0].what.as_str()), (5, "Änderung 4"));
        lock(&auth.db)
            .execute(
                "UPDATE history SET rowid = rowid + 5000 WHERE rowid = 5",
                [],
            )
            .unwrap();
        auth.record("Anna", "Nova", "neu").await;
        assert_eq!(auth.history().await.unwrap().len(), 2);
    }
}
