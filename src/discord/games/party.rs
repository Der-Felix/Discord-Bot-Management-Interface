//! Spiele für die Runde: Emoji-Rätsel, Wahrheit oder Pflicht, Würdest du eher.

use std::collections::HashMap;

use rand::{seq::IndexedRandom, Rng};
use serenity::all::{ButtonStyle, UserId};

use super::{key, Step, CROWD};
use crate::discord::{
    is_german,
    kit::{button, embed, response, rows, Response},
    local,
};

/// Eine zufällige Zeile, die noch nicht dran war. Sind alle durch, geht es von vorn los.
fn fresh(count: usize, seen: &mut Vec<usize>, fits: impl Fn(usize) -> bool) -> Option<usize> {
    let left = |seen: &[usize]| {
        let all = (0..count).filter(|i| fits(*i) && !seen.contains(i));
        all.collect::<Vec<_>>()
    };
    let mut open = left(seen);
    if open.is_empty() {
        seen.retain(|i| !fits(*i));
        open = left(seen);
    }
    let next = open.choose(&mut rand::rng()).copied()?;
    seen.push(next);
    Some(next)
}

/// Emojis und danach die Lösungen, die alle gelten.
fn riddles(english: bool) -> Vec<Vec<&'static str>> {
    let all = match english {
        true => include_str!("riddles_en.txt"),
        false => include_str!("riddles.txt"),
    };
    all.lines().map(|l| l.split('|').collect()).collect()
}

/// Groß und klein, Leerzeichen und Umlaute sollen nicht entscheiden.
fn simple(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().chars() {
        match c {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            c if c.is_alphanumeric() => out.push(c),
            _ => {}
        }
    }
    out
}

pub struct Riddle {
    starter: UserId,
    /// Emojis und Lösungen.
    line: Vec<&'static str>,
    hints: usize,
    solved: Option<UserId>,
    over: bool,
}

const HINT: usize = 1;
const SOLVE: usize = 2;

impl Riddle {
    pub fn new(starter: UserId, rng: &mut impl Rng) -> Self {
        let all = riddles(!is_german());
        Self {
            starter,
            line: all.choose(rng).cloned().unwrap_or_default(),
            hints: 0,
            solved: None,
            over: false,
        }
    }

    fn answer(&self) -> &'static str {
        self.line.get(1).copied().unwrap_or_default()
    }

    /// Höchstens die halbe Lösung wird verraten.
    fn most_hints(&self) -> usize {
        self.answer().chars().count() / 2
    }

    pub fn press(&mut self, user: UserId, value: usize) -> Step {
        match value {
            HINT if self.hints < self.most_hints() => {
                self.hints += 1;
                Step::Show
            }
            HINT => Step::Tell(say!(
                "Mehr Tipps gibt es nicht." | "There are no more hints."
            )),
            SOLVE if user == self.starter => {
                self.over = true;
                Step::Over(vec![], 0)
            }
            _ => Step::Tell(say!(
                "Auflösen darf nur, wer das Rätsel gestartet hat."
                    | "Only the person who started the riddle may reveal it."
            )),
        }
    }

    pub fn typed(&mut self, user: UserId, text: &str) -> Step {
        let typed = simple(text);
        let known = self.line.iter().skip(1).any(|a| simple(a) == typed);
        if !known {
            return Step::Missed(say!("❌ Leider falsch." | "❌ Sorry, that's wrong."));
        }
        self.solved = Some(user);
        self.over = true;
        Step::Over(
            vec![user],
            25u64.saturating_sub(5 * self.hints as u64).max(5),
        )
    }

    pub fn show(&self, id: u64, note: &str) -> Response {
        let picture = self.line.first().copied().unwrap_or_default();
        let answer = self.answer();
        let state = match self.solved {
            Some(user) => say!(
                "🏆 <@{user}> hat es: **{answer}**{note}"
                    | "🏆 <@{user}> got it: **{answer}**{note}"
            ),
            None if self.over => say!("Es war **{answer}**." | "It was **{answer}**."),
            None => {
                let letters = answer.chars().enumerate().map(|(i, c)| match c {
                    c if i < self.hints || !c.is_alphanumeric() => c.to_string(),
                    _ => "_".into(),
                });
                let letters = letters.collect::<Vec<_>>().join(" ");
                say!("Was ist gemeint?\n`{letters}`" | "What is it?\n`{letters}`")
            }
        };
        let mut buttons = vec![];
        if !self.over {
            let style = ButtonStyle::Secondary;
            let (guess, hint, solve) = (
                say!("Raten" | "Guess"),
                say!("Tipp" | "Hint"),
                say!("Auflösen" | "Reveal"),
            );
            let used_up = self.hints >= self.most_hints();
            buttons.push(button(key(id, "ask"), guess, ButtonStyle::Primary));
            buttons.push(button(key(id, HINT), hint, style).disabled(used_up));
            buttons.push(button(key(id, SOLVE), solve, style));
        }
        response("", false)
            .embed(embed(
                say!("🧐 Emoji-Rätsel" | "🧐 Emoji riddle"),
                format!("# {picture}\n{state}"),
            ))
            .components(rows(buttons))
    }
}

/// `W` für Wahrheit oder `P` für Pflicht, dann Deutsch und Englisch.
fn dares() -> Vec<Vec<&'static str>> {
    let all = include_str!("dares.txt").lines();
    all.map(|l| l.split('|').collect()).collect()
}

/// Wahrheit oder Pflicht. Endet nicht, sondern läuft nach einer Stunde Pause ab.
#[derive(Default)]
pub struct Dare {
    seen: Vec<usize>,
    now: Option<(UserId, usize)>,
}

impl Dare {
    pub fn press(&mut self, user: UserId, value: usize) -> Step {
        let kind = match value {
            0 => "W",
            1 => "P",
            _ if rand::rng().random_bool(0.5) => "W",
            _ => "P",
        };
        let all = dares();
        let next = fresh(all.len(), &mut self.seen, |i| all[i].first() == Some(&kind));
        self.now = next.map(|i| (user, i)).or(self.now);
        Step::Show
    }

    pub fn show(&self, id: u64) -> Response {
        let all = dares();
        let line = self.now.and_then(|(user, i)| Some((user, all.get(i)?)));
        let body = match line {
            Some((user, line)) => {
                let text = |at: usize| line.get(at).copied().unwrap_or_default();
                let text = local(text(1), text(2));
                match line.first() {
                    Some(&"W") => say!(
                        "🗣️ **Wahrheit** für <@{user}>\n### {text}"
                            | "🗣️ **Truth** for <@{user}>\n### {text}"
                    ),
                    _ => say!(
                        "🎬 **Pflicht** für <@{user}>\n### {text}"
                            | "🎬 **Dare** for <@{user}>\n### {text}"
                    ),
                }
            }
            None => say!(
                "Wer traut sich? Wähle Wahrheit oder Pflicht. Was dir unangenehm ist, lässt du einfach aus."
                    | "Who dares? Pick truth or dare. Simply skip anything you are not comfortable with."
            ),
        };
        let buttons = vec![
            button(key(id, 0), say!("Wahrheit" | "Truth"), ButtonStyle::Primary),
            button(key(id, 1), say!("Pflicht" | "Dare"), ButtonStyle::Danger),
            button(
                key(id, 2),
                say!("Zufall" | "Random"),
                ButtonStyle::Secondary,
            ),
        ];
        response("", false)
            .embed(embed(
                say!("🎭 Wahrheit oder Pflicht" | "🎭 Truth or dare"),
                body,
            ))
            .components(rows(buttons))
    }
}

/// Zwei Möglichkeiten auf Deutsch, dann dieselben auf Englisch.
fn choices() -> Vec<Vec<&'static str>> {
    let all = include_str!("rather.txt").lines();
    all.map(|l| l.split('|').collect()).collect()
}

pub struct Rather {
    starter: UserId,
    seen: Vec<usize>,
    question: usize,
    votes: HashMap<UserId, usize>,
}

const NEXT: usize = 2;

impl Rather {
    pub fn new(starter: UserId) -> Self {
        let mut new = Self {
            starter,
            seen: vec![],
            question: 0,
            votes: HashMap::new(),
        };
        new.next();
        new
    }

    fn next(&mut self) {
        let next = fresh(choices().len(), &mut self.seen, |_| true);
        self.question = next.unwrap_or(0);
        self.votes.clear();
    }

    pub fn press(&mut self, user: UserId, value: usize) -> Step {
        match value {
            0 | 1 => {
                if self.votes.len() < CROWD || self.votes.contains_key(&user) {
                    self.votes.insert(user, value);
                }
            }
            NEXT if user == self.starter => self.next(),
            _ => {
                return Step::Tell(say!(
                    "Weiter geht es nur, wenn die Person klickt, die angefangen hat."
                        | "Only the person who started can move on."
                ))
            }
        }
        Step::Show
    }

    fn count(&self, value: usize) -> usize {
        self.votes.values().filter(|v| **v == value).count()
    }

    pub fn show(&self, id: u64) -> Response {
        let all = choices();
        let line = all.get(self.question).and_then(|l| l.get(..4));
        let line = line.unwrap_or(&[""; 4]);
        let line = [local(line[0], line[2]), local(line[1], line[3])];
        let total = self.votes.len().max(1);
        let bars = [("🅰️", 0), ("🅱️", 1)].map(|(sign, i)| {
            let count = self.count(i);
            let percent = count * 100 / total;
            let bar = "█".repeat(percent / 10) + &"░".repeat(10 - percent / 10);
            format!("{sign} **{}**\n`{bar}` {percent} % ({count})", line[i])
        });
        let buttons = vec![
            button(key(id, 0), "A", ButtonStyle::Primary),
            button(key(id, 1), "B", ButtonStyle::Primary),
            button(
                key(id, NEXT),
                say!("Nächste Frage" | "Next question"),
                ButtonStyle::Secondary,
            ),
        ];
        response("", false)
            .embed(embed(
                say!("🤔 Würdest du eher …" | "🤔 Would you rather …"),
                bars.join("\n\n"),
            ))
            .components(rows(buttons))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const A: UserId = UserId::new(1);
    const B: UserId = UserId::new(2);

    #[test]
    fn answers_do_not_depend_on_spelling() {
        assert_eq!(simple(" Schnee-Mann "), "schneemann");
        assert_eq!(simple("KÄSEFÜßE"), simple("kaesefuesse"));
        let mut game = Riddle::new(A, &mut rand::rng());
        game.line = vec!["☃️", "Schneemann", "Mann aus Schnee"];
        assert!(matches!(game.typed(B, "Eis"), Step::Missed(_)));
        assert!(matches!(game.typed(B, ""), Step::Missed(_)));
        assert!(matches!(game.press(B, SOLVE), Step::Tell(_)));
        for _ in 0..5 {
            assert!(matches!(game.press(B, HINT), Step::Show));
        }
        assert!(matches!(game.press(B, HINT), Step::Tell(_)));
        assert!(matches!(game.typed(B, "mann aus schnee"), Step::Over(w, 5) if w == [B]));
        let mut game = Riddle::new(A, &mut rand::rng());
        assert!(matches!(game.press(A, SOLVE), Step::Over(w, _) if w.is_empty()));
    }

    #[test]
    fn lists_are_complete() {
        for english in [true, false] {
            let all = riddles(english);
            assert!(all.len() >= 40);
            for line in &all {
                let fine =
                    line.len() >= 2 && line.iter().all(|p| !simple(p).is_empty() || *p == line[0]);
                assert!(fine && !line[0].is_empty(), "{line:?}");
            }
            let names: HashSet<_> = all.iter().map(|l| l[1]).collect();
            assert_eq!(names.len(), all.len());
        }
        let all = dares();
        assert!(all
            .iter()
            .all(|l| l.len() == 3 && ["W", "P"].contains(&l[0])));
        for kind in ["W", "P"] {
            assert!(all.iter().filter(|l| l[0] == kind).count() >= 25);
        }
        let all = choices();
        assert!(all.len() >= 30);
        assert!(all
            .iter()
            .all(|l| l.len() == 4 && l.iter().all(|t| !t.is_empty())));
    }

    #[test]
    fn nothing_repeats_until_all_were_there() {
        let mut seen = vec![];
        for _ in 0..3 {
            let round: HashSet<_> = (0..5)
                .filter_map(|_| fresh(10, &mut seen, |i| i < 5))
                .collect();
            assert_eq!(round.len(), 5);
        }
        assert!(seen.len() <= 5);
        assert_eq!(fresh(0, &mut vec![], |_| true), None);
    }

    #[test]
    fn votes_can_change_but_count_once() {
        let mut game = Rather::new(A);
        game.press(A, 0);
        game.press(B, 0);
        game.press(B, 1);
        assert_eq!((game.count(0), game.count(1)), (1, 1));
        assert!(matches!(game.press(B, NEXT), Step::Tell(_)));
        assert!(matches!(game.press(A, NEXT), Step::Show));
        assert!(game.votes.is_empty());
        let mut game = Dare::default();
        for (value, kind) in [(0, "W"), (1, "P")] {
            game.press(A, value);
            assert_eq!(dares()[game.now.unwrap().1][0], kind);
        }
    }
}
