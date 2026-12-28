//! 2048: gleiche Zahlen zusammenschieben.

use rand::{seq::IndexedRandom, Rng};
use serenity::all::{ButtonStyle, UserId};

use super::{key, stranger, Step};
use crate::discord::kit::{button, response, rows, Response};

const SIDE: usize = 4;
const STOP: usize = 4;
const ARROWS: [&str; 4] = ["⬅️", "⬆️", "⬇️", "➡️"];

type Board = [u32; SIDE * SIDE];

pub struct Slide {
    owner: UserId,
    board: Board,
    points: u32,
    goal: u32,
    stopped: bool,
}

/// Schiebt eine Reihe nach links. Jede Zahl verschmilzt je Zug nur einmal.
fn push(line: [u32; SIDE]) -> ([u32; SIDE], u32) {
    let (mut out, mut at, mut gained) = ([0; SIDE], 0, 0);
    let mut fresh = false;
    for n in line.into_iter().filter(|n| *n > 0) {
        if at > 0 && !fresh && out[at - 1] == n {
            out[at - 1] = 2 * n;
            gained += 2 * n;
            fresh = true;
        } else {
            out[at] = n;
            at += 1;
            fresh = false;
        }
    }
    (out, gained)
}

/// Felder einer Reihe, beginnend an der Seite, zu der geschoben wird.
fn line(direction: usize, i: usize) -> [usize; SIDE] {
    [0, 1, 2, 3].map(|k| match direction {
        0 => i * SIDE + k,
        1 => k * SIDE + i,
        2 => (SIDE - 1 - k) * SIDE + i,
        _ => i * SIDE + SIDE - 1 - k,
    })
}

fn shift(board: &Board, direction: usize) -> (Board, u32) {
    let (mut new, mut gained) = (*board, 0);
    for i in 0..SIDE {
        let cells = line(direction, i);
        let (moved, more) = push(cells.map(|c| board[c]));
        for (cell, n) in cells.into_iter().zip(moved) {
            new[cell] = n;
        }
        gained += more;
    }
    (new, gained)
}

fn is_stuck(board: &Board) -> bool {
    (0..4).all(|d| shift(board, d).0 == *board)
}

impl Slide {
    pub fn new(owner: UserId, goal: u32) -> Self {
        let mut new = Self {
            owner,
            board: [0; SIDE * SIDE],
            points: 0,
            goal,
            stopped: false,
        };
        let rng = &mut rand::rng();
        new.add(rng);
        new.add(rng);
        new
    }

    /// Eine neue 2, selten eine 4, auf einem freien Feld.
    fn add(&mut self, rng: &mut impl Rng) {
        let free: Vec<_> = (0..self.board.len())
            .filter(|i| self.board[*i] == 0)
            .collect();
        if let Some(cell) = free.choose(rng) {
            self.board[*cell] = if rng.random_bool(0.1) { 4 } else { 2 };
        }
    }

    fn won(&self) -> bool {
        self.board.iter().any(|n| *n >= self.goal)
    }

    pub fn press(&mut self, user: UserId, value: usize) -> Step {
        if user != self.owner {
            return stranger();
        }
        if value >= STOP {
            self.stopped = true;
            return Step::Over(vec![], 0);
        }
        let (new, gained) = shift(&self.board, value);
        if new == self.board {
            return Step::Tell(say!(
                "In diese Richtung bewegt sich nichts." | "Nothing moves in that direction."
            ));
        }
        self.board = new;
        self.points += gained;
        if self.won() {
            return Step::Over(vec![user], u64::from(self.goal / 16));
        }
        self.add(&mut rand::rng());
        match is_stuck(&self.board) {
            true => Step::Over(vec![], 0),
            false => Step::Show,
        }
    }

    pub fn show(&self, id: u64, note: &str) -> Response {
        let stuck = is_stuck(&self.board);
        let over = self.stopped || self.won() || stuck;
        let lines = self.board.chunks(SIDE).map(|line| {
            let line = line.iter().map(|n| match n {
                0 => format!("{:>5}", "·"),
                n => format!("{n:>5}"),
            });
            line.collect::<String>()
        });
        let field = lines.collect::<Vec<_>>().join("\n\n");
        let state = match () {
            _ if self.won() => say!(
                "🏆 {} erreicht!{note}" | "🏆 You reached {}!{note}",
                self.goal
            ),
            _ if self.stopped => say!("Beendet." | "Stopped."),
            _ if stuck => say!("Kein Zug mehr möglich." | "No moves left."),
            _ => say!(
                "Schiebe gleiche Zahlen zusammen, bis {} da steht."
                    | "Push equal numbers together until you see {}.",
                self.goal
            ),
        };
        let text = say!(
            "🔢 **2048** · <@{}> · Punkte: {}\n```\n{field}\n```{state}"
                | "🔢 **2048** · <@{}> · Points: {}\n```\n{field}\n```{state}",
            self.owner,
            self.points
        );
        let mut buttons: Vec<_> = ARROWS
            .iter()
            .enumerate()
            .map(|(i, arrow)| {
                let shut = over || shift(&self.board, i).0 == self.board;
                button(key(id, i), *arrow, ButtonStyle::Primary).disabled(shut)
            })
            .collect();
        let stop = say!("Beenden" | "Stop");
        buttons.push(button(key(id, STOP), stop, ButtonStyle::Secondary).disabled(over));
        response(text, false).components(rows(buttons))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: UserId = UserId::new(1);

    #[test]
    fn equal_numbers_merge_once_per_move() {
        for (before, after, gained) in [
            ([2, 2, 2, 2], [4, 4, 0, 0], 8),
            ([4, 2, 2, 0], [4, 4, 0, 0], 4),
            ([2, 2, 4, 0], [4, 4, 0, 0], 4),
            ([2, 0, 0, 2], [4, 0, 0, 0], 4),
            ([2, 0, 2, 2], [4, 2, 0, 0], 4),
            ([8, 4, 2, 0], [8, 4, 2, 0], 0),
            ([0, 0, 0, 0], [0, 0, 0, 0], 0),
        ] {
            assert_eq!(push(before), (after, gained), "{before:?}");
        }
    }

    #[test]
    fn every_direction_pushes_to_its_side() {
        let mut board = [0; 16];
        board[5] = 2;
        for (direction, cell) in [(0, 4), (1, 1), (2, 13), (3, 7)] {
            let (new, _) = shift(&board, direction);
            assert_eq!(new[cell], 2, "{direction}");
            assert_eq!(new.iter().sum::<u32>(), 2);
        }
    }

    #[test]
    fn it_ends_when_nothing_moves_or_the_goal_is_reached() {
        let full: Board = std::array::from_fn(|i| if (i + i / 4) % 2 == 0 { 2 } else { 4 });
        assert!(is_stuck(&full));
        let mut open = full;
        open[15] = 0;
        assert!(!is_stuck(&open));

        let mut game = Slide::new(A, 256);
        assert_eq!(game.board.iter().filter(|n| **n > 0).count(), 2);
        assert!(matches!(game.press(UserId::new(2), 0), Step::Tell(_)));
        game.board = [0; 16];
        game.board[0] = 128;
        // Links oben bewegt sich nichts.
        assert!(matches!(game.press(A, 0), Step::Tell(_)));
        game.board[3] = 128;
        assert!(matches!(game.press(A, 0), Step::Over(w, 16) if w == [A]));
        assert!(matches!(game.press(A, usize::MAX), Step::Over(w, _) if w.is_empty()));
    }
}
