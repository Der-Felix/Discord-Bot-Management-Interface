//! Impressum und Datenschutzerklaerung: Texte des Betreibers, die Seiten dazu und ein
//! Entwurf, der zu dem passt, was dieses Dashboard wirklich tut.

use std::fmt::Write;

use serde::{Deserialize, Serialize};

pub const IMPRINT: &str = "/impressum";
pub const PRIVACY: &str = "/datenschutz";
/// So lang darf ein Text sein, in Zeichen.
const MAX: usize = 40_000;

/// Die beiden Texte. Leer: noch nicht hinterlegt.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    pub imprint: String,
    pub privacy: String,
}

impl Texts {
    pub fn check(self) -> Result<Self, String> {
        let tidy = |text: String| -> Result<String, String> {
            let text = text.replace("\r\n", "\n").trim().to_owned();
            match text.chars().count() {
                0..=MAX => Ok(text),
                _ => Err(format!("Ein Text darf höchstens {MAX} Zeichen haben.")),
            }
        };
        Ok(Self {
            imprint: tidy(self.imprint)?,
            privacy: tidy(self.privacy)?,
        })
    }
}

/// Oeffentliche Adresse der Datenschutzerklaerung, wenn es eine eigene Domain gibt.
pub fn link() -> Option<String> {
    let from = |name| std::env::var(name).ok().filter(|url| !url.is_empty());
    let home = from("DISCORD_BMI_STATUS_URL").or_else(|| from("DISCORD_BMI_URL"))?;
    Some(format!("{}{PRIVACY}", home.trim_end_matches('/')))
}

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Eine Zeile mit anklickbaren Adressen. Alles andere bleibt Text.
fn inline(line: &str) -> String {
    let link = |word: &str| {
        let end = word.trim_end_matches(['.', ',', ';', ':', ')', '!', '?']);
        let rest = escape(&word[end.len()..]);
        let start = end.trim_start_matches('(');
        let before = escape(&end[..end.len() - start.len()]);
        let shown = escape(start);
        let mail = |c: char| c.is_ascii_alphanumeric() || "@._+-".contains(c);
        let parts = start.split_once('@');
        if start.starts_with("https://") {
            format!("{before}<a href=\"{shown}\" rel=\"noopener noreferrer\">{shown}</a>{rest}")
        } else if start.chars().all(mail)
            && parts.is_some_and(|(name, host)| !name.is_empty() && host.contains('.'))
        {
            format!("{before}<a href=\"mailto:{shown}\">{shown}</a>{rest}")
        } else {
            escape(word)
        }
    };
    line.split(' ').map(link).collect::<Vec<_>>().join(" ")
}

/// Ueberschriften mit `# `, Listen mit `- `, sonst Absaetze. HTML gibt es nicht.
fn body(text: &str) -> String {
    let mut out = String::new();
    for block in text.split("\n\n").map(str::trim).filter(|b| !b.is_empty()) {
        let mut lines = block.lines().peekable();
        while let Some(line) = lines.next() {
            if let Some(title) = line.strip_prefix("# ") {
                let _ = write!(out, "<h2>{}</h2>", inline(title.trim()));
            } else if line.starts_with("- ") {
                let mut items = vec![line];
                while let Some(next) = lines.next_if(|l| l.starts_with("- ")) {
                    items.push(next);
                }
                let items = items
                    .iter()
                    .map(|i| format!("<li>{}</li>", inline(i[2..].trim())));
                let _ = write!(out, "<ul>{}</ul>", items.collect::<String>());
            } else {
                let mut parts = vec![inline(line)];
                while let Some(next) =
                    lines.next_if(|l| !l.starts_with("- ") && !l.starts_with("# "))
                {
                    parts.push(inline(next));
                }
                let _ = write!(out, "<p>{}</p>", parts.join("<br />"));
            }
        }
    }
    out
}

/// Eine fertige Seite.
pub fn page(title: &str, text: &str) -> String {
    let body = match text.is_empty() {
        true => "<p>Der Betreiber hat hier noch nichts hinterlegt.</p>".to_owned(),
        false => body(text),
    };
    include_str!("../web/legal.html")
        .replace("{{title}}", &escape(title))
        .replace("{{body}}", &body)
}

/// Links fuer Fussleisten, nur zu dem, was es gibt.
pub fn links(texts: &Texts) -> String {
    let mut out = String::new();
    for (path, name, text) in [
        (IMPRINT, "Impressum", &texts.imprint),
        (PRIVACY, "Datenschutz", &texts.privacy),
    ] {
        if !text.is_empty() {
            let _ = write!(out, "<a href=\"{path}\">{name}</a>");
        }
    }
    out
}

/// Angaben des Betreibers fuer den Entwurf. Gespeichert werden nur die fertigen Texte.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Operator {
    pub name: String,
    pub address: String,
    pub mail: String,
    #[serde(default)]
    pub phone: String,
    /// Anbieter des Servers.
    #[serde(default)]
    pub host: String,
}

/// Was dieses Dashboard gerade benutzt.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    pub ai: bool,
    pub translate: bool,
    pub voice: bool,
    pub feeds: bool,
    pub mail: bool,
    pub guests: bool,
    pub offsite: bool,
    pub status_page: bool,
}

impl Operator {
    fn check(&self) -> Result<Self, String> {
        let tidy = |text: &str| {
            let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
            lines.collect::<Vec<_>>().join("\n")
        };
        let own = Self {
            name: tidy(&self.name).replace('\n', " "),
            address: tidy(&self.address),
            mail: self.mail.trim().into(),
            phone: self.phone.trim().into(),
            host: tidy(&self.host).replace('\n', ", "),
        };
        if own.name.is_empty() || own.address.is_empty() {
            return Err("Name und Anschrift sind für beide Texte nötig.".into());
        }
        if crate::mail::address(&own.mail).is_none() {
            return Err("Das ist keine gültige E-Mail-Adresse.".into());
        }
        Ok(own)
    }
}

/// Entwurf fuer beide Texte. Ob er zum Einzelfall passt, muss der Betreiber pruefen.
pub fn draft(operator: &Operator, facts: Facts) -> Result<Texts, String> {
    let o = operator.check()?;
    let phone = match o.phone.is_empty() {
        true => String::new(),
        false => format!("\nTelefon: {}", o.phone),
    };
    let contact = format!("{}\n{}\n\nE-Mail: {}{phone}", o.name, o.address, o.mail);
    let imprint = format!(
        "# Angaben gemäß § 5 DDG\n\n{contact}\n\n\
         # Verantwortlich für den Inhalt\n\n{}, Anschrift wie oben",
        o.name
    );

    let mut p = format!(
        "# Verantwortlich\n\n{contact}\n\n\
         # Worum es geht\n\n\
         Diese Erklärung gilt für das Dashboard „Discord Bot Management Interface“{} und für \
         die Discord-Bots, die damit betrieben werden. Verarbeitet wird nur, was dafür nötig \
         ist. Es gibt keine Werbung, keine Analyse des Verhaltens und keine Weitergabe zu \
         diesen Zwecken.\n\n",
        match facts.status_page {
            true => ", für die Statusseite",
            false => "",
        }
    );
    p += "# Besuch der Seiten\n\n\
          Beim Aufruf wird deine IP-Adresse verarbeitet, damit die Seite bei dir ankommt und \
          Angriffe gebremst werden können. Ohne Anmeldung wird sie nicht dauerhaft gespeichert. \
          Rechtsgrundlage ist das berechtigte Interesse an einem sicheren Betrieb (Art. 6 Abs. 1 \
          Buchst. f DSGVO).\n\n\
          Nach der Anmeldung setzt das Dashboard ein Cookie, ohne das die Anmeldung nicht \
          funktioniert. Außerdem merkt sich dein Browser, ob du das helle oder dunkle Design \
          gewählt hast und wie stark sich die Seite beim Laden aufbaut. Das ist technisch nötig \
          oder von dir so eingestellt (§ 25 Abs. 2 TDDDG). Andere Cookies gibt es nicht.\n\n\
          Profilbilder lädt dein Browser im Dashboard direkt von Discord. Discord erfährt dabei \
          deine IP-Adresse. Bettest du auf deinem Dashboard fremde Seiten ein, erfahren auch \
          deren Betreiber sie und können eigene Cookies setzen.\n\n";
    if facts.status_page {
        p += "Öffnest du über einen Link die Warteschlange eines Bots, verarbeitet der Server die \
              Titel, die du wünschst, um sie abzuspielen. Wer sie gewünscht hat, wird nicht \
              gespeichert.\n\n";
    }
    p += "# Konten im Dashboard\n\n\
          Gespeichert werden dein Name, eine Prüfsumme deines Passworts, deine Rechte, freiwillig \
          deine E-Mail-Adresse, deine Passkeys, verschlüsselt die Cookies deiner YouTube-Anmeldungen, wenn du welche \
          hinterlegst, deine angemeldeten Geräte mit IP-Adresse und wie du dein Dashboard \
          eingerichtet hast. Die Adressen deiner Geräte siehst nur du. Ein \
          Verlauf hält fest, wer wann was geändert hat. Rechtsgrundlage sind die Nutzung des \
          Kontos (Art. 6 Abs. 1 Buchst. b DSGVO) und das berechtigte Interesse, Missbrauch \
          aufzuklären (Buchst. f).\n\n\
          - Anmeldungen enden spätestens nach 7 Tagen, mit ihnen verschwindet die IP-Adresse \
          des Geräts.\n\
          - Bekannte Geräte werden nach 180 Tagen vergessen.\n\
          - Der Verlauf bleibt 365 Tage, IP-Adressen darin 90 Tage. Namen gelöschter Konten \
          verschwinden daraus nach 90 Tagen.\n\
          - Alles andere bleibt, bis das Konto gelöscht wird. Das kannst du unter „Dein Konto“ \
          selbst tun und dort auch deine Daten herunterladen.\n\n";
    if facts.guests {
        p += "Meldest du dich mit Discord an, übermittelt Discord deine Nutzer-ID, deinen Namen und \
              deine Server. Gespeichert werden ID, Name und die Server, die du hier einstellen \
              darfst, höchstens 12 Stunden lang.\n\n";
    }
    if facts.mail {
        p += "E-Mails verschickt ein Mailserver, dessen Anbieter dafür deine Adresse und den Text der \
              Nachricht verarbeitet.\n\n";
    }
    p += "# Discord-Bots\n\n\
          Je nachdem, welche Funktionen ein Server benutzt, speichert ein Bot zu deiner \
          Discord-ID zum Beispiel Level, Spielgeld, Karten, Geburtstag, Erinnerungen, Vorschläge, \
          Zu- und Absagen, Teilnahmen an Gewinnspielen, Bewerbungen, offene Tickets, Einladungen \
          und Verwarnungen. Rechtsgrundlage ist das berechtigte Interesse des Servers, seine \
          Community zu betreiben und zu schützen (Art. 6 Abs. 1 Buchst. f DSGVO).\n\n\
          Der Befehl /privacy zeigt dir auf jedem Server, was über dich gespeichert ist, und \
          löscht es auf Wunsch. Verwarnungen und offene Vorgänge bleiben dabei bestehen, darüber \
          entscheidet die Serverleitung. Verlässt du einen Server, wird alles nach einer Frist \
          gelöscht, üblich sind 30 Tage. Wird der Bot von einem Server entfernt, gilt dieselbe \
          Frist.\n\n\
          Nachrichten auf Discord speichert Discord selbst. Manche Server lassen den Bot \
          gelöschte oder geänderte Nachrichten, Protokolle von Tickets und andere Ereignisse in \
          einen Kanal für ihr Team schreiben.\n\n\
          Für die Fehlersuche merkt sich das Programm bis zu 7 Tage, welche Befehle auf einem Server liefen und was dabei schiefging. Wer sie genutzt hat und was \
          darin stand, wird dabei nicht festgehalten.\n\n";
    if facts.voice {
        p += "Sprachaufnahmen entstehen nur, wenn alle Aufgenommenen vorher zugestimmt haben. Die Datei \
              geht in den Discord-Kanal und wird hier danach gelöscht.\n\n";
    }
    p += "# Wer Daten bekommt\n\n\
          - Discord (Discord Netherlands B.V. und Discord Inc., USA) für alles, was auf Discord \
          passiert.\n";
    match o.host.is_empty() {
        true => {}
        false => {
            let _ = writeln!(p, "- {} als Anbieter des Servers.", o.host);
        }
    }
    if facts.ai {
        p += "- Anthropic (USA) für den KI-Chat: deine Fragen und dein Anzeigename, nur nach deiner \
              Zustimmung (Art. 6 Abs. 1 Buchst. a DSGVO). Dort werden sie in der Regel nach \
              spätestens 30 Tagen gelöscht.\n";
    }
    if facts.translate {
        p += "- MyMemory (Translated S.r.l., Italien) für Übersetzungen: der Text, den du übersetzen \
              lässt, nur nach deiner Zustimmung (Art. 6 Abs. 1 Buchst. a DSGVO). Der Dienst kann ihn \
              speichern.\n";
    }
    if facts.feeds {
        p += "- Dienste, deren Neuigkeiten ein Server abonniert hat. Sie erfahren nur die Adresse \
              dieses Servers, nichts über Mitglieder.\n";
    }
    if facts.offsite {
        p += "- Ein zweiter Speicherort für Sicherungen. Dort liegen sie nur verschlüsselt.\n";
    }
    p +=
        "\nBei Anbietern in den USA stützt sich die Übermittlung auf den Angemessenheitsbeschluss \
          zum EU-US Data Privacy Framework oder auf Standardvertragsklauseln (Art. 45 und 46 \
          DSGVO).\n\n\
          Zustimmungen kannst du jederzeit mit /privacy zurückziehen. Was bis dahin geschehen \
          ist, bleibt rechtmäßig.\n\n\
          # Sicherungen\n\n";
    p += match facts.offsite {
        true => {
            "Tägliche Sicherungen werden nach 14 Tagen gelöscht, am zweiten Speicherort nach \
                 spätestens 31 Tagen. So lange können gelöschte Daten dort noch enthalten sein.\n\n"
        }
        false => {
            "Tägliche Sicherungen werden nach 14 Tagen gelöscht. So lange können gelöschte \
                  Daten dort noch enthalten sein.\n\n"
        }
    };
    let _ = write!(
        p,
        "# Deine Rechte\n\n\
         Du hast das Recht auf Auskunft, Berichtigung, Löschung, Einschränkung der Verarbeitung \
         und Übertragbarkeit deiner Daten. Gegen Verarbeitungen aus berechtigtem Interesse kannst \
         du Widerspruch einlegen. Schreib dafür an {}. Du kannst dich auch bei einer \
         Datenschutz-Aufsichtsbehörde beschweren, zum Beispiel an deinem Wohnort.\n\n\
         Niemand verlangt von dir, Daten anzugeben. Ohne sie funktionieren aber manche Funktionen \
         nicht. Entscheidungen mit rechtlicher Wirkung trifft hier kein Automat.",
        o.mail
    );
    Ok(Texts {
        imprint,
        privacy: p,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn operator() -> Operator {
        Operator {
            name: "Erika Muster".into(),
            address: " Musterweg 1 \r\n12345 Musterstadt\n".into(),
            mail: "kontakt@example.org".into(),
            ..Operator::default()
        }
    }

    #[test]
    fn texts_never_become_html() {
        let evil = "# <script>alert(1)</script>\n- \"x\" <img src=x onerror=y>\nhttps://a.b/\"onclick=\"x a@b.de.\n\njavascript:alert(1) <b>";
        let page = page("<x>", evil);
        assert!(
            !page.contains("<script>alert")
                && !page.contains("<img src=x")
                && !page.contains("<b>")
        );
        assert!(page.contains("https://a.b/&quot;onclick=&quot;x"));
        assert!(page.contains("<a href=\"mailto:a@b.de\">a@b.de</a>."));
        assert!(!page.contains("href=\"javascript") && page.contains("&lt;x&gt;"));
        assert!(super::page("x", "").contains("noch nichts hinterlegt"));
    }

    #[test]
    fn headings_lists_and_lines_are_kept() {
        let made = body("# Titel\n\nEins\nZwei (https://example.org/a).\n\n- a\n- b\nc");
        assert_eq!(
            made,
            "<h2>Titel</h2><p>Eins<br />Zwei (<a href=\"https://example.org/a\" \
             rel=\"noopener noreferrer\">https://example.org/a</a>).</p>\
             <ul><li>a</li><li>b</li></ul><p>c</p>"
        );
    }

    #[test]
    fn drafts_only_name_what_is_in_use() {
        let small = draft(&operator(), Facts::default()).unwrap();
        assert!(small
            .imprint
            .contains("Erika Muster\nMusterweg 1\n12345 Musterstadt"));
        let special = [
            "Anthropic",
            "MyMemory",
            "Sprachaufnahmen",
            "Mailserver",
            "31 Tagen",
        ];
        for word in special {
            assert!(!small.privacy.contains(word), "{word}");
        }
        let all = Facts {
            ai: true,
            translate: true,
            voice: true,
            feeds: true,
            mail: true,
            guests: true,
            offsite: true,
            status_page: true,
        };
        let full = draft(&operator(), all).unwrap();
        for word in special {
            assert!(full.privacy.contains(word), "{word}");
        }
        assert_eq!(full.clone().check(), Ok(full));
        for bad in [
            Operator {
                name: " ".into(),
                ..operator()
            },
            Operator {
                address: "\n".into(),
                ..operator()
            },
            Operator {
                mail: "x".into(),
                ..operator()
            },
        ] {
            assert!(draft(&bad, all).is_err());
        }
    }

    #[test]
    fn only_existing_texts_are_linked() {
        let mut texts = Texts::default();
        assert_eq!(links(&texts), "");
        texts.privacy = "x".into();
        assert_eq!(links(&texts), "<a href=\"/datenschutz\">Datenschutz</a>");
        let long = Texts {
            imprint: "x".repeat(MAX + 1),
            ..texts
        };
        assert!(long.check().is_err());
    }
}
