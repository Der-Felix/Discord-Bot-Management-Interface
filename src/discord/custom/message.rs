//! Aussehen einer eigenen Nachricht und die Platzhalter darin. Gilt für Befehle,
//! automatische Antworten und Abläufe.

use rand::{seq::IndexedRandom, Rng};
use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, Context, CreateActionRow, CreateButton, CreateEmbed, CreateEmbedFooter, GuildId,
    ReactionType, UserId,
};

use crate::discord::{
    kit::{berlin, date, now, BLUE},
    settings::length,
    shorten, tr,
};

pub const MAX_TEXT: usize = 2000;
const MAX_TITLE: usize = 200;
const MAX_LINKS: usize = 5;
/// So tief dürfen Zufallsblöcke ineinander stecken.
const MAX_DEPTH: usize = 5;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Link {
    pub label: String,
    pub url: String,
}

/// Mit Überschrift, Farbe, Bild oder Fußzeile bekommt die Nachricht einen Rahmen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    pub text: String,
    pub title: String,
    /// `#5865f2` oder leer.
    pub colour: String,
    pub image: String,
    pub footer: String,
    pub links: Vec<Link>,
}

/// Womit die Platzhalter gefüllt werden.
#[derive(Default)]
pub struct Values {
    pub user: Option<UserId>,
    pub name: String,
    pub server: String,
    pub members: u64,
    pub channel: Option<ChannelId>,
    /// Was das Mitglied geschrieben hat.
    pub input: String,
    /// Das Mitglied, das jemand beim Befehl ausgesucht hat.
    pub target: Option<UserId>,
    pub count: u64,
    pub now: u64,
}

impl Values {
    pub fn new(ctx: &Context, guild: GuildId, user: UserId, name: &str) -> Self {
        let (server, members) = ctx
            .cache
            .guild(guild)
            .map(|g| (g.name.clone(), g.member_count))
            .unwrap_or_default();
        Self {
            user: Some(user),
            name: name.to_owned(),
            server,
            members,
            now: now(),
            ..Self::default()
        }
    }

    fn get(&self, key: &str) -> Option<String> {
        let mention = |id: Option<UserId>| id.map_or_else(|| "…".into(), |id| format!("<@{id}>"));
        let local = (self.now as i64 + berlin(self.now)).max(0);
        Some(match key {
            "user" => mention(self.user),
            "name" => self.name.clone(),
            "server" => self.server.clone(),
            "text" => self.input.clone(),
            "mitglied" | "member" => mention(self.target),
            "mitglieder" | "members" => self.members.to_string(),
            "kanal" | "channel" => self
                .channel
                .map_or_else(|| "…".into(), |id| format!("<#{id}>")),
            "anzahl" | "count" => self.count.to_string(),
            "datum" | "date" => {
                let (day, month, year) = date(local / 86_400);
                format!("{day:02}.{month:02}.{year}")
            }
            "uhrzeit" | "time" => {
                let minutes = local % 86_400 / 60;
                format!("{:02}:{:02}", minutes / 60, minutes % 60)
            }
            _ => {
                let range = key
                    .strip_prefix("zahl:")
                    .or_else(|| key.strip_prefix("number:"))?;
                let (low, high) = range.split_once('-')?;
                let (low, high): (u32, u32) = (low.trim().parse().ok()?, high.trim().parse().ok()?);
                (low <= high).then(|| rand::rng().random_range(low..=high).to_string())?
            }
        })
    }

    /// Setzt alles in einem Durchgang ein. Was ein Mitglied schreibt, wird deshalb nie
    /// selbst als Platzhalter gelesen.
    pub fn fill(&self, template: &str) -> String {
        self.fill_to(template, MAX_DEPTH)
    }

    fn fill_to(&self, template: &str, depth: usize) -> String {
        let mut out = String::new();
        let mut rest = template;
        while let Some(start) = rest.find('{') {
            out.push_str(&rest[..start]);
            rest = &rest[start..];
            let filled = closing(rest).and_then(|end| {
                let inner = &rest[1..end];
                let random = inner
                    .strip_prefix("zufall:")
                    .or_else(|| inner.strip_prefix("random:"));
                let text = match random {
                    Some(_) if depth == 0 => return None,
                    Some(all) => {
                        let all = parts(all);
                        self.fill_to(all.choose(&mut rand::rng())?, depth - 1)
                    }
                    None => self.get(inner)?,
                };
                Some((text, end + 1))
            });
            match filled {
                Some((text, end)) => {
                    out.push_str(&text);
                    rest = &rest[end..];
                }
                // Kein Platzhalter, die Klammer bleibt stehen.
                None => {
                    out.push('{');
                    rest = &rest[1..];
                }
            }
        }
        out.push_str(rest);
        out
    }
}

/// Ende der Klammer, mit der `text` beginnt.
fn closing(text: &str) -> Option<usize> {
    let mut depth = 0;
    text.char_indices().find_map(|(i, c)| {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(i)
    })
}

/// Trennt an `|`, aber nicht innerhalb weiterer Klammern.
fn parts(text: &str) -> Vec<&str> {
    let (mut depth, mut from, mut all) = (0, 0, vec![]);
    for (i, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            '|' if depth == 0 => {
                all.push(&text[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    all.push(&text[from..]);
    all
}

pub fn colour(text: &str) -> Option<u32> {
    let hex = text.trim().trim_start_matches('#');
    let digits = hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    digits.then(|| u32::from_str_radix(hex, 16).ok())?
}

/// Nur https: Discord zeigt nichts anderes an, und niemand soll auf anderes klicken.
fn is_address(text: &str) -> bool {
    let url = reqwest::Url::parse(text).ok();
    text.len() <= 500 && url.is_some_and(|u| u.scheme() == "https" && u.host_str().is_some())
}

pub struct Built {
    pub content: String,
    pub embed: Option<CreateEmbed>,
    pub rows: Vec<CreateActionRow>,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.title.trim().is_empty() && self.image.is_empty()
    }

    fn has_frame(&self) -> bool {
        let framed = [&self.title, &self.colour, &self.image, &self.footer];
        framed.iter().any(|text| !text.trim().is_empty())
    }

    /// Räumt die Eingaben auf und prüft sie.
    pub fn checked(mut self) -> Result<Self, String> {
        for text in [
            &mut self.title,
            &mut self.colour,
            &mut self.image,
            &mut self.footer,
        ] {
            *text = text.trim().to_owned();
        }
        length(&self.text, MAX_TEXT)?;
        length(&self.title, MAX_TITLE)?;
        length(&self.footer, MAX_TITLE)?;
        if !self.colour.is_empty() && colour(&self.colour).is_none() {
            return Err(tr("Die Farbe muss wie `#5865f2` aussehen.").into());
        }
        if !self.image.is_empty() && !is_address(&self.image) {
            return Err(tr("Die Bildadresse muss mit https:// beginnen.").into());
        }
        if self.links.len() > MAX_LINKS {
            return Err(say!(
                "Höchstens {MAX_LINKS} Schaltflächen je Nachricht."
                    | "At most {MAX_LINKS} buttons per message."
            ));
        }
        for link in &mut self.links {
            link.label = link.label.trim().to_owned();
            link.url = link.url.trim().to_owned();
            if link.label.is_empty() || link.label.chars().count() > 80 {
                return Err(tr("Eine Schaltfläche braucht eine Beschriftung.").into());
            }
            if !is_address(&link.url) {
                return Err(tr("Der Link einer Schaltfläche muss mit https:// beginnen.").into());
            }
        }
        Ok(self)
    }

    pub fn build(&self, values: &Values) -> Built {
        let text = shorten(&values.fill(&self.text), MAX_TEXT);
        let buttons = self.links.iter().take(MAX_LINKS);
        let buttons = buttons.map(|l| CreateButton::new_link(&l.url).label(&l.label));
        let rows = match self.links.is_empty() {
            true => vec![],
            false => vec![CreateActionRow::Buttons(buttons.collect())],
        };
        if !self.has_frame() {
            let content = match text.trim().is_empty() {
                true => "…".into(),
                false => text,
            };
            return Built {
                content,
                embed: None,
                rows,
            };
        }
        let mut embed = CreateEmbed::new().colour(colour(&self.colour).unwrap_or(BLUE));
        if !self.title.is_empty() {
            embed = embed.title(shorten(&values.fill(&self.title), 256));
        }
        if !text.trim().is_empty() {
            embed = embed.description(text);
        }
        if !self.image.is_empty() {
            embed = embed.image(&self.image);
        }
        if !self.footer.is_empty() {
            let footer = shorten(&values.fill(&self.footer), 2000);
            embed = embed.footer(CreateEmbedFooter::new(footer));
        }
        Built {
            content: String::new(),
            embed: Some(embed),
            rows,
        }
    }
}

/// Emojis aus einem Feld, mit Leerzeichen getrennt.
pub fn emojis(text: &str, max: usize) -> Result<Vec<ReactionType>, String> {
    let all = text.split_whitespace().map(|e| {
        let own = e.starts_with('<');
        // Ein Wort nähme `ReactionType` als Emoji hin, Discord aber nicht.
        let plain = !own && e.chars().count() <= 12 && !e.chars().any(char::is_alphabetic);
        let found = ReactionType::try_from(e).ok().filter(|_| own || plain);
        found.ok_or_else(|| say!("„{e}“ ist kein Emoji." | "\"{e}\" isn't an emoji."))
    });
    let all = all.collect::<Result<Vec<_>, _>>()?;
    match all.len() > max {
        true => Err(say!("Höchstens {max} Emojis." | "At most {max} emojis.")),
        false => Ok(all),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Values {
        Values {
            user: Some(UserId::new(7)),
            name: "Nova".into(),
            server: "S".into(),
            members: 12,
            channel: Some(ChannelId::new(3)),
            input: "{zufall:x|y} {server}".into(),
            target: Some(UserId::new(8)),
            count: 5,
            // 28.12.2026 13:00 in Deutschland
            now: 1_798_459_200,
        }
    }

    #[test]
    fn placeholders_are_filled_once() {
        let v = values();
        for (text, wanted) in [
            (
                "{user} auf {server}: {text}",
                "<@7> auf S: {zufall:x|y} {server}",
            ),
            ("{name} grüßt {mitglied}", "Nova grüßt <@8>"),
            ("{members} in {kanal}, Nr. {anzahl}", "12 in <#3>, Nr. 5"),
            ("{datum} {uhrzeit}", "28.12.2026 13:00"),
            ("{zahl:4-4}{zahl:9-1}{zahl:x}", "4{zahl:9-1}{zahl:x}"),
            ("{zufall:a", "{zufall:a"),
            ("{zufall:{user}|{user}}!", "<@7>!"),
            ("{unbekannt} } {", "{unbekannt} } {"),
        ] {
            assert_eq!(v.fill(text), wanted, "{text}");
        }
        assert!(["a!", "b!"].contains(&v.fill("{random:a|b}!").as_str()));
        // Tief verschachtelt darf es nicht abstürzen.
        let deep = "{zufall:".repeat(2000) + &"}".repeat(2000);
        assert!(v.fill(&deep).starts_with('{'));
        assert_eq!(Values::default().fill("{user}{mitglied}{kanal}"), "………");
    }

    #[test]
    fn a_frame_appears_only_when_something_needs_it() {
        let plain = Draft {
            text: "Hallo {name}".into(),
            ..Draft::default()
        };
        let built = plain.build(&values());
        assert_eq!(built.content, "Hallo Nova");
        assert!(built.embed.is_none() && built.rows.is_empty());
        let framed = Draft {
            title: "Für {name}".into(),
            links: vec![Link {
                label: "Los".into(),
                url: "https://example.com".into(),
            }],
            ..plain
        };
        let built = framed.build(&values());
        assert!(built.content.is_empty() && built.rows.len() == 1);
        let embed = serde_json::to_value(built.embed.unwrap()).unwrap();
        assert_eq!(embed["title"], "Für Nova");
        assert_eq!(embed["description"], "Hallo Nova");
    }

    #[test]
    fn drafts_reject_bad_colours_addresses_and_buttons() {
        let link = |label: &str, url: &str| Link {
            label: label.into(),
            url: url.into(),
        };
        let draft = |f: fn(&mut Draft)| {
            let mut d = Draft {
                text: "x".into(),
                ..Draft::default()
            };
            f(&mut d);
            d
        };
        assert!(draft(|d| d.colour = " #FF0000 ".into()).checked().is_ok());
        for bad in [
            draft(|d| d.colour = "rot".into()),
            draft(|d| d.colour = "#+12345".into()),
            draft(|d| d.image = "http://example.com/a.png".into()),
            draft(|d| d.image = "javascript:alert(1)".into()),
            draft(|d| d.text = "x".repeat(MAX_TEXT + 1)),
        ] {
            assert!(bad.clone().checked().is_err(), "{bad:?}");
        }
        for links in [
            vec![link("", "https://example.com")],
            vec![link("a", "ftp://example.com")],
            vec![link("a", "https://example.com"); MAX_LINKS + 1],
        ] {
            let draft = Draft {
                links,
                ..Draft::default()
            };
            assert!(draft.checked().is_err());
        }
    }

    #[test]
    fn emojis_are_told_apart_from_words() {
        assert_eq!(emojis("👍  ❤️ <:alt:123>", 3).unwrap().len(), 3);
        assert_eq!(emojis("", 3).unwrap().len(), 0);
        for bad in ["hallo", "👍 x", "<:alt>", "👍 👍 👍 👍"] {
            assert!(emojis(bad, 3).is_err(), "{bad}");
        }
    }
}
