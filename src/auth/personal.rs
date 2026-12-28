//! Datenschutz fuer Konten: Auskunft, Loeschen des eigenen Kontos und was danach im
//! Verlauf noch an sie erinnert. Dazu die Einstellungen fuer das ganze Dashboard.

use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Map, Value};

use super::{Auth, Denied, Result, Who};
use crate::discord::kit::now;

/// So steht ein Konto im Verlauf, das es laenger nicht mehr gibt.
const FORMER: &str = "Früheres Konto";

/// Jede Zeile einer Abfrage als JSON, mit den Namen der Spalten.
fn rows(db: &Connection, query: &str, key: &str) -> Result<Vec<Value>> {
    use rusqlite::types::ValueRef;
    let mut query = db.prepare(query)?;
    let names: Vec<String> = query.column_names().map(|n| n.to_string()).collect();
    let mut rows = query.query([key])?;
    let mut all = vec![];
    while let Some(row) = rows.next()? {
        let mut line = Map::new();
        for (i, name) in names.iter().enumerate() {
            let value = match row.get_ref(i)? {
                ValueRef::Integer(n) => json!(n),
                ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                _ => Value::Null,
            };
            line.insert(name.clone(), value);
        }
        all.push(line.into());
    }
    Ok(all)
}

/// Merkt sich einen Namen, den es ab jetzt nicht mehr gibt.
pub(super) fn remember_former(tx: &Transaction, name: &str) -> Result<()> {
    tx.execute("INSERT INTO former VALUES (?1, ?2)", (name, now() as i64))?;
    Ok(())
}

/// Ersetzt einen Namen, wo er als ganzes Wort steht.
fn without(text: &str, name: &str) -> String {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(name) {
        let (before, after) = (&rest[..at], &rest[at + name.len()..]);
        let last = before.chars().last().or_else(|| out.chars().last());
        out.push_str(before);
        out.push_str(match word(last) || word(after.chars().next()) {
            true => name,
            false => FORMER,
        });
        rest = after;
    }
    out + rest
}

/// Nimmt Namen aus Eintraegen, die aelter als `before` sind, wenn es das Konto nicht mehr
/// gibt. Das gilt auch fuer Gaeste, die sich mit Discord angemeldet haben.
pub(super) fn forget_names(tx: &Transaction, before: i64) -> Result<()> {
    tx.execute(
        "UPDATE history SET who = ?1 WHERE at < ?2 AND who NOT IN ('', ?1)
         AND who NOT IN (SELECT name FROM accounts)",
        (FORMER, before),
    )?;
    let mut query = tx.prepare_cached("SELECT DISTINCT name FROM former WHERE at < ?1")?;
    let names = query.query_map([before], |r| r.get(0))?;
    for name in names.collect::<rusqlite::Result<Vec<String>>>()? {
        let used = "SELECT 1 FROM accounts WHERE name = ?1";
        if !tx.prepare_cached(used)?.exists([&name])? {
            let query = "SELECT rowid, what FROM history WHERE at < ?1 AND instr(what, ?2) > 0";
            let mut query = tx.prepare_cached(query)?;
            let found = query.query_map((before, &name), |r| Ok((r.get(0)?, r.get(1)?)))?;
            for (id, what) in found.collect::<rusqlite::Result<Vec<(i64, String)>>>()? {
                let query = "UPDATE history SET what = ?2 WHERE rowid = ?1";
                tx.execute(query, (id, without(&what, &name)))?;
            }
        }
    }
    tx.execute("DELETE FROM former WHERE at < ?1", [before])?;
    Ok(())
}

impl Auth {
    /// Alles, was ueber ein Konto gespeichert ist. Passwoerter und Schluessel liegen nur
    /// als Pruefsumme oder verschluesselt vor und gehoeren nicht dazu.
    pub async fn about(&self, account: String) -> Result<Value> {
        self.db(move |db| {
            let one = |query: &str| -> Result<Value> {
                Ok(rows(db, query, &account)?.pop().unwrap_or_default())
            };
            let all = |query: &str| rows(db, query, &account);
            let own = one(
                "SELECT name, mail AS email, admin, bots AS eigene_bots, created AS angelegt,
                 seen AS zuletzt_da, expires AS gilt_bis, alerts AS warnungen_per_mail
                 FROM accounts WHERE id = ?1",
            )?;
            if own.is_null() {
                return Err(Denied::Missing);
            }
            Ok(json!({
                "konto": own,
                "gruppen": all("SELECT name FROM groups JOIN members ON grp = id
                                WHERE account = ?1")?,
                "rechte": all("SELECT bot, level AS stufe FROM rights WHERE account = ?1")?,
                "angemeldete_geraete": all("SELECT device AS geraet,
                    iif(address = '', source, address) AS adresse_beim_anmelden,
                    iif(latest = '', source, latest) AS letzte_adresse,
                    created AS angemeldet, seen AS zuletzt_da FROM sessions WHERE account = ?1")?,
                "eigene_einstellungen": all("SELECT key AS name, value AS inhalt
                    FROM tastes WHERE account = ?1")?,
                "bekannte_geraete": all("SELECT source AS adresse, seen AS zuletzt_da
                    FROM devices WHERE account = ?1")?,
                "passkeys": all("SELECT name, place AS adresse, created AS angelegt,
                    used AS zuletzt_benutzt FROM passkeys WHERE account = ?1")?,
                "verlauf": all("SELECT at AS wann, bot, what AS was, source AS adresse
                    FROM history WHERE who = (SELECT name FROM accounts WHERE id = ?1)
                    ORDER BY rowid")?,
                "hinweis": "Zeiten stehen in Sekunden seit dem 1.1.1970 (UTC).",
            }))
        })
        .await
    }

    /// Loescht das eigene Konto. Der letzte Admin bleibt.
    pub async fn leave(&self, who: &Who) -> Result<()> {
        self.remove_account(who.id.clone()).await?;
        self.log(who, "", "Eigenes Konto gelöscht").await;
        Ok(())
    }

    /// Eine Einstellung fuer das ganze Dashboard.
    pub async fn setting<T: DeserializeOwned + Send + 'static>(
        &self,
        key: &'static str,
    ) -> Result<Option<T>> {
        self.db(move |db| {
            let query = "SELECT value FROM settings WHERE key = ?1";
            let found = db.query_row(query, [key], |r| r.get::<_, String>(0));
            Ok(match found.optional()? {
                Some(text) => serde_json::from_str(&text).ok(),
                None => None,
            })
        })
        .await
    }

    /// `None` entfernt sie.
    pub async fn set_setting<T: Serialize>(
        &self,
        key: &'static str,
        new: Option<&T>,
    ) -> Result<()> {
        let text = new.map(serde_json::to_string).transpose();
        let text = text.map_err(|_| Denied::Failed)?;
        self.change(move |tx| {
            match text {
                Some(text) => tx.execute(
                    "INSERT INTO settings VALUES (?1, ?2) ON CONFLICT DO UPDATE SET value = ?2",
                    [key, &text],
                )?,
                None => tx.execute("DELETE FROM settings WHERE key = ?1", [key])?,
            };
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::lock;

    const PASSWORD: &str = "ein langes Passwort";

    async fn chief() -> (Auth, Who) {
        let auth = Auth::in_memory();
        let token = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let me = auth.who(token, None).await.unwrap().unwrap().0;
        (auth, me)
    }

    #[test]
    fn only_whole_words_are_replaced() {
        for (text, name, wanted) in [
            ("Konto Ann gelöscht", "Ann", "Konto Früheres Konto gelöscht"),
            ("Konto Anna gelöscht", "Ann", "Konto Anna gelöscht"),
            (
                "Ann ist Admin, Ann",
                "Ann",
                "Früheres Konto ist Admin, Früheres Konto",
            ),
            ("aa a", "a", "aa Früheres Konto"),
            ("nichts", "Ann", "nichts"),
        ] {
            assert_eq!(without(text, name), wanted);
        }
    }

    #[tokio::test]
    async fn an_account_sees_everything_about_itself_but_no_secrets() {
        let (auth, me) = chief().await;
        auth.record("Chef", "Nova", "Bot erstellt", "203.0.113.7")
            .await;
        auth.record("Fremd", "Nova", "anderes", "203.0.113.8").await;
        let all = auth.about(me.id.clone()).await.unwrap();
        assert_eq!(all["konto"]["name"], "Chef");
        assert_eq!(all["angemeldete_geraete"].as_array().unwrap().len(), 1);
        assert_eq!(all["verlauf"][0]["was"], "Bot erstellt");
        let text = all.to_string();
        assert!(!text.contains("Fremd") && !text.contains("argon2") && !text.contains(&me.session));
        assert_eq!(auth.about("x".into()).await, Err(Denied::Missing));
    }

    #[tokio::test]
    async fn names_of_former_accounts_leave_the_history_after_a_while() {
        let (auth, me) = chief().await;
        // Der letzte Admin kann sich nicht selbst loeschen.
        assert!(auth.leave(&me).await.is_err());
        auth.execute(
            "INSERT INTO accounts (id, name, key, admin, bots, created) VALUES
             ('b', 'Bert', 'bert', 1, 0, 0)",
        );
        auth.record("Bert", "Nova", "Bot gestartet", "").await;
        auth.record("Chef", "Nova", "Freigegeben für Bert: Ansehen", "")
            .await;
        let bert = Who {
            id: "b".into(),
            name: "Bert".into(),
            ..me.clone()
        };
        auth.leave(&bert).await.unwrap();
        let has_bert = || {
            let query = "SELECT count(*) FROM history WHERE who = 'Bert' OR what LIKE '%Bert%'";
            let db = lock(&auth.db);
            db.query_row(query, [], |r| r.get::<_, u32>(0)).unwrap()
        };
        auth.record("Chef", "Nova", "neu", "").await;
        assert_eq!(has_bert(), 3);
        auth.execute(
            "UPDATE history SET at = at - 91 * 86400; UPDATE former SET at = at - 91 * 86400",
        );
        auth.record("Chef", "Nova", "neuer", "").await;
        assert_eq!(has_bert(), 0);
        let all = auth.history().await.unwrap();
        assert!(all
            .iter()
            .any(|e| e.what == "Freigegeben für Früheres Konto: Ansehen"));
        assert!(all.iter().any(|e| e.who == "Chef"));
        let db = lock(&auth.db);
        let left: u32 = db
            .query_row("SELECT count(*) FROM former", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[tokio::test]
    async fn settings_come_back() {
        let auth = Auth::in_memory();
        assert_eq!(auth.setting::<u32>("x").await, Ok(None));
        for n in [1, 2] {
            auth.set_setting("x", Some(&n)).await.unwrap();
            assert_eq!(auth.setting("x").await, Ok(Some(n)));
        }
        auth.set_setting::<u32>("x", None).await.unwrap();
        assert_eq!(auth.setting::<u32>("x").await, Ok(None));
    }
}
