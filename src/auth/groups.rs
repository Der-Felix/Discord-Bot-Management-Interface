//! Gruppen: Was mehrere Konten gemeinsam duerfen. Anlegen und aendern koennen sie nur Admins.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::{
    accounts::{found, read_level, MAX_OWN_BOTS},
    invalid, key, new_id, Auth, Denied, Level, Result, Who,
};

/// Statt einer Bot-ID: alle Bots, auch kuenftige.
pub(super) const ALL: &str = "*";
const MAX_GROUPS: i64 = 200;
const MAX_NAME: usize = 40;
const MAX_NOTE: usize = 200;
const MAX_RIGHTS: usize = 1000;

#[derive(Debug, Serialize)]
pub struct Group {
    pub id: String,
    pub members: u32,
    #[serde(flatten)]
    pub values: NewGroup,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewGroup {
    pub name: String,
    pub note: String,
    /// So viele eigene Bots darf jedes Mitglied anlegen.
    pub bots: u32,
    /// Mitglieder verwalten Benutzer, die nicht mehr duerfen als sie selbst.
    pub users: bool,
    /// Mitglieder sehen den Verlauf.
    pub history: bool,
    /// Bot oder `*` und was die Mitglieder damit duerfen. Besitzer wird man so nicht.
    pub rights: BTreeMap<String, Level>,
}

/// Fasst Paare zusammen: links wem, rechts welche Gruppen.
pub(super) fn lists(db: &Connection, query: &str) -> Result<HashMap<String, Vec<String>>> {
    let mut query = db.prepare_cached(query)?;
    let mut rows = query.query([])?;
    let mut all: HashMap<String, Vec<String>> = HashMap::new();
    while let Some(row) = rows.next()? {
        all.entry(row.get(0)?).or_default().push(row.get(1)?);
    }
    Ok(all)
}

pub(super) fn of(db: &Connection, account: &str) -> Result<BTreeSet<String>> {
    let mut query = db.prepare_cached("SELECT grp FROM members WHERE account = ?1")?;
    let all = query.query_map([account], |r| r.get(0))?;
    Ok(all.collect::<rusqlite::Result<_>>()?)
}

/// Ob ein Konto durch eine Gruppe Benutzer verwaltet.
pub(super) fn manages(db: &Connection, account: &str) -> Result<bool> {
    let mut query = db.prepare_cached(
        "SELECT 1 FROM members JOIN groups ON id = grp WHERE account = ?1 AND users = 1",
    )?;
    Ok(query.exists([account])?)
}

pub(super) fn is_manager(db: &Connection, group: &str) -> Result<bool> {
    let mut query = db.prepare_cached("SELECT 1 FROM groups WHERE id = ?1 AND users = 1")?;
    Ok(query.exists([group])?)
}

pub(super) fn put(db: &Connection, account: &str, groups: &BTreeSet<String>) -> Result<()> {
    db.execute("DELETE FROM members WHERE account = ?1", [account])?;
    for group in groups {
        let query = "INSERT INTO members SELECT ?1, id FROM groups WHERE id = ?2";
        found(db.execute(query, [account, group])?)?;
    }
    Ok(())
}

fn check(new: NewGroup) -> Result<NewGroup> {
    let (name, note) = (new.name.trim().to_owned(), new.note.trim().to_owned());
    let is_text = |text: &str| !text.chars().any(char::is_control);
    if !(2..=MAX_NAME).contains(&name.chars().count()) || !is_text(&name) {
        return invalid(format!("Der Name braucht 2 bis {MAX_NAME} Zeichen."));
    }
    if note.chars().count() > MAX_NOTE || !is_text(&note) {
        return invalid(format!(
            "Die Beschreibung darf höchstens {MAX_NOTE} Zeichen haben."
        ));
    }
    if new.bots > MAX_OWN_BOTS || new.rights.len() > MAX_RIGHTS {
        return invalid("So viele Bots sind für eine Gruppe nicht möglich.");
    }
    if new.rights.values().any(|level| *level == Level::Owner) {
        return invalid("Eine Gruppe kann Bots ansehen oder verwalten, aber nicht besitzen.");
    }
    Ok(NewGroup { name, note, ..new })
}

impl Auth {
    pub async fn groups(&self) -> Result<Vec<Group>> {
        self.db(|db| {
            let mut query = db.prepare_cached("SELECT grp, bot, level FROM group_rights")?;
            let mut rows = query.query([])?;
            let mut rights: HashMap<String, BTreeMap<String, Level>> = HashMap::new();
            while let Some(row) = rows.next()? {
                let own = rights.entry(row.get(0)?).or_default();
                own.insert(row.get(1)?, read_level(row, 2)?);
            }
            let mut query = db.prepare_cached(
                "SELECT id, name, note, bots, users, history,
                 (SELECT count(*) FROM members WHERE grp = id) FROM groups ORDER BY key",
            )?;
            let all = query.query_map([], |r| {
                let id: String = r.get(0)?;
                Ok(Group {
                    values: NewGroup {
                        name: r.get(1)?,
                        note: r.get(2)?,
                        bots: r.get(3)?,
                        users: r.get(4)?,
                        history: r.get(5)?,
                        rights: rights.remove(&id).unwrap_or_default(),
                    },
                    members: r.get(6)?,
                    id,
                })
            })?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Wer kein Admin ist, sieht nur bei eigenen Gruppen, fuer welche Bots sie gelten.
    pub async fn groups_for(&self, who: &Who) -> Result<Vec<Group>> {
        let mut all = self.groups().await?;
        if !who.admin {
            let account = who.id.clone();
            let own = self.db(move |db| of(db, &account)).await?;
            let others = all.iter_mut().filter(|group| !own.contains(&group.id));
            others.for_each(|group| group.values.rights.clear());
        }
        Ok(all)
    }

    /// Legt eine Gruppe an oder aendert die mit dieser ID. Liefert den Namen.
    pub async fn save_group(&self, id: Option<String>, new: NewGroup) -> Result<String> {
        let new = check(new)?;
        self.change(move |tx| {
            let is_new = id.is_none();
            let id = id.unwrap_or_else(new_id);
            let query = "SELECT 1 FROM groups WHERE key = ?1 AND id <> ?2";
            if tx.prepare(query)?.exists([&key(&new.name), &id])? {
                return invalid("Eine Gruppe mit diesem Namen gibt es schon.");
            }
            let count: i64 = tx.query_row("SELECT count(*) FROM groups", [], |r| r.get(0))?;
            if is_new && count >= MAX_GROUPS {
                return invalid(format!("Mehr als {MAX_GROUPS} Gruppen sind nicht möglich."));
            }
            let query = match is_new {
                true => "INSERT INTO groups VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                false => {
                    "UPDATE groups SET name = ?2, key = ?3, note = ?4, bots = ?5, users = ?6,
                     history = ?7 WHERE id = ?1"
                }
            };
            let values = (
                &id,
                &new.name,
                key(&new.name),
                &new.note,
                new.bots,
                new.users,
                new.history,
            );
            found(tx.execute(query, values)?)?;
            tx.execute("DELETE FROM group_rights WHERE grp = ?1", [&id])?;
            for (bot, level) in &new.rights {
                let query = "INSERT INTO group_rights VALUES (?1, ?2, ?3)";
                tx.execute(query, (&id, bot, *level as i64))?;
            }
            Ok(new.name)
        })
        .await
    }

    /// Die Mitglieder behalten ihre Konten und verlieren nur, was die Gruppe ihnen gab.
    pub async fn remove_group(&self, id: String) -> Result<String> {
        self.change(move |tx| {
            let query = "DELETE FROM groups WHERE id = ?1 RETURNING name";
            let mut query = tx.prepare(query)?;
            let mut rows = query.query([id])?;
            let row = rows.next()?.ok_or(Denied::Missing)?;
            Ok(row.get(0)?)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{NewInvite, NewRights};

    const PASSWORD: &str = "ein langes Passwort";

    async fn who(auth: &Auth, token: &str) -> Who {
        auth.who(token.into(), None).await.unwrap().unwrap().0
    }

    fn invite(groups: &[&String], bots: u32) -> NewInvite {
        NewInvite {
            admin: false,
            bots,
            groups: groups.iter().map(|g| (*g).clone()).collect(),
            hours: 1,
            uses: 2,
            days: Some(1),
            mail: None,
        }
    }

    async fn join(auth: &Auth, by: &Who, name: &str, new: NewInvite) -> Who {
        let link = auth.invite(by, new).await.unwrap();
        let name = Some(name.to_owned());
        let joined = auth.join(link, name, PASSWORD.into()).await.unwrap();
        who(auth, &joined.0.unwrap()).await
    }

    fn group(name: &str, users: bool, rights: &[(&str, Level)]) -> NewGroup {
        NewGroup {
            name: name.into(),
            bots: 2,
            users,
            rights: rights.iter().map(|(b, l)| ((*b).into(), *l)).collect(),
            ..Default::default()
        }
    }

    async fn id_of(auth: &Auth, name: &str) -> String {
        let all = auth.groups().await.unwrap().into_iter();
        let mut all = all.filter(|g| g.values.name == name);
        all.next().unwrap().id
    }

    #[tokio::test]
    async fn groups_give_rights_and_take_them_back() {
        let auth = Auth::in_memory();
        let chief = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let chief = who(&auth, &chief).await;
        let new = group("Team", false, &[("*", Level::View), ("a", Level::Edit)]);
        auth.save_group(None, new.clone()).await.unwrap();
        assert!(auth.save_group(None, new).await.is_err(), "Name vergeben");
        let owner = group("Zuviel", false, &[("a", Level::Owner)]);
        assert!(auth.save_group(None, owner).await.is_err());

        let team = id_of(&auth, "Team").await;
        let anna = join(&auth, &chief, "Anna", invite(&[&team], 0)).await;
        assert_eq!((anna.admin, anna.bots, anna.users), (false, 2, false));
        let rights = auth.rights(anna.id.clone()).await.unwrap();
        assert_eq!(rights.of("a"), Some(Level::Edit));
        assert_eq!(rights.of("neu"), Some(Level::View));
        auth.keep_bots(vec![]).await.unwrap();
        let rights = auth.rights(anna.id.clone()).await.unwrap();
        assert_eq!(rights.of("a"), Some(Level::View), "alle bleibt bestehen");

        assert_eq!(auth.remove_group(team.clone()).await.unwrap(), "Team");
        assert_eq!(auth.remove_group(team).await, Err(Denied::Missing));
        let rights = auth.rights(anna.id).await.unwrap();
        assert_eq!(rights.of("a"), None);
    }

    #[tokio::test]
    async fn managers_cannot_give_more_than_they_have() {
        let auth = Auth::in_memory();
        let chief = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let chief = who(&auth, &chief).await;
        for new in [
            group("Leitung", true, &[]),
            group("Team", false, &[]),
            group("Fremd", false, &[]),
        ] {
            auth.save_group(None, new).await.unwrap();
        }
        let lead = id_of(&auth, "Leitung").await;
        let team = id_of(&auth, "Team").await;
        let other = id_of(&auth, "Fremd").await;
        let max = join(&auth, &chief, "Max", invite(&[&lead, &team], 0)).await;
        assert!(max.users && !max.admin);
        let anna = join(&auth, &max, "Anna", invite(&[&team], 2)).await;

        let refused = |r: Result<String>| matches!(r, Err(Denied::Forbidden(_)));
        for bad in [invite(&[&other], 0), invite(&[&lead], 0), invite(&[], 3)] {
            assert!(refused(auth.invite(&max, bad).await));
        }
        let admin = NewInvite {
            admin: true,
            uses: 1,
            ..invite(&[], 0)
        };
        assert!(refused(auth.invite(&max, admin).await));

        let set = |bots, groups: &[&String]| NewRights {
            bots,
            groups: groups.iter().map(|g| (*g).clone()).collect(),
            ..Default::default()
        };
        let change = |by: &Who, whose: &Who, new| {
            let (by, whose) = (by.clone(), whose.id.clone());
            let auth = &auth;
            async move { auth.change_account(&by, whose, new).await }
        };
        for (whose, new) in [
            (&chief, set(0, &[])),
            (&max, set(2, &[&lead, &team, &other])),
            (&anna, set(2, &[&team, &other])),
            (&anna, set(3, &[&team])),
        ] {
            assert!(refused(change(&max, whose, new).await));
        }
        // Wer in einer fremden Gruppe ist, geht Max nichts an.
        change(&chief, &anna, set(9, &[&team, &other]))
            .await
            .unwrap();
        for groups in [&[&team][..], &[&team, &other]] {
            assert!(refused(change(&max, &anna, set(9, groups)).await));
        }
        change(&chief, &anna, set(9, &[&team])).await.unwrap();
        // Eine hoehere Zahl vom Admin darf stehen bleiben.
        change(&max, &anna, set(9, &[])).await.unwrap();
        let blocked = NewRights {
            disabled: true,
            ..set(9, &[])
        };
        change(&max, &anna, blocked.clone()).await.unwrap();
        let enter = auth.sign_in("a", "Anna".into(), PASSWORD.into(), None);
        assert_eq!(enter.await, Err(Denied::Blocked));
        change(&max, &anna, set(9, &[])).await.unwrap();
        // Mit einem Bot, den Max nicht hat, entsperrt sie nur noch ein Admin.
        let owner = Some(Level::Owner);
        auth.share(true, "geheim".into(), "Anna".into(), owner)
            .await
            .unwrap();
        change(&max, &anna, blocked).await.unwrap();
        assert!(refused(change(&max, &anna, set(9, &[])).await));
        change(&chief, &anna, set(9, &[])).await.unwrap();

        // Nur eigene Gruppen zeigen, fuer welche Bots sie gelten.
        let secret = group("Fremd", false, &[("geheim", Level::View)]);
        auth.save_group(Some(other.clone()), secret).await.unwrap();
        let shown = |all: Vec<Group>| all.iter().map(|g| g.values.rights.len()).sum::<usize>();
        assert_eq!(shown(auth.groups_for(&max).await.unwrap()), 0);
        assert_eq!(shown(auth.groups_for(&chief).await.unwrap()), 1);

        // Verliert Max das Recht, gelten auch seine offenen Einladungen nicht mehr.
        let link = auth.invite(&max, invite(&[&team], 0)).await.unwrap();
        change(&chief, &max, set(0, &[&team])).await.unwrap();
        let late = auth.join(link, Some("Eva".into()), PASSWORD.into());
        assert!(matches!(late.await, Err(Denied::Invalid(_))));
    }

    #[tokio::test]
    async fn invitations_end_with_the_rights_of_their_creator() {
        let auth = Auth::in_memory();
        let chief = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let chief = who(&auth, &chief).await;
        for new in [group("Leitung", true, &[]), group("Team", false, &[])] {
            auth.save_group(None, new).await.unwrap();
        }
        let lead = id_of(&auth, "Leitung").await;
        let team = id_of(&auth, "Team").await;
        let set = |admin, groups: &[&String]| NewRights {
            admin,
            groups: groups.iter().map(|g| (*g).clone()).collect(),
            ..Default::default()
        };
        let max = join(&auth, &chief, "Max", invite(&[&lead, &team], 0)).await;
        let change = |new| auth.change_account(&chief, max.id.clone(), new);
        let late =
            |link: &String, name: &str| auth.join(link.clone(), Some(name.into()), PASSWORD.into());
        let ended = |r: Result<_>| matches!(r, Err(Denied::Invalid(_)));

        // Als Admin eine Einladung fuer Admins erstellt, danach nur noch Verwalter.
        change(set(true, &[])).await.unwrap();
        let admin = NewInvite {
            admin: true,
            uses: 1,
            ..invite(&[], 0)
        };
        let now = Who {
            admin: true,
            ..max.clone()
        };
        let link = auth.invite(&now, admin).await.unwrap();
        change(set(false, &[&lead, &team])).await.unwrap();
        assert!(ended(late(&link, "Eva").await));

        let link = auth.invite(&max, invite(&[&team], 2)).await.unwrap();
        late(&link, "Eva").await.unwrap();
        // Nicht mehr in der Gruppe, in die er einlaedt.
        change(set(false, &[&lead])).await.unwrap();
        assert!(ended(late(&link, "Udo").await));
        change(set(false, &[&lead, &team])).await.unwrap();
        // Die Gruppe darf inzwischen selbst Benutzer verwalten.
        let more = group("Team", true, &[]);
        auth.save_group(Some(team.clone()), more).await.unwrap();
        assert!(ended(late(&link, "Udo").await));
        let less = group("Team", false, &[]);
        auth.save_group(Some(team.clone()), less).await.unwrap();
        // Abgelaufen.
        let query = "UPDATE accounts SET expires = 1 WHERE key = 'max'";
        auth.execute(query);
        assert!(ended(late(&link, "Udo").await));
        auth.execute("UPDATE accounts SET expires = NULL");
        late(&link, "Udo").await.unwrap();
    }
}
