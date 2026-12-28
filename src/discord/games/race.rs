//! Wettrennen: wer zuerst klickt und wer schneller rechnet.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use rand::Rng;
use serenity::all::{ButtonStyle, CreateActionRow, UserId};

use super::{key, Step, CROWD};
use crate::discord::kit::{button, embed, response, rows, Response};

/// Der Knopf wird erst nach einer zufälligen Pause grün.
#[derive(Default)]
pub struct Click {
    ready: Option<Instant>,
    early: HashSet<UserId>,
    winner: Option<(UserId, Duration)>,
}

impl Click {
    pub fn wait(rng: &mut impl Rng) -> Duration {
        Duration::from_millis(rng.random_range(2000..=7000))
    }

    pub fn start(&mut self) {
        self.ready = Some(Instant::now());
    }

    /// 0 ist der graue Knopf, 1 der grüne. Ein Klick auf den grauen ist auch dann zu
    /// früh, wenn er erst nach dem Start ankommt.
    pub fn press(&mut self, user: UserId, value: usize) -> Step {
        if self.early.contains(&user) {
            return Step::Tell(say!(
                "Du warst zu früh und musst diese Runde aussetzen."
                    | "You were too early and have to sit this round out."
            ));
        }
        match self.ready {
            Some(ready) if value == 1 => {
                self.winner = Some((user, ready.elapsed()));
                Step::Over(vec![user], 15)
            }
            _ => {
                if self.early.len() < CROWD {
                    self.early.insert(user);
                }
                Step::Missed(say!("⏱️ Zu früh!" | "⏱️ Too early!"))
            }
        }
    }

    pub fn parts(&self, id: u64, note: &str) -> (String, Vec<CreateActionRow>) {
        if let Some((user, time)) = self.winner {
            let text = say!(
                "⚡ <@{user}> war mit {} ms am schnellsten!{note}"
                    | "⚡ <@{user}> was the fastest with {} ms!{note}",
                time.as_millis()
            );
            return (text, vec![]);
        }
        let (text, label, style, value) = match self.ready {
            Some(_) => (
                say!("⚡ **Jetzt!**" | "⚡ **Now!**"),
                say!("Klick!" | "Click!"),
                ButtonStyle::Success,
                1,
            ),
            None => (
                say!(
                    "⚡ Gleich wird der Knopf grün. Wer dann zuerst klickt, gewinnt. Wer zu früh klickt, ist raus."
                        | "⚡ The button is about to turn green. The first click after that wins. Click too early and you are out."
                ),
                say!("Warten …" | "Wait …"),
                ButtonStyle::Secondary,
                0,
            ),
        };
        (text, rows(vec![button(key(id, value), label, style)]))
    }

    pub fn show(&self, id: u64, note: &str) -> Response {
        let (text, rows) = self.parts(id, note);
        response(text, false).components(rows)
    }
}

const ROUNDS: u32 = 5;
const SKIP: usize = 0;

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Easy,
    Medium,
    Hard,
}

/// Aufgabe und Ergebnis.
fn task(level: Level, rng: &mut impl Rng) -> (String, i64) {
    let plus = rng.random_bool(0.5);
    match level {
        Level::Easy => {
            let (a, b) = (rng.random_range(5..=50), rng.random_range(2..=30));
            // Ergebnisse unter null sind erst ab „mittel“ dabei.
            let (a, b) = if plus { (a, b) } else { (a.max(b), a.min(b)) };
            sum(a, b, plus)
        }
        Level::Medium if rng.random_bool(0.5) => {
            let (a, b) = (rng.random_range(3..=12), rng.random_range(3..=12));
            (format!("{a} × {b}"), a * b)
        }
        Level::Medium => sum(rng.random_range(20..=199), rng.random_range(20..=199), plus),
        Level::Hard => {
            let (a, b) = (rng.random_range(6..=19), rng.random_range(6..=19));
            let c = rng.random_range(10..=99);
            let (text, result) = sum(a * b, c, plus);
            let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
            (format!("{a} × {b}{rest}"), result)
        }
    }
}

fn sum(a: i64, b: i64, plus: bool) -> (String, i64) {
    match plus {
        true => (format!("{a} + {b}"), a + b),
        false => (format!("{a} − {b}"), a - b),
    }
}

pub struct Sums {
    starter: UserId,
    level: Level,
    points: HashMap<UserId, u32>,
    round: u32,
    task: (String, i64),
    last: String,
}

impl Sums {
    pub fn new(starter: UserId, level: Level) -> Self {
        Self {
            starter,
            level,
            points: HashMap::new(),
            round: 1,
            task: task(level, &mut rand::rng()),
            last: String::new(),
        }
    }

    /// Die laufende Aufgabe für das Formular und ihre Nummer.
    pub fn question(&self) -> (String, u32) {
        (format!("{} = ?", self.task.0), self.round)
    }

    fn next(&mut self) -> Step {
        self.round += 1;
        if self.round <= ROUNDS {
            self.task = task(self.level, &mut rand::rng());
            return Step::Show;
        }
        Step::Over(self.winners(), 25)
    }

    fn winners(&self) -> Vec<UserId> {
        let most = self.points.values().max().copied().unwrap_or(0);
        let mut all: Vec<_> = self.points.iter().filter(|(_, n)| **n == most).collect();
        all.sort();
        all.into_iter().map(|(user, _)| *user).collect()
    }

    pub fn press(&mut self, user: UserId, value: usize) -> Step {
        if value != SKIP || user != self.starter {
            return Step::Tell(say!(
                "Überspringen darf nur, wer das Spiel gestartet hat."
                    | "Only the person who started the game may skip."
            ));
        }
        self.last = say!(
            "Übersprungen: {} = {}" | "Skipped: {} = {}",
            self.task.0,
            self.task.1
        );
        self.next()
    }

    pub fn typed(&mut self, user: UserId, round: u32, text: &str) -> Step {
        if round != self.round {
            return Step::Missed(say!(
                "Jemand war schneller, es läuft schon die nächste Aufgabe."
                    | "Someone was faster, the next task is already on."
            ));
        }
        let typed = text.trim().replace(['−', '–'], "-");
        match typed.parse::<i64>() {
            Ok(n) if n == self.task.1 => {}
            Ok(_) => {
                return Step::Missed(say!(
                    "❌ Das stimmt nicht. Versuch es noch einmal!"
                        | "❌ That's not right. Try again!"
                ))
            }
            Err(_) => return Step::Tell(say!("Schreib eine Zahl." | "Write a number.")),
        }
        *self.points.entry(user).or_default() += 1;
        self.last = say!(
            "✅ <@{user}>: {} = {}" | "✅ <@{user}>: {} = {}",
            self.task.0,
            self.task.1
        );
        self.next()
    }

    pub fn show(&self, id: u64, note: &str) -> Response {
        let over = self.round > ROUNDS;
        let mut points: Vec<_> = self.points.iter().collect();
        points.sort_by_key(|(user, n)| (std::cmp::Reverse(**n), **user));
        let points = points
            .iter()
            .take(10)
            .map(|(user, n)| format!("<@{user}>: {n}"));
        let points = points.collect::<Vec<_>>().join("\n");
        let state = match over {
            false => say!(
                "Aufgabe {} von {ROUNDS}\n## {}" | "Task {} of {ROUNDS}\n## {}",
                self.round,
                self.task.0
            ),
            true => match self.winners()[..] {
                [] => say!("Niemand hat gewonnen." | "Nobody won."),
                [w] => say!("🏆 <@{w}> gewinnt!{note}" | "🏆 <@{w}> wins!{note}"),
                _ => say!("Gleichstand an der Spitze!{note}" | "A tie at the top!{note}"),
            },
        };
        let body = format!("{}\n{state}\n\n{points}", self.last);
        let mut buttons = vec![];
        if !over {
            let answer = say!("Antworten" | "Answer");
            let skip = say!("Überspringen" | "Skip");
            buttons.push(button(key(id, "ask"), answer, ButtonStyle::Primary));
            buttons.push(button(key(id, SKIP), skip, ButtonStyle::Secondary));
        }
        response("", false)
            .embed(embed(
                say!("🧮 Kopfrechnen" | "🧮 Mental arithmetic"),
                body.trim(),
            ))
            .components(rows(buttons))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: UserId = UserId::new(1);
    const B: UserId = UserId::new(2);

    #[test]
    fn early_clicks_are_out() {
        let mut game = Click::default();
        assert!(matches!(game.press(A, 0), Step::Missed(_)));
        assert!(matches!(game.press(B, 1), Step::Missed(_)));
        let mut game = Click::default();
        game.press(A, 0);
        game.start();
        assert!(matches!(game.press(A, 1), Step::Tell(_)));
        // Der alte graue Knopf zählt auch nach dem Start als zu früh.
        assert!(matches!(game.press(UserId::new(3), 0), Step::Missed(_)));
        assert!(matches!(game.press(B, 1), Step::Over(w, _) if w == [B]));
        assert_eq!(game.winner.map(|w| w.0), Some(B));
    }

    #[test]
    fn tasks_have_the_result_they_show() {
        let rng = &mut rand::rng();
        for level in [Level::Easy, Level::Medium, Level::Hard] {
            for _ in 0..500 {
                let (text, result) = task(level, rng);
                let parts: Vec<_> = text.split(' ').collect();
                let mut value: i64 = parts[0].parse().unwrap();
                for pair in parts[1..].chunks(2) {
                    let n: i64 = pair[1].parse().unwrap();
                    match pair[0] {
                        "×" => value *= n,
                        "+" => value += n,
                        "−" => value -= n,
                        other => panic!("{other}"),
                    }
                }
                assert_eq!(value, result, "{text}");
                assert!(level != Level::Easy || result >= 0);
            }
        }
    }

    #[test]
    fn five_rounds_decide_the_race() {
        let mut game = Sums::new(A, Level::Easy);
        for (round, who) in [(1, A), (2, B), (3, B), (4, A)] {
            assert!(matches!(game.typed(who, round, "x"), Step::Tell(_)));
            let wrong = (game.task.1 + 1).to_string();
            assert!(matches!(game.typed(who, round, &wrong), Step::Missed(_)));
            let right = format!(" {} ", game.task.1);
            assert!(matches!(game.typed(who, round, &right), Step::Show));
            assert!(matches!(game.typed(who, round, &right), Step::Missed(_)));
        }
        assert!(matches!(game.press(B, SKIP), Step::Tell(_)));
        match game.press(A, SKIP) {
            Step::Over(winners, _) => assert_eq!(winners, [A, B]),
            _ => panic!(),
        }
        let mut game = Sums::new(A, Level::Hard);
        for _ in 1..ROUNDS {
            game.press(A, SKIP);
        }
        assert!(matches!(game.press(A, SKIP), Step::Over(w, _) if w.is_empty()));
    }
}
