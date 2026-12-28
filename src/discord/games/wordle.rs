//! Wortraten: ein Wort mit fünf Buchstaben in sechs Versuchen.

use std::collections::BTreeSet;

use rand::{seq::IndexedRandom, Rng};
use serenity::all::{ButtonStyle, UserId};

use super::{key, stranger, Step};
use crate::discord::{
    is_german,
    kit::{button, embed, response, rows, Response},
};

const LETTERS: usize = 5;
const TRIES: usize = 6;

pub struct Wordle {
    owner: UserId,
    word: Vec<char>,
    tries: Vec<Vec<char>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    Missing,
    Elsewhere,
    Right,
}

/// Bewertet einen Versuch. Kommt ein Buchstabe öfter vor als im Wort, zählen erst die an
/// der richtigen Stelle und dann die übrigen von links.
fn marks(word: &[char], guess: &[char]) -> Vec<Mark> {
    let hit = |i: usize| word.get(i) == guess.get(i);
    let mut left: Vec<char> = (0..word.len())
        .filter(|i| !hit(*i))
        .map(|i| word[i])
        .collect();
    let rate = |(i, c): (usize, &char)| {
        if hit(i) {
            return Mark::Right;
        }
        match left.iter().position(|l| l == c) {
            Some(at) => {
                left.swap_remove(at);
                Mark::Elsewhere
            }
            None => Mark::Missing,
        }
    };
    guess.iter().enumerate().map(rate).collect()
}

fn words(english: bool) -> impl Iterator<Item = &'static str> {
    let all = match english {
        true => include_str!("wordle_en.txt"),
        false => include_str!("wordle.txt"),
    };
    all.split_whitespace()
}

impl Wordle {
    pub fn new(owner: UserId, rng: &mut impl Rng) -> Self {
        let all: Vec<_> = words(!is_german()).collect();
        let word = all.choose(rng).copied().unwrap_or("LAMPE");
        Self {
            owner,
            word: word.chars().collect(),
            tries: vec![],
        }
    }

    fn won(&self) -> bool {
        self.tries.last() == Some(&self.word)
    }

    pub fn may_guess(&self, user: UserId) -> bool {
        user == self.owner
    }

    pub fn typed(&mut self, user: UserId, text: &str) -> Step {
        if !self.may_guess(user) {
            return stranger();
        }
        let guess: Vec<char> = text.trim().to_uppercase().chars().collect();
        if guess.len() != LETTERS || !guess.iter().all(|c| c.is_alphabetic()) {
            return Step::Tell(say!(
                "Das Wort braucht genau {LETTERS} Buchstaben."
                    | "The word needs exactly {LETTERS} letters."
            ));
        }
        if self.tries.contains(&guess) {
            return Step::Tell(say!(
                "Dieses Wort hattest du schon." | "You already tried this word."
            ));
        }
        self.tries.push(guess);
        match () {
            _ if self.won() => Step::Over(vec![user], 25),
            _ if self.tries.len() >= TRIES => Step::Over(vec![], 0),
            _ => Step::Show,
        }
    }

    pub fn show(&self, id: u64, note: &str) -> Response {
        let over = self.won() || self.tries.len() >= TRIES;
        let mut lines = vec![];
        let mut missing = BTreeSet::<char>::new();
        for guess in &self.tries {
            let marks = marks(&self.word, guess);
            missing.extend(guess.iter().copied().filter(|c| !self.word.contains(c)));
            let marks = marks.iter().map(|m| match m {
                Mark::Right => "🟩",
                Mark::Elsewhere => "🟨",
                Mark::Missing => "⬛",
            });
            let letters: Vec<_> = guess.iter().map(char::to_string).collect();
            lines.push(format!(
                "{} `{}`",
                marks.collect::<String>(),
                letters.join(" ")
            ));
        }
        lines.extend((lines.len()..TRIES).map(|_| "⬜".repeat(LETTERS)));
        let word: String = self.word.iter().collect();
        let state = match () {
            _ if self.won() => say!("🏆 Erraten!{note}" | "🏆 You got it!{note}"),
            _ if over => say!("Es war **{word}**." | "It was **{word}**."),
            _ if missing.is_empty() => say!(
                "🟩 richtig · 🟨 andere Stelle · ⬛ nicht im Wort"
                    | "🟩 right · 🟨 other place · ⬛ not in the word"
            ),
            _ => {
                let missing: Vec<_> = missing.iter().map(|c| c.to_string()).collect();
                let missing = missing.join(" ");
                say!("Nicht im Wort: {missing}" | "Not in the word: {missing}")
            }
        };
        let body = say!(
            "<@{}> sucht ein Wort mit {LETTERS} Buchstaben.\n\n{}\n\n{state}"
                | "<@{}> is looking for a word with {LETTERS} letters.\n\n{}\n\n{state}",
            self.owner,
            lines.join("\n")
        );
        let ask = say!("Wort eingeben" | "Enter a word");
        let ask = button(key(id, "ask"), ask, ButtonStyle::Primary).disabled(over);
        response("", false)
            .embed(embed(say!("🟩 Wortraten" | "🟩 Word guess"), body))
            .components(rows(vec![ask]))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const A: UserId = UserId::new(1);

    fn shown(word: &str, guess: &str) -> String {
        let chars = |text: &str| text.chars().collect::<Vec<_>>();
        let marks = marks(&chars(word), &chars(guess)).into_iter();
        marks
            .map(|m| match m {
                Mark::Right => 'x',
                Mark::Elsewhere => 'o',
                Mark::Missing => '.',
            })
            .collect()
    }

    #[test]
    fn double_letters_count_only_as_often_as_they_are_there() {
        for (word, guess, wanted) in [
            ("LAMPE", "LAMPE", "xxxxx"),
            // A und E stehen richtig, die anderen drei sind vertauscht.
            ("LAMPE", "PALME", "oxoox"),
            ("KANNE", "NANNE", ".xxxx"),
            ("KANTE", "NANNE", ".xx.x"),
            ("SPEED", "ERASE", "o..oo"),
            ("ABBEY", "BABES", "ooxx."),
            ("BLUME", "HOTTT", "....."),
        ] {
            assert_eq!(shown(word, guess), wanted, "{word} {guess}");
        }
    }

    #[test]
    fn a_game_takes_six_words_at_most() {
        let mut game = Wordle::new(A, &mut rand::rng());
        game.word = "LAMPE".chars().collect();
        assert!(matches!(game.typed(UserId::new(2), "LAMPE"), Step::Tell(_)));
        for bad in ["", "LAMP", "LAMPEN", "12345", "LA PE"] {
            assert!(matches!(game.typed(A, bad), Step::Tell(_)), "{bad}");
        }
        for guess in ["blume", "KANTE", "Vögel", "TISCH", "RADIO"] {
            assert!(matches!(game.typed(A, guess), Step::Show), "{guess}");
        }
        assert!(matches!(game.typed(A, "Blume"), Step::Tell(_)));
        match game.typed(A, " lampe ") {
            Step::Over(winners, _) => assert_eq!(winners, [A]),
            _ => panic!(),
        }
        game.tries.pop();
        assert!(matches!(game.typed(A, "MUSIK"), Step::Over(w, _) if w.is_empty()));
    }

    #[test]
    fn all_words_have_five_plain_letters() {
        for english in [true, false] {
            let all: Vec<_> = words(english).collect();
            assert!(all.len() >= 150, "{}", all.len());
            assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
            for word in all {
                let plain = word.chars().all(|c| c.is_ascii_uppercase());
                assert!(plain && word.len() == LETTERS, "{word}");
            }
        }
    }
}
