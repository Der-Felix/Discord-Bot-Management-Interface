//! Briefe an Konten: Einladungen, vergessene Passwoerter und Hinweise zur Sicherheit.

use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{accounts::found, id, invalid, key, random, Auth, Denied, Result, Tries, MAX_SOURCES};
use crate::{
    discord::kit::now,
    mail::{self, is_here, Letter, Refused, Security, Server},
    manager::lock,
    secret::Secret,
};

const HOUR: Duration = Duration::from_secs(3600);
/// So lange gilt der Link zum Bestaetigen einer Adresse.
const CONFIRM: u64 = 86_400;
/// Hoechstens so viele Briefe je Stunde.
const MAX_FORGOTTEN: u32 = 3;
const MAX_FORGOTTEN_ALL: u32 = 200;
/// Einladungen, die ein Konto verschickt.
const MAX_INVITED: u32 = 30;
const MAX_NOTICES: u32 = 20;
const MAX_OUTAGES: u32 = 60;
/// Wartezeiten vor den Versuchen, falls der Mailserver gerade nicht antwortet.
const PAUSES: [u64; 4] = [0, 60, 600, 3600];
/// Andere Ports waeren ein Weg, ueber das Dashboard fremde Dienste anzusprechen.
const PORTS: [u16; 4] = [25, 465, 587, 2525];

/// Die Einstellungen ohne das Passwort. Das verlaesst den Server nie.
#[derive(Debug, PartialEq, Serialize)]
pub struct Mailer {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub user: String,
    pub password: bool,
    pub sender: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewMailer {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub user: String,
    /// Fehlt, wenn das gespeicherte bleiben soll.
    pub password: Option<String>,
    pub sender: String,
    /// Bekommt den Testbrief.
    pub to: String,
}

/// Die Adresse eines Kontos.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Contact {
    pub mail: Option<String>,
    /// Wartet auf die Bestaetigung.
    pub pending: Option<String>,
    /// Brief bei Ausfaellen der eigenen Bots.
    pub alerts: bool,
    /// Ohne Mailserver geht nichts hinaus.
    pub possible: bool,
}

/// Aenderungen, die der Besitzer eines Kontos sofort erfahren soll.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Device(String, String),
    Password,
    Second(bool),
    Passkey(String, bool),
    Address,
    Guessing,
    Rights,
}

impl Notice {
    fn text(&self) -> (&'static str, String) {
        match self {
            Self::Device(device, source) => (
                "Neue Anmeldung",
                format!(
                    "Gerade hat sich ein neues Gerät mit deinem Konto angemeldet:\n\
                     {device}, Adresse {source}."
                ),
            ),
            Self::Password => (
                "Passwort geändert",
                "Dein Passwort wurde gerade geändert.".into(),
            ),
            Self::Second(true) => (
                "Zwei-Faktor-Anmeldung eingeschaltet",
                "Dein Konto verlangt beim Anmelden ab jetzt zusätzlich einen Code.".into(),
            ),
            Self::Second(false) => (
                "Zwei-Faktor-Anmeldung ausgeschaltet",
                "Dein Konto verlangt beim Anmelden keinen Code aus der App mehr.".into(),
            ),
            Self::Passkey(name, true) => (
                "Neuer Passkey",
                format!("Zu deinem Konto gehört jetzt der Passkey „{name}“."),
            ),
            Self::Passkey(name, false) => (
                "Passkey entfernt",
                format!("Der Passkey „{name}“ gehört nicht mehr zu deinem Konto."),
            ),
            Self::Address => (
                "E-Mail-Adresse geändert",
                "Dein Konto benutzt ab jetzt eine andere E-Mail-Adresse.".into(),
            ),
            Self::Guessing => (
                "Viele falsche Passwörter",
                "Jemand hat mehrmals ein falsches Passwort für dein Konto eingegeben. \
                 Weitere Versuche werden jetzt gebremst."
                    .into(),
            ),
            Self::Rights => (
                "Deine Rechte haben sich geändert",
                "Ein Admin hat gerade geändert, was dein Konto darf.".into(),
            ),
        }
    }
}

pub(super) fn check_address(raw: &str) -> Result<String> {
    match mail::address(raw) {
        Some(address) => Ok(address),
        None => invalid("Das ist keine gültige E-Mail-Adresse."),
    }
}

fn is_host(host: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':');
    (1..=253).contains(&host.len()) && host.bytes().all(allowed)
}

type Row = (String, u16, String, String, Option<String>, String);

fn stored(db: &Connection) -> Result<Option<Row>> {
    let query = "SELECT host, port, tls, user, password, sender FROM mailer";
    let row = db.query_row(query, [], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
        ))
    });
    Ok(row.optional()?)
}

fn security(text: &str) -> Security {
    match text {
        "none" => Security::None,
        "starttls" => Security::Starttls,
        _ => Security::Tls,
    }
}

fn load(db: &Connection) -> Result<Option<Server>> {
    let Some((host, port, tls, user, password, sender)) = stored(db)? else {
        return Ok(None);
    };
    let password = match password {
        Some(sealed) => {
            let password = Secret::unseal_password(&sealed);
            if password.is_none() {
                tracing::error!("Das Passwort für den Mailserver ist nicht lesbar");
                return Err(Denied::Failed);
            }
            password
        }
        None => None,
    };
    Ok(Some(Server {
        host,
        port,
        security: security(&tls),
        user,
        password,
        sender,
    }))
}

impl Auth {
    /// Adresse des Dashboards fuer Links in Briefen.
    fn link(&self, end: &str) -> String {
        let home = lock(&self.home).clone();
        let home = home.as_deref();
        let home = home.unwrap_or("http://127.0.0.1:9090");
        format!("{home}/#{end}")
    }

    fn letter(&self, to: String, name: &str, subject: &str, text: &str) -> Letter {
        let greeting = match name {
            "" => "Hallo".to_owned(),
            name => format!("Hallo {name}"),
        };
        let home = self.link("");
        let home = home.trim_end_matches("/#");
        Letter {
            to,
            subject: subject.into(),
            text: format!(
                "{greeting},\n\n{text}\n\n--\nDiscord Bot Management Interface\n{home}\n\
                 Diese Nachricht kommt automatisch. Antworten liest niemand.\n"
            ),
        }
    }

    /// Hoechstens `most` Briefe je Stunde und Schluessel.
    pub(super) fn may_post(&self, key: String, most: u32) -> bool {
        let now = Instant::now();
        let mut all = lock(&self.posted);
        all.retain(|_, t| now.duration_since(t.last) < HOUR);
        if all.len() >= MAX_SOURCES {
            return false;
        }
        // `last` ist hier der Beginn der Stunde.
        let sent = all.entry(key).or_insert(Tries {
            count: 0,
            last: now,
        });
        sent.count += 1;
        sent.count <= most
    }

    /// Schickt im Hintergrund und versucht es bei Stoerungen spaeter noch einmal.
    fn post(&self, server: Server, letter: Letter) {
        let send = self.send.clone();
        tokio::spawn(async move {
            for pause in PAUSES {
                tokio::time::sleep(Duration::from_secs(pause)).await;
                match send(server.clone(), letter.clone()).await {
                    Err(Refused::Later) => {}
                    _ => return,
                }
            }
            tracing::warn!("Eine Nachricht ging nicht hinaus, der Mailserver antwortet nicht");
        });
    }

    /// Schickt sofort und sagt, ob es geklappt hat.
    async fn post_now(&self, letter: Letter) -> Result<()> {
        let Some(server) = self.db(|db| load(db)).await? else {
            return invalid("Es ist noch kein Mailserver eingerichtet.");
        };
        match (self.send)(server, letter).await {
            Ok(()) => Ok(()),
            Err(why) => invalid(why.to_string()),
        }
    }

    pub async fn mailer(&self) -> Result<Option<Mailer>> {
        self.db(|db| {
            let found = stored(db)?;
            Ok(
                found.map(|(host, port, tls, user, password, sender)| Mailer {
                    host,
                    port,
                    security: security(&tls),
                    user,
                    password: password.is_some(),
                    sender,
                }),
            )
        })
        .await
    }

    /// Speichert die Einstellungen nur, wenn ein Testbrief damit hinausgeht.
    pub async fn set_mailer(&self, new: NewMailer) -> Result<()> {
        let host = new.host.trim().to_ascii_lowercase();
        let user = new.user.trim().to_owned();
        if !is_host(&host) || user.len() > 254 || user.chars().any(char::is_control) {
            return invalid("Prüfe die Adresse des Mailservers und den Benutzernamen.");
        }
        if !is_here(&host) {
            if new.security == Security::None {
                return invalid(
                    "Ohne Verschlüsselung geht es nur mit einem Mailserver auf demselben Gerät.",
                );
            }
            if !PORTS.contains(&new.port) {
                return invalid("Mailserver nehmen Post auf Port 465, 587, 25 oder 2525 an.");
            }
        }
        let sender = check_address(&new.sender)?;
        let to = check_address(&new.to)?;
        let old = self.db(|db| stored(db)).await?;
        let (password, sealed) = match new.password.filter(|p| !p.is_empty()) {
            Some(raw) => {
                let password = Secret::parse_password(&raw);
                let sealed = password.as_ref().and_then(Secret::seal);
                if sealed.is_none() {
                    return invalid("Das Passwort lässt sich nicht verschlüsselt speichern.");
                }
                (password, sealed)
            }
            // Sonst liesse sich das gespeicherte an einen fremden Server schicken.
            None => match old {
                Some((h, p, _, u, Some(sealed), _)) if (&h, p, &u) == (&host, new.port, &user) => {
                    (Secret::unseal_password(&sealed), Some(sealed))
                }
                _ if user.is_empty() => (None, None),
                _ => return invalid("Gib das Passwort für diesen Mailserver ein."),
            },
        };
        let server = Server {
            host,
            port: new.port,
            security: new.security,
            user,
            password,
            sender,
        };
        let text = "Der Mailversand ist eingerichtet. Einladungen, neue Passwörter und \
                    Sicherheitshinweise kommen ab jetzt über diesen Mailserver.";
        let letter = self.letter(to, "", "Mailversand eingerichtet", text);
        if let Err(why) = (self.send)(server.clone(), letter).await {
            return invalid(why.to_string());
        }
        self.change(move |tx| {
            tx.execute("DELETE FROM mailer", [])?;
            let tls = match server.security {
                Security::Tls => "tls",
                Security::Starttls => "starttls",
                Security::None => "none",
            };
            tx.execute(
                "INSERT INTO mailer VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                (
                    server.host,
                    server.port,
                    tls,
                    server.user,
                    sealed,
                    server.sender,
                ),
            )?;
            Ok(())
        })
        .await
    }

    pub async fn drop_mailer(&self) -> Result<()> {
        self.db(|db| found(db.execute("DELETE FROM mailer", [])?))
            .await
    }

    /// Schickt eine Einladung. Geht sie nicht hinaus, gibt es sie auch nicht.
    pub async fn post_invite(&self, by: &super::Who, token: String, to: &str) -> Result<()> {
        let text = format!(
            "{} lädt dich zum Dashboard für Discord-Bots ein. Mit diesem Link legst du dein \
             Konto an, er gilt nur einmal:\n\n{}\n\nErwartest du keine Einladung, lösche \
             diese Nachricht einfach.",
            by.name,
            self.link(&format!("invite={token}"))
        );
        let to = check_address(to)?;
        // Sonst liesse sich der Mailserver fuer Werbung an Fremde benutzen.
        let sent = match self.may_post(format!("einladung {}", by.id), MAX_INVITED) {
            true => {
                let letter = self.letter(to, "", "Einladung zum Dashboard", &text);
                self.post_now(letter).await
            }
            false => invalid(format!(
                "Mehr als {MAX_INVITED} Einladungen in der Stunde verschickt das Dashboard nicht."
            )),
        };
        if sent.is_err() {
            self.revoke_invite(by, id(&token)).await?;
        }
        sent
    }

    pub async fn contact(&self, account: String) -> Result<Contact> {
        self.db(move |db| {
            let query = "SELECT mail, alerts, (SELECT mail FROM addresses
                         WHERE account = accounts.id AND expires > ?2)
                         FROM accounts WHERE id = ?1";
            let found = db.query_row(query, (account, now() as i64), |r| {
                Ok(Contact {
                    mail: r.get(0)?,
                    alerts: r.get(1)?,
                    pending: r.get(2)?,
                    possible: false,
                })
            });
            let contact = found.optional()?.ok_or(Denied::Missing)?;
            Ok(Contact {
                possible: stored(db)?.is_some(),
                ..contact
            })
        })
        .await
    }

    /// Schickt einen Link an die neue Adresse. Bis er benutzt ist, gilt die alte.
    pub async fn begin_address(&self, who: &super::Who, raw: &str) -> Result<()> {
        let mail = check_address(raw)?;
        if !self.may_post(format!("adresse {}", who.id), MAX_NOTICES) {
            return Err(Denied::Wait(HOUR.as_secs()));
        }
        let token = random()?;
        let entry = (
            id(&token),
            who.id.clone(),
            mail.clone(),
            (now() + CONFIRM) as i64,
        );
        self.change(move |tx| {
            let query = "INSERT OR REPLACE INTO addresses VALUES (?1, ?2, ?3, ?4)";
            tx.execute(query, entry)?;
            Ok(())
        })
        .await?;
        let text = format!(
            "Bestätige mit diesem Link, dass die Adresse zu deinem Konto gehört. Er gilt \
             24 Stunden:\n\n{}\n\nWarst du das nicht, lösche diese Nachricht einfach.",
            self.link(&format!("mail={token}"))
        );
        let letter = self.letter(mail, &who.name, "E-Mail-Adresse bestätigen", &text);
        let sent = self.post_now(letter).await;
        if sent.is_err() {
            self.drop_pending(who.id.clone()).await?;
        }
        sent
    }

    async fn drop_pending(&self, account: String) -> Result<()> {
        self.db(move |db| {
            db.execute("DELETE FROM addresses WHERE account = ?1", [account])?;
            Ok(())
        })
        .await
    }

    /// Den Link muss jemand oeffnen, der auch am Konto angemeldet ist.
    pub async fn confirm_address(&self, account: String, token: String) -> Result<()> {
        let old = self.owner(account.clone()).await?;
        self.change(move |tx| {
            let query = "DELETE FROM addresses WHERE id = ?1 AND account = ?2 AND expires > ?3
                         RETURNING mail";
            let known = (id(&token), &account, now() as i64);
            let mail = tx.query_row(query, known, |r| r.get(0)).optional()?;
            let Some(mail): Option<String> = mail else {
                return invalid("Dieser Link ist abgelaufen oder gehört zu einem anderen Konto.");
            };
            let query = "SELECT 1 FROM accounts WHERE mail = ?1 AND id <> ?2";
            if tx.prepare(query)?.exists([&mail, &account])? {
                return invalid("Diese Adresse gehört schon zu einem anderen Konto.");
            }
            let query = "UPDATE accounts SET mail = ?2 WHERE id = ?1";
            found(tx.execute(query, [account, mail])?)
        })
        .await?;
        self.tell(old, Notice::Address);
        Ok(())
    }

    pub async fn drop_address(&self, account: String) -> Result<()> {
        let old = self.owner(account.clone()).await?;
        self.change(move |tx| {
            tx.execute("DELETE FROM addresses WHERE account = ?1", [&account])?;
            let query = "UPDATE accounts SET mail = NULL, alerts = 0 WHERE id = ?1";
            found(tx.execute(query, [account])?)
        })
        .await?;
        self.tell(old, Notice::Address);
        Ok(())
    }

    pub async fn set_alerts(&self, account: String, on: bool) -> Result<()> {
        self.db(move |db| {
            let query = "UPDATE accounts SET alerts = ?2 WHERE id = ?1 AND mail IS NOT NULL";
            match db.execute(query, (account, on))? {
                0 => invalid("Hinterlege zuerst eine E-Mail-Adresse."),
                _ => Ok(()),
            }
        })
        .await
    }

    /// Zaehlt wie ein Anmeldeversuch. Danach antwortet der Server immer gleich, sonst
    /// verriete er, welche Konten es gibt.
    pub fn may_ask_for_link(&self, source: &str) -> Result<()> {
        self.count(source, Instant::now())
    }

    /// Schickt einen Link fuer ein neues Passwort, falls es das Konto gibt.
    pub async fn forgot(&self, text: String) -> Result<()> {
        let found = self.db(move |db| {
            let Some(server) = load(db)? else {
                return Ok(None);
            };
            let query = "SELECT id, name, mail FROM accounts WHERE (key = ?1 OR mail = ?1)
                         AND mail IS NOT NULL AND disabled = 0
                         AND coalesce(expires, ?2 + 1) > ?2";
            let found = db.query_row(query, (key(&text), now() as i64), |r| {
                Ok((server, r.get::<_, String>(0)?, r.get(1)?, r.get(2)?))
            });
            Ok(found.optional()?)
        });
        let Some((server, account, name, mail)): Option<(_, _, String, String)> = found.await?
        else {
            return Ok(());
        };
        // Erst jetzt, sonst verbrauchten erfundene Namen die Grenze fuer alle.
        let known = format!("vergessen {account}");
        let all = "vergessen".to_owned();
        if !self.may_post(known, MAX_FORGOTTEN) || !self.may_post(all, MAX_FORGOTTEN_ALL) {
            return Ok(());
        }
        let token = self.change(move |tx| Self::forgotten(tx, &account));
        let Some(token) = token.await? else {
            return Ok(());
        };
        let text = format!(
            "Mit diesem Link legst du ein neues Passwort fest. Er gilt 30 Minuten und nur \
             einmal:\n\n{}\n\nHast du das nicht angefordert, lösche diese Nachricht. Dein \
             bisheriges Passwort gilt weiter.",
            self.link(&format!("reset={token}"))
        );
        self.post(server, self.letter(mail, &name, "Neues Passwort", &text));
        Ok(())
    }

    /// Sagt dem Besitzer eines Kontos Bescheid, falls es eine Adresse hat.
    pub async fn notify(&self, account: &str, notice: Notice) {
        if let Ok(owner) = self.owner(account.to_owned()).await {
            self.tell(owner, notice);
        }
    }

    /// Mailserver, Name und Adresse, wenn ein Hinweis moeglich ist.
    async fn owner(&self, account: String) -> Result<Option<(Server, String, String)>> {
        self.db(move |db| {
            let query = "SELECT name, mail FROM accounts WHERE id = ?1 AND mail IS NOT NULL";
            let found = db.query_row(query, [account], |r| Ok((r.get(0)?, r.get(1)?)));
            let found: Option<(String, String)> = found.optional()?;
            // Ein kaputter Mailserver darf niemanden aufhalten.
            let server = load(db).ok().flatten();
            Ok(server
                .zip(found)
                .map(|(server, (name, mail))| (server, name, mail)))
        })
        .await
    }

    fn tell(&self, owner: Option<(Server, String, String)>, notice: Notice) {
        let Some((server, name, mail)) = owner else {
            return;
        };
        if !self.may_post(format!("hinweis {mail}"), MAX_NOTICES) {
            return;
        }
        let (subject, text) = notice.text();
        let text = format!(
            "{text}\n\nWarst du das nicht, ändere sofort dein Passwort und melde unter \
             „Konto“ alle Geräte ab."
        );
        self.post(server, self.letter(mail, &name, subject, &text));
    }

    pub(super) async fn warn_about_guessing(&self, account: String) {
        if !account.is_empty() {
            self.notify(&account, Notice::Guessing).await;
        }
    }

    /// Eine eigene Anmeldung bei YouTube gilt nicht mehr. Wie Ausfälle nur auf Wunsch.
    pub async fn report_login(&self, account: String, subject: &str, text: &str) {
        let wanted = self.contact(account.clone()).await;
        if !wanted.is_ok_and(|contact| contact.alerts) {
            return;
        }
        if let Ok(Some((server, name, mail))) = self.owner(account).await {
            if self.may_post(format!("ausfall {mail}"), MAX_OUTAGES) {
                self.post(server, self.letter(mail, &name, subject, text));
            }
        }
    }

    /// Ein Ausfall oder sein Ende, an alle, die das zu diesem Bot wissen wollen.
    pub async fn report_outage(&self, bot: &str, subject: &str, text: &str) {
        let bot = bot.to_owned();
        let found = self.db(move |db| {
            let Some(server) = load(db)? else {
                return Ok(None);
            };
            let mut query = db.prepare_cached(
                "SELECT name, mail FROM accounts a WHERE alerts = 1 AND mail IS NOT NULL
                 AND disabled = 0 AND coalesce(expires, ?2 + 1) > ?2 AND (admin = 1
                 OR EXISTS (SELECT 1 FROM rights WHERE account = a.id AND bot = ?1)
                 OR EXISTS (SELECT 1 FROM group_rights JOIN members USING (grp)
                            WHERE account = a.id AND bot IN (?1, '*')))",
            )?;
            let all = query.query_map((bot, now() as i64), |r| Ok((r.get(0)?, r.get(1)?)))?;
            let all: Vec<(String, String)> = all.collect::<rusqlite::Result<_>>()?;
            Ok(Some((server, all)))
        });
        let Ok(Some((server, all))) = found.await else {
            return;
        };
        for (name, mail) in all {
            if self.may_post(format!("ausfall {mail}"), MAX_OUTAGES) {
                self.post(server.clone(), self.letter(mail, &name, subject, text));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use futures::FutureExt;

    use super::*;
    use crate::auth::{NewInvite, Who};

    const PASSWORD: &str = "ein langes Passwort";

    type Box = Arc<Mutex<Vec<(String, Letter)>>>;

    async fn with_mail() -> (Auth, Who, Box) {
        let sent = Box::default();
        let own = sent.clone();
        let auth = Auth::in_memory().with_mail(Arc::new(move |server, letter| {
            let ok = !letter.to.starts_with("kaputt");
            lock(&own).push((server.host, letter));
            async move { ok.then_some(()).ok_or(Refused::Rejected) }.boxed()
        }));
        let token = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let me = auth.who(token, None).await.unwrap().unwrap().0;
        (auth, me, sent)
    }

    fn settings() -> NewMailer {
        NewMailer {
            host: "Mail.example.org".into(),
            port: 465,
            security: Security::Tls,
            user: "bmi".into(),
            password: Some("geheim".into()),
            sender: "bmi@example.org".into(),
            to: "chef@example.org".into(),
        }
    }

    async fn last(sent: &Box, count: usize) -> Letter {
        for _ in 0..4000 {
            if lock(sent).len() >= count {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let all = lock(sent);
        assert_eq!(all.len(), count, "{all:?}");
        all[count - 1].1.clone()
    }

    fn token(letter: &Letter, kind: &str) -> String {
        let (_, rest) = letter.text.split_once(&format!("#{kind}=")).unwrap();
        rest.split_whitespace().next().unwrap().to_owned()
    }

    async fn give_address(auth: &Auth, me: &Who, sent: &Box, to: &str) {
        let count = lock(sent).len() + 1;
        auth.begin_address(me, to).await.unwrap();
        let token = token(&last(sent, count).await, "mail");
        auth.confirm_address(me.id.clone(), token).await.unwrap();
    }

    #[tokio::test]
    async fn settings_need_a_working_server_and_keep_the_password() {
        let (auth, _, sent) = with_mail().await;
        let refused = |new| async { auth.set_mailer(new).await.is_err() };
        for bad in [
            NewMailer {
                host: "mail/x".into(),
                ..settings()
            },
            NewMailer {
                port: 6379,
                ..settings()
            },
            NewMailer {
                security: Security::None,
                ..settings()
            },
            NewMailer {
                sender: "x".into(),
                ..settings()
            },
            NewMailer {
                to: "kaputt@example.org".into(),
                ..settings()
            },
            NewMailer {
                password: None,
                ..settings()
            },
        ] {
            assert!(refused(bad).await);
        }
        assert_eq!(auth.mailer().await.unwrap(), None);
        auth.set_mailer(settings()).await.unwrap();
        let mailer = auth.mailer().await.unwrap().unwrap();
        assert_eq!(
            (mailer.host.as_str(), mailer.password),
            ("mail.example.org", true)
        );
        let raw: String = lock(&auth.db)
            .query_row("SELECT password FROM mailer", [], |r| r.get(0))
            .unwrap();
        assert!(!raw.contains("geheim"));
        // Ohne Passwort nur beim selben Server und Benutzer.
        let same = NewMailer {
            password: None,
            ..settings()
        };
        auth.set_mailer(same.clone()).await.unwrap();
        let evil = NewMailer {
            host: "evil.test".into(),
            ..same
        };
        assert!(refused(evil).await);
        assert!(lock(&sent)
            .iter()
            .all(|(host, _)| host == "mail.example.org"));
    }

    #[tokio::test]
    async fn forgotten_passwords_work_by_mail_only() {
        let (auth, me, sent) = with_mail().await;
        auth.set_mailer(settings()).await.unwrap();
        auth.forgot("Chef".into()).await.unwrap();
        give_address(&auth, &me, &sent, "Chef@example.org").await;
        let contact = auth.contact(me.id.clone()).await.unwrap();
        assert_eq!(contact.mail.as_deref(), Some("chef@example.org"));

        auth.forgot("niemand".into()).await.unwrap();
        auth.forgot("chef@example.org".into()).await.unwrap();
        let link = token(&last(&sent, 3).await, "reset");
        // Bis dahin gilt das alte Passwort.
        let enter = |password: &str| auth.sign_in("a", "Chef".into(), password.into(), None);
        enter(PASSWORD).await.unwrap();
        let new = "der Hamster trinkt Tee";
        auth.join(link.clone(), None, new.into()).await.unwrap();
        assert!(auth.join(link, None, new.into()).await.is_err());
        enter(new).await.unwrap();
        assert!(enter(PASSWORD).await.is_err());
        // Erfundene Namen verbrauchen nichts.
        for n in 0..2 * MAX_FORGOTTEN_ALL {
            auth.forgot(format!("niemand {n}")).await.unwrap();
        }
        // Niemand kann ein fremdes Postfach fluten.
        for _ in 0..10 {
            auth.forgot("chef@example.org".into()).await.unwrap();
        }
        last(&sent, 2 + MAX_FORGOTTEN as usize).await;
    }

    #[tokio::test]
    async fn invitations_reach_only_the_address() {
        let (auth, me, sent) = with_mail().await;
        auth.set_mailer(settings()).await.unwrap();
        let invite = |to: &str| NewInvite {
            admin: false,
            bots: 0,
            groups: Default::default(),
            hours: 1,
            uses: 1,
            days: None,
            mail: Some(to.into()),
        };
        let link = auth
            .invite(&me, invite("kaputt@example.org"))
            .await
            .unwrap();
        let failed = auth.post_invite(&me, link, "kaputt@example.org").await;
        assert!(failed.is_err());
        assert!(auth.invites().await.unwrap().is_empty());

        let link = auth.invite(&me, invite("anna@example.org")).await.unwrap();
        auth.post_invite(&me, link, "anna@example.org")
            .await
            .unwrap();
        let link = token(&last(&sent, 3).await, "invite");
        let joined = auth.join(link, Some("Anna".into()), PASSWORD.into());
        joined.await.unwrap();
        let all = auth.accounts().await.unwrap();
        assert_eq!(all[0].mail.as_deref(), Some("anna@example.org"));

        // Eine Adresse gehoert nur zu einem Konto, und der Link nur zum eigenen.
        auth.begin_address(&me, "anna@example.org").await.unwrap();
        let link = token(&last(&sent, 4).await, "mail");
        let foreign = auth.confirm_address(all[0].id.clone(), link.clone()).await;
        assert!(foreign.is_err());
        assert!(auth.confirm_address(me.id, link).await.is_err());
    }

    #[tokio::test]
    async fn a_rejected_login_is_mailed_only_on_request() {
        let (auth, me, sent) = with_mail().await;
        auth.set_mailer(settings()).await.unwrap();
        auth.begin_address(&me, "chef@example.org").await.unwrap();
        let link = token(&last(&sent, 2).await, "mail");
        auth.confirm_address(me.id.clone(), link).await.unwrap();
        let report = || auth.report_login(me.id.clone(), "Betreff", "die Anmeldung „Musik“");
        report().await;
        auth.set_alerts(me.id.clone(), true).await.unwrap();
        report().await;
        let letter = last(&sent, 3).await;
        assert_eq!(
            (letter.to.as_str(), letter.subject.as_str()),
            ("chef@example.org", "Betreff")
        );
        assert!(letter.text.contains("„Musik“"));
        auth.report_login("niemand".into(), "x", "y").await;
        last(&sent, 3).await;
    }
}
