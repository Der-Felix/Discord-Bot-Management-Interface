//! Der Bot als Gegner bei Tic-Tac-Toe und Vier gewinnt.

use rand::{seq::IndexedRandom, Rng};

use super::{drop_into, winner, COLUMNS, LINES};

/// Höchstens so viele Stellungen schaut sich der Bot je Zug an. Das hält jeden Zug bei
/// wenigen Millisekunden, egal wie verzwickt die Lage ist.
const BUDGET: u32 = 40_000;
const DEEPEST: u32 = 14;
const WON: i32 = 100_000;

/// Zug des Bots (Stein 2), `None` bei vollem Feld.
pub fn reply(cells: &[u8], four: bool, rng: &mut impl Rng) -> Option<usize> {
    match four {
        true => drop_into(cells, column(cells, rng)?),
        false => best(cells).choose(rng).copied(),
    }
}

/// Alle gleich guten Felder bei Tic-Tac-Toe. Der Bot kann damit nicht verlieren.
fn best(cells: &[u8]) -> Vec<usize> {
    let mut cells = cells.to_vec();
    let mut found = (i32::MIN, vec![]);
    for i in 0..cells.len() {
        if cells[i] != 0 {
            continue;
        }
        cells[i] = 2;
        let value = -outcome(&mut cells, 1, -100, 100);
        cells[i] = 0;
        if value > found.0 {
            found = (value, vec![]);
        }
        if value == found.0 {
            found.1.push(i);
        }
    }
    found.1
}

/// Wert der Stellung für `who`, der dran ist. Schnelle Siege zählen mehr.
fn outcome(cells: &mut [u8], who: u8, mut low: i32, high: i32) -> i32 {
    let free = cells.iter().filter(|c| **c == 0).count() as i32;
    match winner(cells, 3, 3) {
        0 => {}
        3 => return 0,
        w => return if w == who { 10 + free } else { -10 - free },
    }
    for i in 0..cells.len() {
        if cells[i] != 0 {
            continue;
        }
        cells[i] = who;
        let value = -outcome(cells, 3 - who, -high, -low);
        cells[i] = 0;
        low = low.max(value);
        if low >= high {
            break;
        }
    }
    low
}

// Vier gewinnt als Bitfeld: je Spalte sieben Bits von unten, das oberste bleibt leer.
const STEP: usize = LINES + 1;
/// Die Mitte zuerst, dort liegen meist die besten Züge.
const ORDER: [usize; COLUMNS] = [3, 2, 4, 1, 5, 0, 6];

fn bit(column: usize, height: usize) -> u64 {
    1 << (column * STEP + height)
}

/// Steine von Spieler 1 und Spieler 2.
fn stones(cells: &[u8]) -> [u64; 2] {
    let mut all = [0; 2];
    for (i, c) in cells.iter().enumerate().take(COLUMNS * LINES) {
        if let Some(own) = usize::from(*c).checked_sub(1).and_then(|c| all.get_mut(c)) {
            *own |= bit(i % COLUMNS, LINES - 1 - i / COLUMNS);
        }
    }
    all
}

fn has_four(own: u64) -> bool {
    [1, STEP, STEP - 1, STEP + 1].iter().any(|step| {
        let pairs = own & (own >> step);
        pairs & (pairs >> (2 * step)) != 0
    })
}

/// Das Bit, auf dem ein Stein in dieser Spalte landet.
fn landing(taken: u64, column: usize) -> Option<u64> {
    let free = taken & bit(column, LINES - 1) == 0;
    free.then(|| (taken + bit(column, 0)) & !taken & (0b11_1111 << (column * STEP)))
}

/// Alle 69 Reihen, in denen vier Steine liegen können.
fn lines() -> &'static [u64] {
    static LINES_OF_FOUR: std::sync::OnceLock<Vec<u64>> = std::sync::OnceLock::new();
    LINES_OF_FOUR.get_or_init(|| {
        let mut all = vec![];
        for x in 0..COLUMNS as isize {
            for y in 0..LINES as isize {
                for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                    let (end_x, end_y) = (x + 3 * dx, y + 3 * dy);
                    if end_x < COLUMNS as isize && (0..LINES as isize).contains(&end_y) {
                        let at = |i| bit((x + i * dx) as usize, (y + i * dy) as usize);
                        all.push((0..4).map(at).sum());
                    }
                }
            }
        }
        all
    })
}

/// Schätzung: Reihen, die noch einem allein gehören, zählen nach ihren Steinen.
fn estimate(own: u64, other: u64) -> i32 {
    let worth = |a: u64, b: u64, line: u64| match b & line {
        0 => [0, 1, 6, 30, 0][(a & line).count_ones() as usize],
        _ => 0,
    };
    let all = lines().iter();
    all.map(|l| worth(own, other, *l) - worth(other, own, *l))
        .sum()
}

struct Search {
    left: u32,
}

impl Search {
    /// Wert für `own`, das dran ist. `None`, wenn die Zeit nicht reicht.
    fn value(&mut self, own: u64, other: u64, depth: u32, mut low: i32, high: i32) -> Option<i32> {
        self.left = self.left.checked_sub(1)?;
        let taken = own | other;
        let mut open = false;
        if depth == 0 {
            return Some(estimate(own, other));
        }
        for column in ORDER {
            let Some(stone) = landing(taken, column) else {
                continue;
            };
            open = true;
            let value = match has_four(own | stone) {
                true => WON + depth as i32,
                false => -self.value(other, own | stone, depth - 1, -high, -low)?,
            };
            low = low.max(value);
            if low >= high {
                break;
            }
        }
        Some(if open { low } else { 0 })
    }

    /// Alle gleich guten Spalten bei dieser Tiefe. `None` auch bei vollem Feld.
    fn columns(&mut self, own: u64, other: u64, depth: u32) -> Option<(i32, Vec<usize>)> {
        let mut found = (i32::MIN, vec![]);
        for column in ORDER {
            let Some(stone) = landing(own | other, column) else {
                continue;
            };
            let value = match has_four(own | stone) {
                true => WON + depth as i32,
                // Das volle Fenster, damit gleich gute Züge auch gleich viel wert sind.
                false => -self.value(other, own | stone, depth - 1, -2 * WON, 2 * WON)?,
            };
            if value > found.0 {
                found = (value, vec![]);
            }
            if value == found.0 {
                found.1.push(column);
            }
        }
        (!found.1.is_empty()).then_some(found)
    }
}

/// Sucht immer tiefer, bis das Budget verbraucht ist, und nimmt das letzte ganze Ergebnis.
fn column(cells: &[u8], rng: &mut impl Rng) -> Option<usize> {
    let [other, own] = stones(cells);
    let mut search = Search { left: BUDGET };
    let mut choice = vec![];
    for depth in 1..=DEEPEST {
        let Some((value, columns)) = search.columns(own, other, depth) else {
            break;
        };
        choice = columns;
        // Entschieden, tieferes Suchen ändert nichts mehr. Ein verlorenes Spiel zieht sich
        // von selbst in die Länge, weil frühe Niederlagen schlechter zählen.
        if value.abs() >= WON {
            break;
        }
    }
    choice.choose(rng).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spielt jeden möglichen Zug des Menschen gegen jede gute Antwort des Bots.
    fn never_lost(cells: &mut Vec<u8>) {
        for i in 0..9 {
            if cells[i] != 0 {
                continue;
            }
            cells[i] = 1;
            assert_ne!(winner(cells, 3, 3), 1, "{cells:?}");
            if winner(cells, 3, 3) == 0 {
                for answer in best(cells) {
                    cells[answer] = 2;
                    if winner(cells, 3, 3) == 0 {
                        never_lost(cells);
                    }
                    cells[answer] = 0;
                }
            }
            cells[i] = 0;
        }
    }

    #[test]
    fn the_bot_never_loses_tic_tac_toe() {
        never_lost(&mut vec![0; 9]);
        // Ein eigener Sieg geht vor Verteidigung.
        assert_eq!(best(&[1, 1, 0, 2, 2, 0, 1, 0, 0]), [5]);
        assert_eq!(best(&[1, 1, 0, 2, 0, 0, 0, 0, 0]), [2]);
        assert!(best(&[1, 2, 1, 1, 2, 2, 2, 1, 1]).is_empty());
    }

    fn play(moves: &[usize]) -> Vec<u8> {
        let mut cells = vec![0; COLUMNS * LINES];
        for (i, column) in moves.iter().enumerate() {
            let at = drop_into(&cells, *column).unwrap();
            cells[at] = 1 + (i % 2) as u8;
        }
        cells
    }

    #[test]
    fn the_bot_wins_and_blocks_in_connect_four() {
        let mut rng = rand::rng();
        assert_eq!(lines().len(), 69);
        // Drei übereinander: Der Bot muss oben drauf.
        assert_eq!(column(&play(&[0, 6, 0, 6, 0]), &mut rng), Some(0));
        // Der eigene Sieg ist besser als das Blocken.
        assert_eq!(column(&play(&[0, 6, 0, 6, 0, 6, 1]), &mut rng), Some(6));
        // Zwei Steine mit freien Enden würden sonst zur Zwickmühle.
        let blocked = column(&play(&[3, 3, 2]), &mut rng).unwrap();
        assert!([1, 4].contains(&blocked), "{blocked}");
        assert_eq!(column(&[1; COLUMNS * LINES], &mut rng), None);
    }

    #[test]
    fn bitboards_agree_with_the_plain_rules() {
        let mut rng = rand::rng();
        for _ in 0..300 {
            let mut cells = vec![0; COLUMNS * LINES];
            let mut who = 1;
            while winner(&cells, COLUMNS, 4) == 0 {
                let column = rng.random_range(0..COLUMNS);
                let [a, b] = stones(&cells);
                let at = drop_into(&cells, column);
                assert_eq!(at.is_some(), landing(a | b, column).is_some());
                if let Some(at) = at {
                    cells[at] = who;
                    who = 3 - who;
                }
                let [a, b] = stones(&cells);
                let shown = match (has_four(a), has_four(b)) {
                    (true, _) => 1,
                    (_, true) => 2,
                    _ if cells.contains(&0) => 0,
                    _ => 3,
                };
                assert_eq!(shown, winner(&cells, COLUMNS, 4));
            }
        }
    }

    #[test]
    fn a_random_player_has_no_chance() {
        let mut rng = rand::rng();
        for _ in 0..6 {
            let mut cells = vec![0; COLUMNS * LINES];
            while winner(&cells, COLUMNS, 4) == 0 {
                let Some(at) = drop_into(&cells, rng.random_range(0..COLUMNS)) else {
                    continue;
                };
                cells[at] = 1;
                if winner(&cells, COLUMNS, 4) == 0 {
                    let at = reply(&cells, true, &mut rng).unwrap();
                    cells[at] = 2;
                }
            }
            assert_eq!(winner(&cells, COLUMNS, 4), 2);
        }
    }
}
