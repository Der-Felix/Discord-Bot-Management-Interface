//! QR-Code fuer das Einrichten der Zwei-Faktor-Anmeldung.
//!
//! Immer Version 7 mit Fehlerkorrektur L: 45 Kaestchen je Seite, bis zu 154 Bytes.

const SIZE: usize = 45;
pub const MAX: usize = 154;
/// Zwei gleich grosse Bloecke mit je so vielen Daten- und Pruefbytes.
const DATA: usize = 78;
const CHECK: usize = 20;

struct Grid {
    dark: [[bool; SIZE]; SIZE],
    /// Feste Muster, die weder Daten noch Maske bekommen.
    fixed: [[bool; SIZE]; SIZE],
}

/// Zeichnung fuer ein SVG mit `viewBox="0 0 45 45"`, ohne den hellen Rand von vier
/// Kaestchen, den jeder Leser braucht. `None`: Der Text ist zu lang.
pub fn path(text: &str) -> Option<String> {
    let grid = encode(text.as_bytes())?;
    let mut path = String::new();
    for (y, row) in grid.dark.iter().enumerate() {
        let mut x = 0;
        while x < SIZE {
            let run = row[x..].iter().take_while(|dark| **dark).count();
            if run > 0 {
                path += &format!("M{x} {y}h{run}v1h-{run}z");
            }
            x += run.max(1);
        }
    }
    Some(path)
}

fn encode(text: &[u8]) -> Option<Grid> {
    let codewords = codewords(text)?;
    let masked = (0..8).map(|mask| {
        let mut grid = patterns();
        grid.format(mask);
        grid.fill(&codewords, mask);
        grid
    });
    masked.min_by_key(Grid::penalty)
}

/// Daten und Pruefbytes, abwechselnd aus beiden Bloecken.
fn codewords(text: &[u8]) -> Option<Vec<u8>> {
    if text.len() > MAX {
        return None;
    }
    // Vier Bit Modus (Bytes), acht Bit Laenge: Alles liegt um ein halbes Byte versetzt.
    let mut half = vec![4, text.len() as u8 >> 4, text.len() as u8 & 15];
    half.extend(text.iter().flat_map(|b| [b >> 4, b & 15]));
    half.push(0);
    let mut data: Vec<u8> = half.chunks(2).map(|h| h[0] << 4 | h[1]).collect();
    data.extend([0xEC, 0x11].iter().cycle().take(2 * DATA - data.len()));

    let (a, b) = data.split_at(DATA);
    let (check_a, check_b) = (remainder(a), remainder(b));
    let mix =
        |a: &[u8], b: &[u8]| -> Vec<u8> { a.iter().zip(b).flat_map(|(a, b)| [*a, *b]).collect() };
    let mut all = mix(a, b);
    all.extend(mix(&check_a, &check_b));
    Some(all)
}

/// Rechnen im Koerper mit 256 Elementen.
fn multiply(a: u8, b: u8) -> u8 {
    (0..8).rev().fold(0, |z: u8, i| {
        let carry = if z & 0x80 != 0 { 0x1D } else { 0 };
        (z << 1) ^ carry ^ if b >> i & 1 != 0 { a } else { 0 }
    })
}

/// Reed-Solomon-Pruefbytes eines Blocks.
fn remainder(data: &[u8]) -> [u8; CHECK] {
    let mut divisor = [0; CHECK];
    divisor[CHECK - 1] = 1;
    let mut root = 1;
    for _ in 0..CHECK {
        for i in 0..CHECK {
            divisor[i] = multiply(divisor[i], root) ^ divisor.get(i + 1).unwrap_or(&0);
        }
        root = multiply(root, 2);
    }
    let mut rest = [0; CHECK];
    for byte in data {
        let factor = byte ^ rest[0];
        rest.rotate_left(1);
        rest[CHECK - 1] = 0;
        for (r, d) in rest.iter_mut().zip(divisor) {
            *r ^= multiply(d, factor);
        }
    }
    rest
}

/// Alles, was in jedem Code dieser Groesse gleich ist.
fn patterns() -> Grid {
    let mut grid = Grid {
        dark: [[false; SIZE]; SIZE],
        fixed: [[false; SIZE]; SIZE],
    };
    for i in 0..SIZE {
        grid.set(6, i, i % 2 == 0);
        grid.set(i, 6, i % 2 == 0);
    }
    let last = SIZE as i32 - 4;
    for (x, y) in [(3, 3), (last, 3), (3, last)] {
        grid.square(x, y, 4, |ring| ring != 2 && ring != 4);
    }
    for x in [6, 22, 38] {
        for y in [6, 22, 38] {
            if !matches!((x, y), (6, 6) | (6, 38) | (38, 6)) {
                grid.square(x, y, 2, |ring| ring != 1);
            }
        }
    }
    let version = with_check(7, 12, 0x1F25);
    for i in 0..18 {
        let (a, b) = (SIZE - 11 + i % 3, i / 3);
        grid.set(a, b, version >> i & 1 != 0);
        grid.set(b, a, version >> i & 1 != 0);
    }
    grid
}

/// Haengt `count` Pruefbits an.
fn with_check(value: u32, count: u32, divisor: u32) -> u32 {
    let rest = (0..count).fold(value, |rest, _| {
        (rest << 1) ^ ((rest >> (count - 1) & 1) * divisor)
    });
    (value << count) | (rest & ((1 << count) - 1))
}

impl Grid {
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y][x] = dark;
        self.fixed[y][x] = true;
    }

    /// Ringe um einen Mittelpunkt. Was ueber den Rand ragt, faellt weg.
    fn square(&mut self, x: i32, y: i32, size: i32, dark: impl Fn(i32) -> bool) {
        for dy in -size..=size {
            for dx in -size..=size {
                let inside = 0..SIZE as i32;
                if inside.contains(&(x + dx)) && inside.contains(&(y + dy)) {
                    let ring = dx.abs().max(dy.abs());
                    self.set((x + dx) as usize, (y + dy) as usize, dark(ring));
                }
            }
        }
    }

    /// Fehlerkorrektur und Maske, zweimal an festen Stellen.
    fn format(&mut self, mask: u32) {
        let bits = with_check(1 << 3 | mask, 10, 0x537) ^ 0x5412;
        for i in 0..15 {
            let bit = bits >> i & 1 != 0;
            let (x, y) = match i {
                0..=5 => (8, i),
                6 | 7 => (8, i + 1),
                8 => (7, 8),
                _ => (14 - i, 8),
            };
            self.set(x, y, bit);
            match i {
                0..=7 => self.set(SIZE - 1 - i, 8, bit),
                _ => self.set(8, SIZE - 15 + i, bit),
            }
        }
        self.set(8, SIZE - 8, true);
    }

    fn fill(&mut self, codewords: &[u8], mask: u32) {
        let mut bits = codewords
            .iter()
            .flat_map(|byte| (0..8).rev().map(move |i| byte >> i & 1 != 0));
        for (x, y) in way() {
            if !self.fixed[y][x] {
                self.dark[y][x] = bits.next().unwrap_or(false) ^ is_masked(mask, x, y);
            }
        }
    }

    /// Je kleiner, desto leichter lesbar: lange Streifen und einfarbige Flaechen stoeren.
    fn penalty(&self) -> usize {
        let line = |cell: &dyn Fn(usize) -> bool| {
            let (mut run, mut sum) = (1, 0);
            for i in 1..=SIZE {
                if i < SIZE && cell(i) == cell(i - 1) {
                    run += 1;
                    continue;
                }
                sum += if run >= 5 { run - 2 } else { 0 };
                run = 1;
            }
            sum
        };
        let lines = (0..SIZE).map(|i| line(&|k| self.dark[i][k]) + line(&|k| self.dark[k][i]));
        let blocks = (1..SIZE).flat_map(|y| (1..SIZE).map(move |x| (x, y)));
        let same = |&(x, y): &(usize, usize)| {
            let d = &self.dark;
            d[y][x] == d[y - 1][x] && d[y][x] == d[y][x - 1] && d[y][x] == d[y - 1][x - 1]
        };
        lines.sum::<usize>() + 3 * blocks.filter(same).count()
    }
}

/// In zwei Spalten breiten Streifen von rechts nach links, abwechselnd hoch und runter.
fn way() -> impl Iterator<Item = (usize, usize)> {
    let strips = (0..SIZE / 2).map(|i| {
        let right = SIZE - 1 - 2 * i;
        // Die senkrechte Taktlinie steht dazwischen und zaehlt nicht mit.
        (i, if right <= 6 { right - 1 } else { right })
    });
    strips.flat_map(|(i, right)| {
        (0..SIZE).flat_map(move |step| {
            let y = if i % 2 == 0 { SIZE - 1 - step } else { step };
            [(right, y), (right - 1, y)]
        })
    })
}

fn is_masked(mask: u32, x: usize, y: usize) -> bool {
    0 == match mask {
        0 => (x + y) % 2,
        1 => y % 2,
        2 => x % 3,
        3 => (x + y) % 3,
        4 => (x / 3 + y / 2) % 2,
        5 => x * y % 2 + x * y % 3,
        6 => (x * y % 2 + x * y % 3) % 2,
        _ => ((x + y) % 2 + x * y % 3) % 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Liest wie ein Handy: Maske aus dem Code selbst, dann Daten und Pruefbytes.
    fn read(grid: &Grid) -> Vec<u8> {
        let spots = (0..6).map(|y| (8, y)).chain([(8, 7), (8, 8), (7, 8)]);
        let spots = spots.chain((0..6).rev().map(|x| (x, 8)));
        let format = spots
            .enumerate()
            .fold(0, |sum, (i, (x, y))| sum | (grid.dark[y][x] as u32) << i);
        // Tabelle aus der Norm fuer Fehlerkorrektur L.
        let known = [
            0x77C4, 0x72F3, 0x7DAA, 0x789D, 0x662F, 0x6318, 0x6C41, 0x6976,
        ];
        let mask = known.iter().position(|k| *k == format).expect("Format") as u32;
        let free = way().filter(|(x, y)| !grid.fixed[*y][*x]);
        let bits: Vec<_> = free
            .map(|(x, y)| grid.dark[y][x] ^ is_masked(mask, x, y))
            .collect();
        assert_eq!(bits.len(), 196 * 8);
        let bytes: Vec<u8> = bits
            .chunks(8)
            .map(|b| b.iter().fold(0, |sum, bit| sum << 1 | *bit as u8))
            .collect();
        let mut data = vec![];
        for block in 0..2 {
            let all: Vec<u8> = bytes.iter().skip(block).step_by(2).copied().collect();
            // Jede Nullstelle des Generators muss auch eine des Blocks sein.
            let mut root = 1;
            for _ in 0..CHECK {
                let sum = all.iter().fold(0, |sum, b| multiply(sum, root) ^ b);
                assert_eq!(sum, 0, "Prüfbytes");
                root = multiply(root, 2);
            }
            data.extend_from_slice(&all[..DATA]);
        }
        let half: Vec<u8> = data.iter().flat_map(|b| [b >> 4, b & 15]).collect();
        assert_eq!(half[0], 4);
        let length = (half[1] << 4 | half[2]) as usize;
        let text = half[3..].chunks(2).take(length);
        text.map(|h| h[0] << 4 | h[1]).collect()
    }

    #[test]
    fn codes_can_be_read_back() {
        for text in ["", "otpauth://totp/Test?secret=ABC", &"ä§x".repeat(30)] {
            let text = &text.as_bytes()[..text.len().min(MAX)];
            assert_eq!(read(&encode(text).unwrap()), text);
        }
        assert!(path(&"x".repeat(MAX)).is_some());
        assert!(path(&"x".repeat(MAX + 1)).is_none());
    }

    #[test]
    fn matches_the_values_of_the_standard() {
        assert_eq!(with_check(7, 12, 0x1F25), 0x07C94);
        assert_eq!(multiply(0x80, 2), 0x1D);
        assert_eq!(multiply(0x53, 0xCA), multiply(0xCA, 0x53));
        let grid = patterns();
        assert_eq!(
            grid.fixed.iter().flatten().filter(|f| **f).count(),
            45 * 45 - 196 * 8 - 31
        );
        assert!(grid.dark[0][..7].iter().all(|d| *d) && !grid.dark[0][7]);
        assert!(grid.dark[22][22] && !grid.dark[21][22] && grid.dark[20][22]);
    }
}
