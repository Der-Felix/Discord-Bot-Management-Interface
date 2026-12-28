//! Regeln fuer Passwoerter: lang genug, nicht leicht zu erraten und nicht aus einem
//! bekannten Datenleck.

use std::{collections::HashSet, sync::Arc, time::Duration};

use argon2::{Algorithm, Argon2, Params, Version};
use futures::{future::BoxFuture, FutureExt};
use sha1::{Digest, Sha1};

use super::{invalid, Auth, Result};

pub const MIN_PASSWORD: usize = 12;
pub const MAX_PASSWORD: usize = 200;
/// Nur Ziffern und Zeichen sind schneller durchprobiert, deshalb muessen es mehr sein.
const MIN_WITHOUT_LETTERS: usize = 20;
/// So viele verschiedene Zeichen braucht es mindestens.
const MIN_DIFFERENT: usize = 6;

/// 64 MiB und drei Durchlaeufe, die Empfehlung aus RFC 9106 fuer Server.
pub(super) const COST: &str = "$argon2id$v=19$m=65536,t=3,p=4$";
/// Passt zu keinem Passwort. Damit dauert ein unbekannter Name so lange wie ein bekannter.
pub(super) const NOBODY: &str = "$argon2id$v=19$m=65536,t=3,p=4$AAAAAAAAAAAAAAAAAAAAAA\
                                 $AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

pub(super) fn argon() -> Argon2<'static> {
    let params = Params::new(65536, 3, 4, None).expect("feste, gültige Werte");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Woerter, mit denen Passwortlisten anfangen, und Tastenreihen.
const COMMON: &str = "passwort password passwd kennwort geheim secret hallo hello willkommen \
    welcome admin administrator root user benutzer gast guest test tester testing demo login \
    anmelden master chef boss server discord discordbot bot botmanager manager dashboard \
    qwertz qwertzuiop qwerty qwertyuiop asdf asdfgh asdfghjkl yxcvbnm zxcvbnm yxcvbn qwer \
    qaywsx qazwsx abc abcd abcde abcdef abcdefg abcdefgh abcdefghijkl abcdefghijklmnopqrstuvwxyz \
    schatz schatzi liebe iloveyou ichliebedich loveyou engel angel baby prinzessin princess \
    sonnenschein sunshine sommer summer winter herbst fruehling spring januar februar maerz april \
    mai juni juli august september oktober november dezember montag dienstag mittwoch donnerstag \
    freitag samstag sonntag monday friday sunday deutschland germany berlin hamburg muenchen \
    fussball football baseball basketball bayern dortmund schalke borussia ferrari porsche mercedes \
    computer internet windows linux ubuntu google facebook instagram minecraft fortnite pokemon \
    starwars superman batman spiderman dragon monkey shadow killer hunter tiger freedom letmein \
    trustno changeme default nichts keine ficken arschloch scheisse michael daniel thomas andreas \
    alexander stefan christian florian jessica nicole julia sabrina samsung iphone pferd hund katze";

/// Fragt nach allen Pruefsummen, die mit diesen fuenf Zeichen beginnen.
pub type Lookup = Arc<dyn Fn(String) -> BoxFuture<'static, Option<String>> + Send + Sync>;

/// Der Dienst „Have I Been Pwned“. Er sieht nur die ersten fuenf Zeichen einer Pruefsumme,
/// die auf Hunderte Passwoerter passen, und nie das Passwort oder den Namen.
pub fn known_leaks() -> Lookup {
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .user_agent("discord-bmi")
        .build();
    Arc::new(move |start| {
        let client = client.as_ref().ok().cloned();
        async move {
            let url = format!("https://api.pwnedpasswords.com/range/{start}");
            // Mit Fuellzeilen verraet auch die Laenge der Antwort nichts.
            let ask = client?.get(url).header("Add-Padding", "true").send();
            let answer = ask.await.ok()?.error_for_status().ok()?;
            answer.text().await.ok()
        }
        .boxed()
    })
}

/// Ob die Antwort des Dienstes den Rest der Pruefsumme nennt. Fuellzeilen haben die Zahl 0.
fn lists(answer: &str, rest: &str) -> bool {
    let mut lines = answer
        .lines()
        .filter_map(|line| line.trim().split_once(':'));
    lines.any(|(end, count)| end.eq_ignore_ascii_case(rest) && count.trim() != "0")
}

/// `wwwwww` und `abcabc` bestehen aus einem kurzen Stueck, das sich wiederholt.
fn unit(text: &str) -> &str {
    let ends = text.char_indices().map(|(at, _)| at).skip(1);
    for end in ends.filter(|end| end * 2 <= text.len()) {
        let piece = &text[..end];
        if text.len().is_multiple_of(end)
            && text.as_bytes().chunks(end).all(|c| c == piece.as_bytes())
        {
            return piece;
        }
    }
    text
}

fn plain(letter: char) -> char {
    match letter {
        '0' => 'o',
        '1' | '!' => 'i',
        '3' => 'e',
        '4' | '@' => 'a',
        '5' | '$' => 's',
        '7' => 't',
        other => other,
    }
}

fn weak(password: &str, name: &str) -> Option<&'static str> {
    let lower = password.to_lowercase();
    let different: HashSet<_> = lower.chars().collect();
    if different.len() < MIN_DIFFERENT {
        return Some("Das Passwort besteht aus zu wenigen verschiedenen Zeichen.");
    }
    let letters: String = lower.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() && lower.chars().count() < MIN_WITHOUT_LETTERS {
        return Some("Nur Ziffern und Zeichen reichen nicht. Nimm auch Wörter dazu.");
    }
    let swapped: String = lower.chars().map(plain).collect();
    let swapped: String = swapped.chars().filter(|c| c.is_alphabetic()).collect();
    // Hinten angehaengte Ziffern werden beim Tauschen zu Buchstaben, deshalb auch ohne sie.
    let start = lower.trim_end_matches(|c: char| !c.is_alphabetic());
    let start: String = start
        .chars()
        .map(plain)
        .filter(|c| c.is_alphabetic())
        .collect();
    let known: HashSet<_> = COMMON.split_whitespace().collect();
    if [&letters, &swapped, &start]
        .iter()
        .any(|text| known.contains(unit(text)))
    {
        return Some("Das Passwort ist leicht zu erraten. Nimm mehrere Wörter hintereinander.");
    }
    let name = name.trim().to_lowercase();
    if name.chars().count() >= 3 && lower.contains(&name) {
        let rest = lower.replace(&name, "");
        let least = match rest.contains(char::is_alphabetic) {
            true => MIN_PASSWORD - 4,
            false => MIN_WITHOUT_LETTERS,
        };
        if rest.chars().count() < least {
            return Some("Das Passwort besteht fast nur aus dem Namen.");
        }
    }
    None
}

pub(super) fn check_length(password: &str, least: usize) -> Result<()> {
    let length = password.chars().count();
    if (least.max(MIN_PASSWORD)..=MAX_PASSWORD).contains(&length) {
        return Ok(());
    }
    invalid(format!(
        "Das Passwort braucht {least} bis {MAX_PASSWORD} Zeichen."
    ))
}

impl Auth {
    /// Prueft ein neues Passwort. Antwortet der Dienst nicht, gelten nur die eigenen Regeln.
    pub(super) async fn check_new(&self, password: &str, name: &str) -> Result<()> {
        let rules = self.limits().await?;
        check_length(password, rules.length)?;
        if let Some(why) = weak(password, name) {
            return invalid(why);
        }
        let (Some(lookup), true) = (&self.lookup, rules.leaked) else {
            return Ok(());
        };
        let hash = super::hex(&Sha1::digest(password.as_bytes())).to_uppercase();
        let (start, rest) = hash.split_at(5);
        match lookup(start.to_owned()).await {
            Some(answer) if lists(&answer, rest) => invalid(
                "Dieses Passwort steht in einem bekannten Datenleck. Nimm ein anderes, \
                 auch überall sonst, wo du es benutzt.",
            ),
            Some(_) => Ok(()),
            None => {
                tracing::warn!("Die Suche nach Passwörtern aus Datenlecks antwortet nicht");
                Ok(())
            }
        }
    }

    /// Gespeichert ist nur eine Pruefsumme. Ob ein altes Passwort der Regel genuegt, zeigt
    /// sich deshalb erst, wenn es jemand eingibt.
    pub(super) async fn note_length(&self, account: String, password: &str) -> Result<()> {
        let length = password.chars().count() as i64;
        self.db(move |db| {
            db.execute(
                "UPDATE accounts SET short = ?2 < (SELECT length FROM policy)
                 WHERE id = ?1 AND short <> (?2 < (SELECT length FROM policy))",
                (account, length),
            )?;
            Ok(())
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guessable_passwords_are_refused() {
        for bad in [
            "Passwort1234",
            "P4ssw0rt!2026",
            "hallohallohallo1",
            "qwertzuiop123",
            "123456789012",
            "aaaaaaaaaaaaaaa",
            "abababababab",
            "Sommer2026!!",
            "Discord-Bot-123",
            "felicitas123",
            "Felicitas12345678",
        ] {
            assert!(weak(bad, "Felicitas").is_some(), "{bad}");
        }
        for good in [
            "ein langes Passwort",
            "Tee trinkt der Hamster",
            "kX9#vR2$mQ7!",
            "8471 9930 2217 5560 13",
            "felicitas mag blaue Berge",
        ] {
            assert_eq!(weak(good, "Felicitas"), None, "{good}");
        }
    }

    #[tokio::test]
    async fn leaked_passwords_are_refused_and_outages_do_not_block() {
        let mut auth = Auth::in_memory();
        let password = "Tee trinkt der Hamster";
        let hash = super::super::hex(&Sha1::digest(password.as_bytes())).to_uppercase();
        let (start, rest) = (hash[..5].to_owned(), hash[5..].to_owned());
        let answer = move |count: u32| -> Lookup {
            let (start, rest) = (start.clone(), rest.clone());
            Arc::new(move |asked| {
                assert_eq!(
                    asked, start,
                    "mehr als fünf Zeichen verlassen den Server nie"
                );
                let text = format!("0000000000000000000000000000000000A:3\r\n{rest}:{count}\r\n");
                async move { Some(text) }.boxed()
            })
        };
        auth.lookup = Some(answer(12));
        assert!(auth.check_new(password, "Anna").await.is_err());
        auth.lookup = Some(answer(0));
        assert_eq!(auth.check_new(password, "Anna").await, Ok(()));
        auth.lookup = Some(Arc::new(|_| async { None }.boxed()));
        assert_eq!(auth.check_new(password, "Anna").await, Ok(()));
    }
}
