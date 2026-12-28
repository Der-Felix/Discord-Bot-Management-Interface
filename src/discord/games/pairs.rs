//! Memory: Paare finden, allein oder zu zweit.

use rand::{seq::SliceRandom, Rng};
use serenity::all::{ButtonStyle, UserId};

use super::{key, stranger, waiting, Step};
use crate::discord::kit::{button, response, rows, Response};

const CARDS: usize = 20;
/// Allein ist es mit höchstens so vielen Versuchen gewonnen.
const LIMIT: u32 = 20;
const PICTURES: [&str; 20] = [
    "🐶", "🐱", "🦊", "🐸", "🐼", "🦉", "🐙", "🦋", "🍎", "🍌", "🍓", "🍕", "🍩", "⚽", "🎸", "🚀",
    "🌈", "🌵", "🎈", "🔑",
];

pub struct Pairs {
    /// Eine Person oder zwei.
    players: Vec<UserId>,
    /// Bild je Karte.
    cards: Vec<usize>,
    found: Vec<bool>,
    /// Aufgedeckt. Zwei verschiedene bleiben bis zum nächsten Zug liegen.
    open: Vec<usize>,
    points: [u32; 2],
    turn: usize,
    tries: u32,
}

impl Pairs {
    pub fn new(own: UserId, other: Option<UserId>, rng: &mut impl Rng) -> Self {
        let mut pictures: Vec<_> = (0..PICTURES.len()).collect();
        pictures.shuffle(rng);
        let half = &pictures[..CARDS / 2];
        let mut cards = [half, half].concat();
        cards.shuffle(rng);
        Self {
            players: [own].into_iter().chain(other).collect(),
            cards,
            found: vec![false; CARDS],
            open: vec![],
            points: [0; 2],
            turn: 0,
            tries: 0,
        }
    }

    pub fn press(&mut self, user: UserId, card: usize) -> Step {
        if !self.players.contains(&user) {
            return stranger();
        }
        if self.players.get(self.turn) != Some(&user) {
            return waiting();
        }
        let again = self.open.len() == 1 && self.open.contains(&card);
        if again || self.found.get(card) != Some(&false) {
            return Step::Tell(say!(
                "Diese Karte liegt schon offen." | "This card is already face up."
            ));
        }
        if self.open.len() == 2 {
            self.open.clear();
        }
        self.open.push(card);
        let [a, b] = self.open[..] else {
            return Step::Show;
        };
        self.tries += 1;
        if self.cards[a] == self.cards[b] {
            self.found[a] = true;
            self.found[b] = true;
            self.points[self.turn] += 1;
            self.open.clear();
        } else {
            self.turn = (self.turn + 1) % self.players.len();
        }
        match self.over() {
            true => Step::Over(self.winner().into_iter().collect(), 25),
            false => Step::Show,
        }
    }

    fn over(&self) -> bool {
        self.found.iter().all(|f| *f)
    }

    fn winner(&self) -> Option<UserId> {
        let [a, b] = self.points;
        match self.players[..] {
            [own] => (self.tries <= LIMIT).then_some(own),
            _ if a == b => None,
            _ => self.players.get(usize::from(b > a)).copied(),
        }
    }

    pub fn show(&self, id: u64, note: &str) -> Response {
        let over = self.over();
        let head = match self.players[..] {
            [own] => say!(
                "🧩 **Memory** · <@{own}>\nVersuche: {} · Ziel: höchstens {LIMIT}"
                    | "🧩 **Memory** · <@{own}>\nTries: {} · Goal: at most {LIMIT}",
                self.tries
            ),
            _ => say!(
                "🧩 **Memory**\n<@{}> {} : {} <@{}>" | "🧩 **Memory**\n<@{}> {} : {} <@{}>",
                self.players[0],
                self.points[0],
                self.points[1],
                self.players[1]
            ),
        };
        let state = match (over, self.winner()) {
            (true, Some(w)) => say!("🏆 <@{w}> gewinnt!{note}" | "🏆 <@{w}> wins!{note}"),
            (true, None) if self.players.len() == 1 => {
                say!("Alle Paare gefunden!" | "All pairs found!")
            }
            (true, None) => say!("Unentschieden!" | "It's a draw!"),
            _ => say!(
                "<@{0}> deckt auf. Ein Paar darf man behalten und weitermachen."
                    | "<@{0}> turns cards. Keep a pair and go again.",
                self.players[self.turn]
            ),
        };
        let buttons = self.cards.iter().enumerate().map(|(i, picture)| {
            let (label, style) = match () {
                _ if self.found[i] => (PICTURES[*picture], ButtonStyle::Success),
                _ if self.open.contains(&i) => (PICTURES[*picture], ButtonStyle::Primary),
                _ => ("?", ButtonStyle::Secondary),
            };
            // Zwei verschiedene Karten sind schon wieder wählbar.
            let shut = self.open.len() == 1 && self.open.contains(&i);
            button(key(id, i), label, style).disabled(over || self.found[i] || shut)
        });
        response(format!("{head}\n{state}"), false).components(rows(buttons.collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: UserId = UserId::new(1);
    const B: UserId = UserId::new(2);

    fn sorted(other: Option<UserId>) -> Pairs {
        let mut game = Pairs::new(A, other, &mut rand::rng());
        // 0 und 1, 2 und 3 und so weiter sind Paare.
        game.cards = (0..CARDS).map(|i| i / 2).collect();
        game
    }

    #[test]
    fn every_picture_lies_there_twice() {
        let game = Pairs::new(A, None, &mut rand::rng());
        assert_eq!(game.cards.len(), CARDS);
        for picture in &game.cards {
            assert_eq!(game.cards.iter().filter(|c| *c == picture).count(), 2);
        }
    }

    #[test]
    fn a_pair_keeps_the_turn_and_a_miss_passes_it_on() {
        let mut game = sorted(Some(B));
        assert!(matches!(game.press(B, 0), Step::Tell(_)));
        assert!(matches!(game.press(UserId::new(9), 0), Step::Tell(_)));
        assert!(matches!(game.press(A, 0), Step::Show));
        assert!(matches!(game.press(A, 0), Step::Tell(_)));
        assert!(matches!(game.press(A, usize::MAX), Step::Tell(_)));
        assert!(matches!(game.press(A, 1), Step::Show));
        assert_eq!((game.points, game.turn), ([1, 0], 0));
        assert!(matches!(game.press(A, 1), Step::Tell(_)));
        game.press(A, 2);
        game.press(A, 4);
        assert_eq!((game.turn, game.open.len()), (1, 2));
        // Eine der beiden offenen Karten darf der nächste Zug wieder nehmen.
        assert!(matches!(game.press(B, 2), Step::Show));
        assert_eq!(game.open, [2]);
    }

    #[test]
    fn it_ends_with_the_last_pair() {
        let mut game = sorted(None);
        for i in 0..CARDS - 1 {
            assert!(matches!(game.press(A, i), Step::Show));
        }
        match game.press(A, CARDS - 1) {
            Step::Over(winners, _) => assert_eq!(winners, [A]),
            _ => panic!(),
        }
        game.tries = LIMIT + 1;
        assert_eq!(game.winner(), None);
        let mut game = sorted(Some(B));
        game.points = [5, 5];
        assert_eq!(game.winner(), None);
        game.points = [4, 6];
        assert_eq!(game.winner(), Some(B));
    }
}
