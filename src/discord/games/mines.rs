//! Minesweeper auf zwanzig Feldern, mehr Schaltflächen erlaubt Discord nicht.

use rand::{seq::SliceRandom, Rng};
use serenity::all::{ButtonStyle, CreateActionRow, UserId};

use super::{key, stranger, Step};
use crate::discord::kit::{button, response, rows, Response};

const WIDTH: usize = 5;
const CELLS: usize = 20;
const FLAG: usize = CELLS;
const STOP: usize = CELLS + 1;
/// So viele passen immer noch neben das erste Feld und seine Nachbarn.
pub const MOST: u64 = 8;

pub struct Mines {
    owner: UserId,
    count: usize,
    /// Leer bis zum ersten Zug, der dadurch nie auf eine Mine trifft.
    mines: Vec<bool>,
    open: Vec<bool>,
    flags: Vec<bool>,
    flagging: bool,
    lost: bool,
}

/// Felder ringsum, ohne über den Rand zu springen.
fn around(cell: usize) -> impl Iterator<Item = usize> {
    let (x, y) = ((cell % WIDTH) as isize, (cell / WIDTH) as isize);
    let all = (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy)));
    all.filter(move |at| *at != (x, y))
        .filter(|(x, y)| {
            (0..WIDTH as isize).contains(x) && (0..(CELLS / WIDTH) as isize).contains(y)
        })
        .map(|(x, y)| y as usize * WIDTH + x as usize)
}

impl Mines {
    pub fn new(owner: UserId, count: u64) -> Self {
        Self {
            owner,
            count: count.clamp(1, MOST) as usize,
            mines: vec![],
            open: vec![false; CELLS],
            flags: vec![false; CELLS],
            flagging: false,
            lost: false,
        }
    }

    fn lay(&mut self, first: usize, rng: &mut impl Rng) {
        let mut free: Vec<_> = (0..CELLS)
            .filter(|c| *c != first && !around(first).any(|n| n == *c))
            .collect();
        free.shuffle(rng);
        self.mines = vec![false; CELLS];
        for cell in free.into_iter().take(self.count) {
            self.mines[cell] = true;
        }
    }

    fn near(&self, cell: usize) -> usize {
        around(cell).filter(|c| self.mines[*c]).count()
    }

    /// Deckt auf. Ohne Mine ringsum öffnen sich auch die Nachbarn.
    fn reveal(&mut self, cell: usize) {
        let mut next = vec![cell];
        while let Some(cell) = next.pop() {
            if std::mem::replace(&mut self.open[cell], true) {
                continue;
            }
            self.flags[cell] = false;
            if self.near(cell) == 0 {
                next.extend(around(cell));
            }
        }
    }

    fn won(&self) -> bool {
        self.open.iter().filter(|o| **o).count() == CELLS - self.count
    }

    pub fn press(&mut self, user: UserId, value: usize) -> Step {
        if user != self.owner {
            return stranger();
        }
        if value == FLAG {
            self.flagging = !self.flagging;
            return Step::Show;
        }
        if value == STOP {
            self.lost = true;
            return Step::Over(vec![], 0);
        }
        if self.open.get(value) != Some(&false) {
            return Step::Tell(say!(
                "Dieses Feld ist schon offen." | "This field is already open."
            ));
        }
        if self.flagging {
            self.flags[value] = !self.flags[value];
            return Step::Show;
        }
        if self.flags[value] {
            return Step::Tell(say!(
                "Hier steckt eine Fahne. Nimm sie erst weg."
                    | "There is a flag here. Remove it first."
            ));
        }
        if self.mines.is_empty() {
            self.lay(value, &mut rand::rng());
        }
        if self.mines[value] {
            self.lost = true;
            return Step::Over(vec![], 0);
        }
        self.reveal(value);
        match self.won() {
            true => Step::Over(vec![user], 5 * self.count as u64),
            false => Step::Show,
        }
    }

    pub fn show(&self, id: u64, note: &str) -> Response {
        let over = self.lost || self.won();
        let flags = self.flags.iter().filter(|f| **f).count();
        let state = match () {
            _ if self.lost => say!("💥 Verloren!" | "💥 You lost!"),
            _ if over => say!("🏆 Geschafft!{note}" | "🏆 You made it!{note}"),
            _ if self.flagging => {
                say!("🚩 Du setzt gerade Fahnen." | "🚩 You are placing flags.")
            }
            _ => say!("Tippe auf ein Feld." | "Tap a field."),
        };
        let head = say!(
            "💣 **Minesweeper** · <@{}>\nMinen: {} · Fahnen: {flags}\n{state}"
                | "💣 **Minesweeper** · <@{}>\nMines: {} · Flags: {flags}\n{state}",
            self.owner,
            self.count
        );
        let buttons = (0..CELLS).map(|i| {
            let mine = over && self.mines.get(i) == Some(&true);
            let (label, style) = match () {
                _ if self.open[i] => match self.near(i) {
                    0 => ("▫️".to_owned(), ButtonStyle::Success),
                    n => (n.to_string(), ButtonStyle::Success),
                },
                _ if mine => ("💣".into(), ButtonStyle::Danger),
                _ if self.flags[i] => ("🚩".into(), ButtonStyle::Primary),
                _ => ("·".into(), ButtonStyle::Secondary),
            };
            button(key(id, i), label, style).disabled(over || self.open[i])
        });
        let mut all = rows(buttons.collect());
        if !over {
            let style = match self.flagging {
                true => ButtonStyle::Primary,
                false => ButtonStyle::Secondary,
            };
            all.push(CreateActionRow::Buttons(vec![
                button(key(id, FLAG), say!("🚩 Fahnen" | "🚩 Flags"), style),
                button(
                    key(id, STOP),
                    say!("Aufgeben" | "Give up"),
                    ButtonStyle::Danger,
                ),
            ]));
        }
        response(head, false).components(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: UserId = UserId::new(1);

    #[test]
    fn neighbours_stay_inside() {
        let count = |cell| around(cell).count();
        assert_eq!(
            [count(0), count(4), count(2), count(7), count(19)],
            [3, 3, 5, 8, 3]
        );
        assert!(!around(4).any(|c| c == 5) && !around(5).any(|c| c == 4));
    }

    #[test]
    fn the_first_field_is_always_safe() {
        for cell in 0..CELLS {
            for _ in 0..20 {
                let mut game = Mines::new(A, MOST);
                assert!(!matches!(game.press(A, cell), Step::Tell(_)));
                assert!(!game.lost && game.open[cell] && game.near(cell) == 0);
                assert_eq!(game.mines.iter().filter(|m| **m).count(), MOST as usize);
            }
        }
    }

    #[test]
    fn all_safe_fields_win_and_a_mine_loses() {
        let field = || {
            let mut game = Mines::new(A, 2);
            game.mines = vec![false; CELLS];
            game.mines[0] = true;
            game.mines[2] = true;
            game
        };
        let mut game = field();
        assert!(matches!(game.press(UserId::new(2), 1), Step::Tell(_)));
        // 15 ist weit weg von beiden Minen, nur 1 bleibt dazwischen zu.
        assert!(matches!(game.press(A, 15), Step::Show));
        let left: Vec<_> = (0..CELLS)
            .filter(|c| !game.open[*c] && !game.mines[*c])
            .collect();
        let mut last = Step::Show;
        for cell in left {
            last = game.press(A, cell);
        }
        assert!(game.won() && matches!(last, Step::Over(w, 10) if w == [A]));

        let mut game = field();
        assert!(matches!(game.press(A, FLAG), Step::Show));
        assert!(matches!(game.press(A, 0), Step::Show));
        assert!(matches!(game.press(A, FLAG), Step::Show));
        // Unter der Fahne passiert nichts.
        assert!(matches!(game.press(A, 0), Step::Tell(_)));
        assert!(matches!(game.press(A, usize::MAX), Step::Tell(_)));
        assert!(matches!(game.press(A, 2), Step::Over(w, _) if w.is_empty()));
        assert!(game.lost);
    }
}
