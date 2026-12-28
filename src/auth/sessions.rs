//! Sitzungen: Wer hinter einer Anfrage steckt, wann sie ablaufen und welche Geraete
//! angemeldet sind.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{
    accounts::name_of, id, invalid, oldest, Auth, Denied, Result, Who, MIN_PASSWORD, PROVEN, TRIES,
};
use crate::{discord::kit::now, manager::lock};

/// So oft wird festgehalten, dass eine Sitzung noch benutzt wird.
const TOUCH: i64 = 60;
/// So lange gilt ein Geraet als bekannt.
pub const KNOWN: i64 = 180 * 86_400;
/// Mehr verlangt niemand sinnvoll. Dann waere ein Passkey die bessere Regel.
const MAX_LENGTH: usize = 64;
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;

/// Ein angemeldetes Geraet.
#[derive(Debug, Serialize)]
pub struct Seat {
    pub id: String,
    pub device: String,
    /// Von wo es sich angemeldet hat.
    pub address: String,
    /// Von wo es zuletzt kam.
    pub latest: String,
    pub created: i64,
    pub seen: i64,
    /// Das Geraet, das gerade fragt.
    pub own: bool,
}

/// Was ein Admin fuer alle festlegt.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    /// Zwei Faktoren fuer alle.
    pub second: bool,
    /// Stunden ohne Benutzung, bis sich ein Geraet neu anmeldet.
    pub idle: i64,
    /// Tage ohne Anmeldung, bis ein Konto gesperrt wird. 0: nie.
    pub inactive: i64,
    /// Neue Passwoerter mit bekannten Datenlecks vergleichen.
    pub leaked: bool,
    /// So viele Zeichen braucht ein Passwort mindestens.
    pub length: usize,
    /// Alle Konten sehen, wie ausgelastet der Server ist, nicht nur Admins.
    pub load: bool,
}

/// Das Konto zu einer gueltigen Sitzung.
pub(super) fn find(db: &Connection, session: String, outside: bool) -> Result<Option<Who>> {
    let now = now() as i64;
    let mut query = db.prepare_cached(
        "SELECT a.id, a.name, a.admin, max(a.bots, coalesce(g.bots, 0)),
                a.admin OR coalesce(g.users, 0), a.admin OR coalesce(g.history, 0),
                p.second, s.seen, s.proven,
                EXISTS (SELECT 1 FROM second WHERE account = a.id AND active = 1)
                OR EXISTS (SELECT 1 FROM passkeys WHERE account = a.id), a.short, s.latest
         FROM sessions s JOIN accounts a ON a.id = s.account JOIN policy p
         LEFT JOIN (SELECT m.account, max(bots) AS bots, max(users) AS users,
                    max(history) AS history FROM members m JOIN groups ON id = m.grp
                    WHERE m.account = (SELECT account FROM sessions WHERE id = ?1)) g
         ON g.account = a.id
         WHERE s.id = ?1 AND s.created > ?2 AND s.seen > ?3 - p.idle
         AND a.disabled = 0 AND coalesce(a.expires, ?3 + 1) > ?3",
    )?;
    let found = query.query_row((&session, oldest(), now), |r| {
        let (admin, users, history): (bool, bool, bool) = (r.get(2)?, r.get(4)?, r.get(5)?);
        let (second, has): (bool, bool) = (r.get(6)?, r.get(9)?);
        let special = admin || users || history;
        let who = Who {
            id: r.get(0)?,
            name: r.get(1)?,
            admin,
            bots: r.get(3)?,
            users,
            history,
            must: !has && (second || outside && special),
            short: r.get(10)?,
            session: session.clone(),
            proven: r.get(8)?,
            source: String::new(),
            latest: r.get(11)?,
        };
        Ok((who, r.get::<_, i64>(7)?))
    });
    let Some((who, seen)) = found.optional()? else {
        return Ok(None);
    };
    if now - seen >= TOUCH {
        db.execute(
            "UPDATE sessions SET seen = ?2 WHERE id = ?1",
            (&session, now),
        )?;
        db.execute(
            "UPDATE accounts SET seen = ?2 WHERE id = ?1",
            (&who.id, now),
        )?;
    }
    Ok(Some(who))
}

pub(super) fn is_blocked(db: &Connection, account: &str) -> Result<bool> {
    let query = "SELECT disabled OR coalesce(expires, ?2 + 1) <= ?2 FROM accounts WHERE id = ?1";
    let found = db.query_row(query, (account, now() as i64), |r| r.get(0));
    found.optional()?.ok_or(Denied::Missing)
}

/// Sperrt Konten, die lange niemand benutzt hat. Admins bleiben, sonst kaeme nach einer
/// langen Pause niemand mehr hinein.
pub(super) fn tidy(db: &Connection) -> Result<()> {
    let now = now() as i64;
    db.execute(
        "UPDATE accounts SET disabled = 1 WHERE admin = 0 AND disabled = 0
         AND (SELECT inactive FROM policy) > 0 AND seen < ?1 - (SELECT inactive FROM policy)",
        [now],
    )?;
    db.execute(
        "DELETE FROM sessions WHERE account IN (SELECT id FROM accounts
         WHERE disabled = 1 OR expires <= ?1) OR seen <= ?1 - (SELECT idle FROM policy)",
        [now],
    )?;
    db.execute("DELETE FROM devices WHERE seen < ?1", [now - KNOWN])?;
    db.execute("DELETE FROM addresses WHERE expires <= ?1", [now])?;
    db.execute("DELETE FROM invites WHERE expires <= ?1", [now])?;
    Ok(())
}

/// Aus der Angabe des Browsers das, was Menschen wiedererkennen.
fn device(agent: &str) -> String {
    let find = |all: &[(&str, &'static str)]| {
        let found = all.iter().find(|(mark, _)| agent.contains(mark));
        found.map(|(_, name)| *name)
    };
    let browser = find(&[
        ("Edg", "Edge"),
        ("OPR/", "Opera"),
        ("Firefox/", "Firefox"),
        ("FxiOS", "Firefox"),
        ("CriOS", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
        ("curl/", "curl"),
    ]);
    let system = find(&[
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        ("Mac OS X", "macOS"),
        ("Linux", "Linux"),
    ]);
    match (browser, system) {
        (Some(browser), Some(system)) => format!("{browser} auf {system}"),
        (Some(one), None) | (None, Some(one)) => one.into(),
        (None, None) => "Unbekanntes Gerät".into(),
    }
}

impl Who {
    /// Hat sich vor Kurzem ausgewiesen und darf Heikles tun.
    pub fn is_proven(&self) -> bool {
        now() as i64 - self.proven < PROVEN as i64
    }
}

impl Auth {
    /// Haelt fest, von welchem Geraet eine neue Sitzung kommt. Liefert dessen Namen, wenn
    /// das Konto es noch nicht kannte und schon andere hatte.
    /// `mark` steckt als Cookie im Browser und erkennt ihn auch in einem anderen Netz wieder.
    pub async fn describe(
        &self,
        token: String,
        agent: &str,
        (source, address): (&str, &str),
        mark: &str,
    ) -> Option<String> {
        let (device, source) = (device(agent), source.to_owned());
        let address = address.to_owned();
        let mark = (!mark.is_empty()).then(|| id(mark));
        let done = self.change(move |tx| {
            let session = id(&token);
            let query = "UPDATE sessions SET device = ?2, source = ?3, address = ?4, latest = ?4
                         WHERE id = ?1 RETURNING account";
            let values = (&session, &device, &source, &address);
            let account = tx.query_row(query, values, |r| r.get(0));
            let account: String = account.optional()?.ok_or(Denied::Missing)?;
            let own = id(&format!("{device}\n{source}"));
            let query = "SELECT count(*), coalesce(sum(id = ?2 OR id IS ?3), 0)
                         FROM devices WHERE account = ?1";
            let (all, same): (i64, i64) = tx.query_row(query, (&account, &own, &mark), |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
            for (id, source) in [(Some(own), &*source), (mark, "")] {
                let Some(id) = id else { continue };
                tx.execute(
                    "INSERT INTO devices VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT DO UPDATE SET seen = ?4",
                    (&account, id, source, now() as i64),
                )?;
            }
            Ok((all > 0 && same == 0).then_some(device))
        });
        done.await.ok().flatten()
    }

    /// Haelt fest, dass ein Geraet jetzt von einer anderen Adresse kommt.
    pub async fn moved(&self, session: String, address: String) -> Result<()> {
        self.db(move |db| {
            let query = "UPDATE sessions SET latest = ?2 WHERE id = ?1";
            db.execute(query, [session, address])?;
            Ok(())
        })
        .await
    }

    pub async fn seats(&self, who: &Who) -> Result<Vec<Seat>> {
        let (account, session) = (who.id.clone(), who.session.clone());
        self.db(move |db| {
            let mut query = db.prepare_cached(
                "SELECT id, device, iif(address = '', source, address), created, seen,
                        iif(latest = '', source, latest) FROM sessions
                 WHERE account = ?1 ORDER BY id = ?2 DESC, seen DESC",
            )?;
            let all = query.query_map([&account, &session], |r| {
                let id: String = r.get(0)?;
                Ok(Seat {
                    own: id == session,
                    id,
                    device: r.get(1)?,
                    address: r.get(2)?,
                    created: r.get(3)?,
                    seen: r.get(4)?,
                    latest: r.get(5)?,
                })
            })?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    pub async fn end_session(&self, account: String, session: String) -> Result<()> {
        self.db(move |db| {
            let query = "DELETE FROM sessions WHERE id = ?1 AND account = ?2";
            match db.execute(query, [session, account])? {
                0 => Err(Denied::Missing),
                _ => Ok(()),
            }
        })
        .await
    }

    /// Weist ein angemeldetes Geraet erneut aus, bevor es etwas Heikles tut.
    pub async fn prove(
        &self,
        source: &str,
        who: Who,
        password: String,
        code: Option<String>,
    ) -> Result<()> {
        self.check_password(source, &who.id, password).await?;
        self.with_code(source, who.id, code, move |tx, _| {
            mark_proven(tx, &who.session)
        })
        .await
    }

    pub async fn limits(&self) -> Result<Limits> {
        self.db(|db| {
            let query = "SELECT second, idle, inactive, leaked, length, load FROM policy";
            Ok(db.query_row(query, [], |r| {
                Ok(Limits {
                    second: r.get(0)?,
                    idle: r.get::<_, i64>(1)? / HOUR,
                    inactive: r.get::<_, i64>(2)? / DAY,
                    leaked: r.get(3)?,
                    length: r.get::<_, u32>(4)? as usize,
                    load: r.get(5)?,
                })
            })?)
        })
        .await
    }

    pub async fn set_limits(&self, account: String, new: Limits) -> Result<()> {
        if !(1..=168).contains(&new.idle) {
            return invalid("Geräte lassen sich nach 1 bis 168 Stunden abmelden.");
        }
        if new.inactive != 0 && !(7..=730).contains(&new.inactive) {
            return invalid("Konten lassen sich nach 7 bis 730 Tagen sperren, oder mit 0 nie.");
        }
        if !(MIN_PASSWORD..=MAX_LENGTH).contains(&new.length) {
            return invalid(format!(
                "Die Mindestlänge für Passwörter geht von {MIN_PASSWORD} bis {MAX_LENGTH} Zeichen."
            ));
        }
        self.change(move |tx| {
            if new.second && !super::second::has(tx, &account)? {
                return invalid("Richte zuerst für dein eigenes Konto einen zweiten Faktor ein.");
            }
            // Reicht jetzt weniger, prueft es die naechste Anmeldung neu.
            let query = "UPDATE accounts SET short = 0 WHERE (SELECT length FROM policy) > ?1";
            tx.execute(query, [new.length as i64])?;
            tx.execute(
                "UPDATE policy SET second = ?1, idle = ?2, inactive = ?3, leaked = ?4,
                 length = ?5, load = ?6",
                (
                    new.second,
                    new.idle * HOUR,
                    new.inactive * DAY,
                    new.leaked,
                    new.length as i64,
                    new.load,
                ),
            )?;
            name_of(tx, &account).map(drop)
        })
        .await
    }

    /// Eine gesperrte Adresse steht einmal im Verlauf, nicht jeder einzelne Versuch.
    pub(super) async fn note_guessing(&self, source: &str) {
        let full = lock(&self.tries)
            .get(source)
            .is_some_and(|t| t.count >= TRIES);
        if full {
            let what = "Anmeldung gesperrt: zu viele Fehlversuche";
            self.record("", "", what, source).await;
        }
    }
}

pub(super) fn mark_proven(db: &Connection, session: &str) -> Result<()> {
    let query = "UPDATE sessions SET proven = ?2 WHERE id = ?1";
    match db.execute(query, (session, now() as i64))? {
        0 => Err(Denied::Missing),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "ein langes Passwort";

    #[test]
    fn browsers_get_a_readable_name() {
        let edge =
            "Mozilla/5.0 (Windows NT 10.0) AppleWebKit/537.36 Chrome/130 Safari/537.36 Edg/130";
        let phone = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Version/18 Safari/604";
        assert_eq!(device(edge), "Edge auf Windows");
        assert_eq!(device(phone), "Safari auf iPhone");
        assert_eq!(device("<script>"), "Unbekanntes Gerät");
    }

    #[tokio::test]
    async fn sessions_end_without_use_and_new_devices_are_noticed() {
        let auth = Auth::in_memory();
        let token = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        assert_eq!(
            auth.describe(token.clone(), "Firefox/1 Linux", ("a", "a"), "x")
                .await,
            None
        );
        let enter = || auth.sign_in("a", "Chef".into(), PASSWORD.into(), None);
        let second = enter().await.unwrap();
        let seen = auth
            .describe(second.clone(), "Firefox/2 Linux", ("a", "a"), "x")
            .await;
        assert_eq!(seen, None, "dasselbe Gerät");
        let third = enter().await.unwrap();
        let seen = auth.describe(third.clone(), "Firefox/2 Linux", ("b", "b"), "x");
        assert_eq!(seen.await, None, "derselbe Browser in einem anderen Netz");
        let seen = auth
            .describe(third, "Firefox/2 Linux", ("c", "c"), "y")
            .await;
        assert_eq!(seen.as_deref(), Some("Firefox auf Linux"));

        let who = auth.who(second.clone(), None).await.unwrap().unwrap().0;
        let seats = auth.seats(&who).await.unwrap();
        assert_eq!((seats.len(), seats[0].own), (3, true));
        auth.end_session("fremd".into(), seats[1].id.clone())
            .await
            .unwrap_err();
        auth.end_session(who.id.clone(), seats[1].id.clone())
            .await
            .unwrap();
        assert_eq!(auth.seats(&who).await.unwrap().len(), 2);

        lock(&auth.db)
            .execute("UPDATE sessions SET seen = seen - 43200", [])
            .unwrap();
        assert!(auth.who(second, None).await.unwrap().is_none());
    }
}
