//! Schiffe versenken auf einem kleinen Meer. Die eigene Flotte sieht nur, wer sie hat.

use rand::{seq::IndexedRandom, Rng};
use serenity::all::{ButtonStyle, CreateActionRow, UserId};

use super::{key, stranger, waiting, Step};
use crate::discord::kit::{button, response, rows, Response};

const WIDTH: usize = 5;
const CELLS: usize = 20;
const FLEET: usize = CELLS;
const MIX: usize = CELLS + 1;
/// Länge je Schiff. Im Meer steht die Nummer des Schiffs, 0 ist Wasser.
const SHIPS: [usize; 3] = [3, 2, 2];

type Sea = [u8; CELLS];

pub struct Ships {
    players: [UserId; 2],
    seas: [Sea; 2],
    /// Wohin jemand schon geschossen hat, immer auf das Meer der anderen Person.
    shots: [[bool; CELLS]; 2],
    turn: usize,
    last: String,
}

/// Alle Plätze für ein Schiff dieser Länge.
fn places(sea: &Sea, length: usize) -> Vec<Vec<usize>> {
    let mut all = vec![];
    for start in 0..CELLS {
        for step in [1, WIDTH] {
            let cells: Vec<_> = (0..length).map(|i| start + i * step).collect();
            let inside = match step {
                1 => start % WIDTH + length <= WIDTH,
                _ => cells.iter().all(|c| *c < CELLS),
            };
            if inside && cells.iter().all(|c| sea[*c] == 0) {
                all.push(cells);
            }
        }
    }
    all
}

fn fleet(rng: &mut impl Rng) -> Sea {
    loop {
        let mut sea = [0; CELLS];
        let done = SHIPS.iter().zip(1..).all(|(length, ship)| {
            let Some(cells) = places(&sea, *length).choose(rng).cloned() else {
                return false;
            };
            cells.into_iter().for_each(|c| sea[c] = ship);
            true
        });
        // Passt das letzte Schiff nicht mehr, beginnt es von vorn.
        if done {
            return sea;
        }
    }
}

impl Ships {
    pub fn new(players: [UserId; 2], rng: &mut impl Rng) -> Self {
        Self {
            players,
            seas: [fleet(rng), fleet(rng)],
            shots: [[false; CELLS]; 2],
            turn: 0,
            last: String::new(),
        }
    }

    fn started(&self) -> bool {
        self.shots.iter().flatten().any(|s| *s)
    }

    /// Hat `by` das ganze Schiff getroffen?
    fn is_sunk(&self, by: usize, ship: u8) -> bool {
        let sea = self.seas[1 - by].iter().zip(&self.shots[by]);
        sea.filter(|(s, _)| **s == ship).all(|(_, hit)| *hit)
    }

    fn winner(&self) -> Option<usize> {
        let all = 1..=SHIPS.len() as u8;
        (0..2).find(|by| all.clone().all(|ship| self.is_sunk(*by, ship)))
    }

    /// Das Meer einer Person mit den Schüssen der anderen.
    fn picture(&self, owner: usize, open: bool) -> String {
        let cells = self.seas[owner].iter().zip(&self.shots[1 - owner]);
        let cells: Vec<_> = cells
            .map(|(ship, shot)| match (*ship > 0, *shot) {
                (true, true) => "💥",
                (false, true) => "⚪",
                (true, false) if open => "🚢",
                _ => "🟦",
            })
            .collect();
        let lines = cells.chunks(WIDTH).map(<[_]>::concat);
        lines.collect::<Vec<_>>().join("\n")
    }

    pub fn press(&mut self, user: UserId, value: usize) -> Step {
        let Some(own) = self.players.iter().position(|p| *p == user) else {
            return stranger();
        };
        if value == FLEET || value == MIX {
            if value == MIX {
                if self.started() {
                    return Step::Tell(say!(
                        "Der erste Schuss ist gefallen, jetzt bleibt alles, wo es ist."
                            | "The first shot has been fired, everything stays where it is."
                    ));
                }
                self.seas[own] = fleet(&mut rand::rng());
            }
            let picture = self.picture(own, true);
            return Step::Tell(say!(
                "🚢 Deine Flotte, nur du siehst sie:\n{picture}"
                    | "🚢 Your fleet, only you can see it:\n{picture}"
            ));
        }
        if own != self.turn {
            return waiting();
        }
        if self.shots[own].get(value) != Some(&false) {
            return Step::Tell(say!(
                "Dorthin hast du schon geschossen." | "You already shot there."
            ));
        }
        self.shots[own][value] = true;
        let ship = self.seas[1 - own][value];
        self.last = match ship {
            0 => {
                self.turn = 1 - own;
                say!("🌊 <@{user}> trifft nur Wasser." | "🌊 <@{user}> only hits water.")
            }
            _ if self.is_sunk(own, ship) => {
                say!("💥 <@{user}> versenkt ein Schiff!" | "💥 <@{user}> sinks a ship!")
            }
            _ => say!(
                "💥 <@{user}> trifft und darf noch einmal."
                    | "💥 <@{user}> hits and may shoot again."
            ),
        };
        match self.winner() {
            Some(_) => Step::Over(vec![user], 40),
            None => Step::Show,
        }
    }

    pub fn show(&self, id: u64, note: &str) -> Response {
        let winner = self.winner();
        let over = winner.is_some();
        let state = match winner {
            Some(w) => say!(
                "🏆 <@{}> gewinnt!{note}" | "🏆 <@{}> wins!{note}",
                self.players[w]
            ),
            None => say!(
                "🎯 <@{}> schießt." | "🎯 It's <@{}>'s shot.",
                self.players[self.turn]
            ),
        };
        let text = say!(
            "🚢 **Schiffe versenken**\n<@{}>\n{}\n<@{}>\n{}\n{}\n{state}"
                | "🚢 **Battleship**\n<@{}>\n{}\n<@{}>\n{}\n{}\n{state}",
            self.players[0],
            self.picture(0, over),
            self.players[1],
            self.picture(1, over),
            self.last
        );
        if over {
            return response(text, false).components(vec![]);
        }
        let target = &self.seas[1 - self.turn];
        let shots = self.shots[self.turn].iter().enumerate();
        let buttons = shots.map(|(i, shot)| {
            let (label, style) = match (shot, target[i] > 0) {
                (true, true) => ("💥", ButtonStyle::Danger),
                (true, false) => ("⚪", ButtonStyle::Secondary),
                _ => ("·", ButtonStyle::Primary),
            };
            button(key(id, i), label, style).disabled(*shot)
        });
        let mut all = rows(buttons.collect());
        let own = say!("Meine Flotte" | "My fleet");
        let mix = say!("Neu aufstellen" | "Rearrange");
        all.push(CreateActionRow::Buttons(vec![
            button(key(id, FLEET), own, ButtonStyle::Success),
            button(key(id, MIX), mix, ButtonStyle::Secondary).disabled(self.started()),
        ]));
        response(text, false).components(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: UserId = UserId::new(1);
    const B: UserId = UserId::new(2);

    #[test]
    fn fleets_are_complete_and_inside() {
        let rng = &mut rand::rng();
        for _ in 0..500 {
            let sea = fleet(rng);
            for (length, ship) in SHIPS.iter().zip(1u8..) {
                let cells: Vec<_> = (0..CELLS).filter(|c| sea[*c] == ship).collect();
                assert_eq!(cells.len(), *length);
                let step = cells[1] - cells[0];
                assert!(
                    step == WIDTH || step == 1 && cells[0] / WIDTH == cells[length - 1] / WIDTH
                );
                assert!(cells.windows(2).all(|w| w[1] - w[0] == step));
            }
        }
    }

    fn game() -> Ships {
        let mut game = Ships::new([A, B], &mut rand::rng());
        let mut sea = [0; CELLS];
        sea[0..3].fill(1);
        sea[5..7].fill(2);
        sea[10..12].fill(3);
        game.seas = [sea; 2];
        game
    }

    #[test]
    fn hits_go_on_and_misses_pass_the_turn() {
        let mut game = game();
        assert!(matches!(game.press(B, 0), Step::Tell(_)));
        assert!(matches!(game.press(UserId::new(3), FLEET), Step::Tell(_)));
        assert!(matches!(game.press(A, 0), Step::Show));
        assert!(matches!(game.press(A, 0), Step::Tell(_)));
        assert!(matches!(game.press(A, usize::MAX), Step::Tell(_)));
        assert_eq!(game.turn, 0);
        assert!(matches!(game.press(A, 19), Step::Show));
        assert_eq!(game.turn, 1);
        // Nach dem ersten Schuss steht die Flotte fest.
        let before = game.seas;
        game.press(B, MIX);
        assert_eq!(game.seas, before);
    }

    #[test]
    fn the_enemy_never_sees_the_ships() {
        let mut game = game();
        let text = |game: &Ships| serde_json::to_value(game.show(1, "")).unwrap().to_string();
        assert!(!text(&game).contains("🟦🚢") && !text(&game).contains("🚢🚢"));
        assert!(matches!(game.press(B, FLEET), Step::Tell(t) if t.contains("🚢🚢🚢")));
        for cell in [0, 1, 2, 5, 6, 10] {
            assert!(matches!(game.press(A, cell), Step::Show));
        }
        assert!(game.is_sunk(0, 1) && !game.is_sunk(0, 3) && game.winner().is_none());
        assert!(matches!(game.press(A, 11), Step::Over(w, _) if w == [A]));
        assert!(text(&game).contains("🚢🚢"));
    }
}
