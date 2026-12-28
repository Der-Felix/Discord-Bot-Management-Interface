//! Kleine Spiele per Schaltfläche, Quiz, Zählkanal und Memes.

mod mines;
mod pairs;
mod party;
mod race;
mod rival;
mod ships;
mod slide;
mod wordle;

use crate::discord::{is_german, speak_in, spoken, tr};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Display,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use rand::{seq::SliceRandom, Rng};
use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context, CreateActionRow,
    CreateCommand, CreateEmbed, CreateEmbedFooter, CreateInputText, CreateInteractionResponse,
    CreateModal, EditInteractionResponse, GuildId, Http, InputTextStyle, Message, ModalInteraction,
    Permissions, ReactionType, UserId,
};

use super::{
    describe,
    economy::reward,
    finish, int_arg,
    kit::{
        self, allowed, button, channel, channel_arg, choices, embed, make_room, now, number, plain,
        ranking, response, rows, text, user, user_arg, Guilds, Response,
    },
    net,
    privacy::Personal,
    reply,
    settings::Places,
    slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::{lock, Bot};

/// So lange nach dem letzten Zug bleibt ein Spiel offen.
const MAX_AGE: Duration = Duration::from_secs(3600);
const MAX_GAMES: usize = 500;
/// So viele Mitglieder merkt sich ein einzelnes Spiel höchstens.
const CROWD: usize = 1000;
/// So viele Mitglieder je Server haben eine Statistik. Danach fällt heraus, wer am
/// längsten nicht gespielt hat.
const MAX_PLAYERS: usize = 20_000;
/// Mehr Spielgeld gibt es am Tag nicht, sonst lohnt sich nur noch das Klicken.
const DAILY_COINS: u64 = 500;
const DAY: u64 = 86_400;
const TRIES: usize = 7;
const COLUMNS: usize = 7;
const LINES: usize = 6;
const HANDS: [(&str, &str); 3] = [("🪨 Stein", "0"), ("📄 Papier", "1"), ("✂️ Schere", "2")];
const ANSWERS: [&str; 12] = [
    "Ja, auf jeden Fall.",
    "Alles spricht dafür.",
    "Sehr wahrscheinlich.",
    "Darauf kannst du wetten.",
    "Vielleicht.",
    "Frag später noch einmal.",
    "Das bleibt besser ein Geheimnis.",
    "Die Sterne schweigen.",
    "Eher nicht.",
    "Verlass dich nicht darauf.",
    "Meine Quellen sagen nein.",
    "Auf keinen Fall.",
];

/// Namen der Spiele in der Statistik. Links stehen die gespeicherten Kennungen.
const TITLES: [(&str, &str); 14] = [
    ("tictactoe", "Tic-Tac-Toe"),
    ("connect4", "Vier gewinnt"),
    ("rps", "Stein, Papier, Schere"),
    ("hangman", "Wort raten"),
    ("number", "Zahl raten"),
    ("quiz", "Quiz"),
    ("memory", "Memory"),
    ("minesweeper", "Minesweeper"),
    ("2048", "2048"),
    ("wordle", "Wortraten"),
    ("battleship", "Schiffe versenken"),
    ("reaction", "Wer klickt zuerst"),
    ("math", "Kopfrechnen"),
    ("emoji", "Emoji-Rätsel"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Score {
    played: u32,
    won: u32,
}

/// Was ein Mitglied bei den Spielen erreicht hat.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Record {
    games: BTreeMap<String, Score>,
    /// Letzter Tag mit einem Spiel, in Tagen seit 1970, und das Spielgeld an diesem Tag.
    day: u64,
    coins: u64,
}

impl Record {
    fn total(&self) -> Score {
        self.games.values().fold(Score::default(), |a, b| Score {
            played: a.played.saturating_add(b.played),
            won: a.won.saturating_add(b.won),
        })
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    count_channel: Option<ChannelId>,
    count: u64,
    counted_by: Option<UserId>,
    record: u64,
    /// Richtige Antworten im Quiz.
    quiz: HashMap<UserId, u64>,
    scores: HashMap<UserId, Record>,
}

pub type Data = Guilds<Games>;

impl Personal for Games {
    fn about(&self, user: UserId) -> Vec<String> {
        let mut all = vec![];
        if let Some(n) = self.quiz.get(&user) {
            all.push(say!(
                "Richtige Antworten im Quiz: {n}" | "Correct quiz answers: {n}"
            ));
        }
        if let Some(own) = self.scores.get(&user) {
            let Score { played, won } = own.total();
            all.push(say!(
                "Minispiele: {played} gespielt, {won} gewonnen"
                    | "Mini games: {played} played, {won} won"
            ));
        }
        if self.counted_by == Some(user) {
            all.push(say!(
                "Hat im Zählkanal zuletzt gezählt"
                    | "Was the last to count in the counting channel"
            ));
        }
        all
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.quiz.remove(&user);
        self.scores.remove(&user);
        self.counted_by = self.counted_by.filter(|by| *by != user);
    }

    fn people(&self) -> Vec<UserId> {
        let all = self.quiz.keys().chain(self.scores.keys());
        all.copied().chain(self.counted_by).collect()
    }
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    channel: Option<ChannelId>,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let channel = store.games.with(guild, |g| g.count_channel);
    Form { channel }
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    places.channel(form.channel)?;
    store.games.with(guild, |g| g.count_in(form.channel));
    Ok(())
}

enum Game {
    /// Reihum setzen: Spieler 1 und 2, dran ist `turn` (1 oder 2).
    Board {
        players: [UserId; 2],
        cells: Vec<u8>,
        turn: u8,
        four: bool,
        /// Spieler 2 ist der Bot selbst.
        bot: bool,
    },
    Hangman {
        word: Vec<char>,
        guessed: Vec<char>,
    },
    Number {
        secret: i64,
        max: i64,
        tries: u32,
        hint: String,
    },
    Quiz {
        question: &'static str,
        answers: Vec<&'static str>,
        right: usize,
        tried: HashSet<UserId>,
        solved: Option<UserId>,
    },
    Hands {
        players: [UserId; 2],
        picked: [Option<usize>; 2],
    },
    Pairs(pairs::Pairs),
    Mines(mines::Mines),
    Slide(slide::Slide),
    Wordle(wordle::Wordle),
    Ships(ships::Ships),
    Click(race::Click),
    Sums(race::Sums),
    Riddle(party::Riddle),
    Dare(party::Dare),
    Rather(party::Rather),
}

/// Was ein Zug bewirkt.
enum Step {
    /// Nur der Person sagen, das Spiel bleibt, wie es ist.
    Tell(String),
    /// Wie `Tell`, zählt aber als mitgespielt.
    Missed(String),
    /// Die Nachricht neu zeichnen.
    Show,
    /// Das Spiel ist aus. Wer gewonnen hat, bekommt so viel Spielgeld.
    Over(Vec<UserId>, u64),
}

fn stranger() -> Step {
    Step::Tell(tr("Du spielst hier nicht mit.").into())
}

fn waiting() -> Step {
    Step::Tell(tr("Du bist noch nicht dran.").into())
}

/// Kennung einer Schaltfläche.
fn key(id: u64, value: impl Display) -> String {
    format!("game:{id}:{value}")
}

struct Round {
    /// Letzter Zug.
    at: Instant,
    game: Game,
    /// Wer schon mitgemacht hat, für die Statistik.
    who: HashSet<UserId>,
}

/// Laufende Spiele, eine Stunde nach dem letzten Zug vergessen.
#[derive(Default)]
pub struct Rounds(Mutex<(u64, Running)>);

type Running = HashMap<u64, Round>;

impl Rounds {
    fn add(&self, game: Game) -> u64 {
        let mut all = lock(&self.0);
        all.1.retain(|_, r| r.at.elapsed() < MAX_AGE);
        if all.1.len() >= MAX_GAMES {
            let oldest = all.1.iter().min_by_key(|(_, r)| r.at).map(|(id, _)| *id);
            if let Some(old) = oldest {
                all.1.remove(&old);
            }
        }
        all.0 += 1;
        let id = all.0;
        let round = Round {
            at: Instant::now(),
            game,
            who: HashSet::new(),
        };
        all.1.insert(id, round);
        id
    }
}

pub fn definitions() -> Vec<CreateCommand> {
    let levels = [("Leicht", "easy"), ("Mittel", "medium"), ("Schwer", "hard")];
    let goals = ["256", "512", "1024", "2048"].map(|n| (n, n));
    vec![
        slash("game", "Kleine Spiele")
            .add_option(
                subcommand("tictactoe", "Drei in einer Reihe")
                    .add_sub_option(user("Leer lassen: gegen den Bot").required(false)),
            )
            .add_option(
                subcommand("connect4", "Vier gewinnt")
                    .add_sub_option(user("Leer lassen: gegen den Bot").required(false)),
            )
            .add_option(
                subcommand("rps", "Stein, Papier, Schere")
                    .add_sub_option(user("Leer lassen: gegen den Bot").required(false)),
            )
            .add_option(subcommand("hangman", "Errät gemeinsam ein Wort"))
            .add_option(subcommand("number", "Errät eine Zahl").add_sub_option(
                number("bis", "Größte Zahl, Standard: 100", 10, 1_000_000).required(false),
            ))
            .add_option(subcommand("quiz", "Stellt eine Wissensfrage"))
            .add_option(subcommand("quiztop", "Zeigt die Besten im Quiz"))
            .add_option(
                subcommand("dice", "Würfelt")
                    .add_sub_option(number("seiten", "Standard: 6", 2, 1000).required(false))
                    .add_sub_option(number("anzahl", "Standard: 1", 1, 20).required(false)),
            )
            .add_option(
                subcommand("8ball", "Beantwortet jede Frage").add_sub_option(text(
                    "frage",
                    "Was willst du wissen?",
                    200,
                )),
            )
            .add_option(
                subcommand("memory", "Findet gleiche Bilder")
                    .add_sub_option(user("Leer lassen: allein spielen").required(false)),
            )
            .add_option(
                subcommand("minesweeper", "Räumt ein Feld, ohne eine Mine zu treffen")
                    .add_sub_option(number("minen", "Standard: 4", 2, mines::MOST).required(false)),
            )
            .add_option(
                subcommand("2048", "Schiebt gleiche Zahlen zusammen").add_sub_option(
                    choices(text("ziel", "Welche Zahl, Standard: 512", 4), &goals).required(false),
                ),
            )
            .add_option(subcommand(
                "wordle",
                "Errät ein Wort mit fünf Buchstaben in sechs Versuchen",
            ))
            .add_option(
                subcommand("battleship", "Schiffe versenken").add_sub_option(user("Gegen wen")),
            )
            .add_option(subcommand("reaction", "Wer klickt zuerst?"))
            .add_option(
                subcommand("math", "Kopfrechnen um die Wette").add_sub_option(
                    choices(text("stufe", "Wie schwer, Standard: Mittel", 10), &levels)
                        .required(false),
                ),
            )
            .add_option(subcommand("emoji", "Errät, was die Emojis bedeuten"))
            .add_option(subcommand("truth", "Wahrheit oder Pflicht"))
            .add_option(subcommand("rather", "Würdest du eher …? Alle stimmen ab"))
            .add_option(
                subcommand("stats", "Zeigt Siege und die Rangliste")
                    .add_sub_option(user("Standard: du selbst").required(false)),
            ),
        slash("counting", "Zählkanal: gemeinsam immer eins weiter")
            .default_member_permissions(Permissions::MANAGE_GUILD)
            .add_option(channel("Leer lassen zum Abschalten").required(false)),
        slash("meme", "Zeigt ein zufälliges Meme").add_option(
            choices(
                text("thema", "Woher es kommt", 20),
                &[
                    ("Gemischt", "memes"),
                    ("Deutsch", "ich_iel"),
                    ("Tiere", "aww"),
                    ("Programmieren", "ProgrammerHumor"),
                ],
            )
            .required(false),
        ),
    ]
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    match cmd.data.name.as_str() {
        "meme" => return meme(ctx, cmd).await,
        "counting" => {
            if !allowed(cmd, Permissions::MANAGE_GUILD) {
                return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
            }
            let target = channel_arg(&cmd.data.options(), "kanal").map(|c| c.id);
            bot.store().games.with(guild, |g| g.count_in(target));
            let text = match target {
                Some(c) => say!("In <#{c}> wird jetzt gezählt. Beginnt mit 1. Niemand darf zweimal hintereinander." | "Counting starts now in <#{c}>. Begin with 1. Nobody may count twice in a row."),
                None => tr("Der Zählkanal ist abgeschaltet.").into(),
            };
            return reply(ctx, cmd, text, true).await;
        }
        _ => {}
    }
    let (sub, options) = sub_args(cmd.data.options());
    let own = cmd.user.id;
    let other = user_arg(&options, "mitglied");
    // Gegen den Bot spielt, wer niemanden oder den Bot selbst auswählt.
    let me = ctx.cache.current_user().id;
    let may_be_bot = matches!(sub, "tictactoe" | "connect4" | "rps");
    let rival = other.map(|u| u.id).filter(|id| *id != me);
    let game = match sub {
        "dice" => {
            let sides = int_arg(&options, "seiten").unwrap_or(6);
            let count = int_arg(&options, "anzahl").unwrap_or(1);
            let all: Vec<i64> = {
                let mut rng = rand::rng();
                (0..count).map(|_| rng.random_range(1..=sides)).collect()
            };
            let sum: i64 = all.iter().sum();
            let shown = all
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(" + ");
            let text = if count > 1 {
                format!("🎲 {shown} = **{sum}**")
            } else {
                format!("🎲 **{sum}**")
            };
            return reply(ctx, cmd, text, false).await;
        }
        "8ball" => {
            let answer = tr(ANSWERS[rand::rng().random_range(0..ANSWERS.len())]);
            let question = plain(str_arg(&options, "frage"), 200);
            return reply(ctx, cmd, format!("> {question}\n🎱 {answer}"), false).await;
        }
        "quiztop" => {
            let all = bot.store().games.get(guild).quiz.into_iter().collect();
            return kit::show(
                ctx,
                cmd,
                embed(tr("🧠 Quiz"), ranking(all, tr("richtig"))),
                false,
            )
            .await;
        }
        "stats" => {
            let who = other.map_or(own, |u| u.id);
            let shown = bot.store().games.read(guild, |g| g.statistics(who));
            return kit::show(ctx, cmd, shown, false).await;
        }
        "tictactoe" | "connect4" | "rps" | "memory" | "battleship"
            if other.is_some_and(|u| u.bot && !(may_be_bot && u.id == me) || u.id == own) =>
        {
            return reply(ctx, cmd, tr("Wähle ein anderes Mitglied."), true).await;
        }
        "rps" => Game::Hands {
            players: [own, rival.unwrap_or(me)],
            picked: [
                None,
                rival.is_none().then(|| rand::rng().random_range(0..3)),
            ],
        },
        "hangman" | "number" | "quiz" => alone(sub, int_arg(&options, "bis").unwrap_or(100)),
        "memory" => Game::Pairs(pairs::Pairs::new(own, rival, &mut rand::rng())),
        "minesweeper" => {
            let count = int_arg(&options, "minen").and_then(|n| n.try_into().ok());
            Game::Mines(mines::Mines::new(own, count.unwrap_or(4)))
        }
        "2048" => {
            let goal = str_arg(&options, "ziel").parse().unwrap_or(512);
            Game::Slide(slide::Slide::new(own, goal))
        }
        "wordle" => Game::Wordle(wordle::Wordle::new(own, &mut rand::rng())),
        "battleship" => match rival {
            Some(rival) => Game::Ships(ships::Ships::new([own, rival], &mut rand::rng())),
            None => return reply(ctx, cmd, tr("Wähle ein anderes Mitglied."), true).await,
        },
        "reaction" => Game::Click(race::Click::default()),
        "math" => Game::Sums(race::Sums::new(
            own,
            match str_arg(&options, "stufe") {
                "easy" => race::Level::Easy,
                "hard" => race::Level::Hard,
                _ => race::Level::Medium,
            },
        )),
        "emoji" => Game::Riddle(party::Riddle::new(own, &mut rand::rng())),
        "truth" => Game::Dare(party::Dare::default()),
        "rather" => Game::Rather(party::Rather::new(own)),
        "tictactoe" | "connect4" => {
            let four = sub == "connect4";
            Game::Board {
                players: [own, rival.unwrap_or(me)],
                cells: vec![0; if four { COLUMNS * LINES } else { 9 }],
                turn: 1,
                four,
                bot: rival.is_none(),
            }
        }
        _ => return reply(ctx, cmd, tr("Unbekannter Befehl."), true).await,
    };
    let store = bot.store();
    let (id, message) = open(&store, game);
    let message = CreateInteractionResponse::Message(message);
    cmd.create_response(ctx, message).await?;
    if sub == "reaction" {
        let green = turn_green(ctx.clone(), cmd.clone(), store, id);
        tokio::spawn(speak_in(spoken(), green));
    }
    Ok(())
}

/// Spiele, bei denen alle in einem Kanal zusammen raten.
fn alone(name: &str, max: i64) -> Game {
    match name {
        "hangman" => Game::Hangman {
            word: word().chars().collect(),
            guessed: vec![],
        },
        "number" => Game::Number {
            secret: rand::rng().random_range(1..=max.max(1)),
            max,
            tries: 0,
            hint: String::new(),
        },
        _ => question(),
    }
}

fn open(store: &Store, game: Game) -> (u64, Response) {
    let id = store.rounds.add(game);
    let message = lock(&store.rounds.0)
        .1
        .get(&id)
        .map(|r| r.game.show(id, ""));
    let message = message.unwrap_or_else(|| response(tr("Bitte noch einmal."), true));
    (id, message)
}

/// Macht den Knopf von „Wer klickt zuerst?“ nach einer zufälligen Pause grün.
async fn turn_green(ctx: Context, cmd: CommandInteraction, store: Arc<Store>, id: u64) {
    let pause = race::Click::wait(&mut rand::rng());
    tokio::time::sleep(pause).await;
    let parts = match lock(&store.rounds.0).1.get_mut(&id).map(|r| &mut r.game) {
        Some(Game::Click(click)) => {
            click.start();
            click.parts(id, "")
        }
        _ => return,
    };
    let edit = EditInteractionResponse::new()
        .content(parts.0)
        .components(parts.1);
    crate::journal::tell(
        "games",
        "Wer klickt zuerst, Knopf freigeben",
        cmd.edit_response(&ctx, edit).await,
    );
}

/// Beginnt eine gemeinsame Runde in einem Kanal, ohne dass jemand einen Befehl schreibt.
pub async fn start(
    http: &Http,
    store: &Store,
    channel: ChannelId,
    name: &str,
    max: i64,
) -> Result<(), String> {
    let (_, message) = open(store, alone(name, max));
    // Antwort auf einen Befehl und Nachricht haben bei Discord dieselben Felder.
    let sent = http.send_message(channel, vec![], &message).await;
    sent.map(drop).map_err(|e| describe(&e))
}

fn word() -> &'static str {
    let all = match is_german() {
        true => include_str!("words.txt"),
        false => include_str!("words_en.txt"),
    };
    let all: Vec<_> = all.lines().collect();
    all[rand::rng().random_range(0..all.len())]
}

fn question() -> Game {
    let all = match is_german() {
        true => include_str!("quiz.txt"),
        false => include_str!("quiz_en.txt"),
    };
    let all: Vec<_> = all.lines().collect();
    let mut rng = rand::rng();
    let mut parts = all[rng.random_range(0..all.len())].split('|');
    let question = parts.next().unwrap_or_default();
    let mut answers: Vec<_> = parts.collect();
    let right = answers[0];
    answers.shuffle(&mut rng);
    Game::Quiz {
        question,
        right: answers.iter().position(|a| *a == right).unwrap_or(0),
        answers,
        tried: HashSet::new(),
        solved: None,
    }
}

/// 0 = offen, 1 oder 2 = gewonnen, 3 = unentschieden.
fn winner(cells: &[u8], width: usize, need: usize) -> u8 {
    let height = cells.len() / width;
    let at = |x: isize, y: isize| {
        let inside = x >= 0 && y >= 0 && x < width as isize && y < height as isize;
        if inside {
            cells[y as usize * width + x as usize]
        } else {
            0
        }
    };
    for y in 0..height as isize {
        for x in 0..width as isize {
            let who = at(x, y);
            if who == 0 {
                continue;
            }
            for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                if (1..need as isize).all(|i| at(x + i * dx, y + i * dy) == who) {
                    return who;
                }
            }
        }
    }
    if cells.contains(&0) {
        0
    } else {
        3
    }
}

/// Unterste freie Stelle einer Spalte.
fn drop_into(cells: &[u8], column: usize) -> Option<usize> {
    (0..LINES)
        .rev()
        .map(|y| y * COLUMNS + column)
        .find(|i| cells.get(*i) == Some(&0))
}

/// Gewinnt `a` gegen `b`? `None` = unentschieden.
fn beats(a: usize, b: usize) -> Option<bool> {
    (a != b).then_some((a + 3 - b) % 3 == 1)
}

impl Game {
    fn over(&self) -> bool {
        match self {
            Self::Board { cells, four, .. } => {
                let (width, need) = if *four { (COLUMNS, 4) } else { (3, 3) };
                winner(cells, width, need) > 0
            }
            Self::Hangman { word, guessed } => {
                word.iter().all(|c| guessed.contains(c)) || misses(word, guessed) >= TRIES
            }
            Self::Number { secret, hint, .. } => *hint == secret.to_string(),
            Self::Quiz { solved, .. } => solved.is_some(),
            Self::Hands { picked, .. } => picked.iter().all(Option::is_some),
            // Die übrigen wissen das selbst.
            _ => false,
        }
    }

    /// `note` steht hinter dem Ergebnis, etwa die Belohnung.
    fn show(&self, id: u64, note: &str) -> Response {
        let key = |value: &str| key(id, value);
        let over = self.over();
        match self {
            Self::Board {
                players,
                cells,
                turn,
                four,
                ..
            } => {
                let (width, need) = if *four { (COLUMNS, 4) } else { (3, 3) };
                let marks = if *four {
                    ["🔴", "🟡"]
                } else {
                    ["❌", "⭕"]
                };
                let head = match winner(cells, width, need) {
                    0 => {
                        let i = usize::from(*turn) - 1;
                        say!(
                            "{} <@{}> ist dran." | "{} It's <@{}>'s turn.",
                            marks[i],
                            players[i]
                        )
                    }
                    3 => tr("Unentschieden!").into(),
                    w => {
                        let i = usize::from(w) - 1;
                        say!(
                            "🏆 {} <@{}> gewinnt!{note}" | "🏆 {} <@{}> wins!{note}",
                            marks[i],
                            players[i]
                        )
                    }
                };
                let title = say!(
                    "<@{}> gegen <@{}>\n{head}" | "<@{}> against <@{}>\n{head}",
                    players[0],
                    players[1]
                );
                if *four {
                    let lines = cells.chunks(COLUMNS).map(|l| {
                        l.iter()
                            .map(|c| ["⚫", "🔴", "🟡"][usize::from(*c)])
                            .collect::<String>()
                    });
                    let field = lines.collect::<Vec<_>>().join("\n");
                    let buttons = (0..COLUMNS).map(|c| {
                        button(
                            key(&c.to_string()),
                            (c + 1).to_string(),
                            ButtonStyle::Primary,
                        )
                        .disabled(over || drop_into(cells, c).is_none())
                    });
                    let message = response(format!("{title}\n{field}\n1️⃣2️⃣3️⃣4️⃣5️⃣6️⃣7️⃣"), false);
                    return message.components(rows(buttons.collect()));
                }
                let buttons = cells.iter().enumerate().map(|(i, c)| {
                    let (label, style) = match c {
                        1 => ("✕", ButtonStyle::Danger),
                        2 => ("◯", ButtonStyle::Success),
                        _ => ("·", ButtonStyle::Secondary),
                    };
                    button(key(&i.to_string()), label, style).disabled(over || *c > 0)
                });
                let buttons: Vec<_> = buttons.collect();
                let rows = buttons
                    .chunks(3)
                    .map(|r| CreateActionRow::Buttons(r.to_vec()));
                response(title, false).components(rows.collect())
            }
            Self::Hangman { word, guessed } => {
                let won = word.iter().all(|c| guessed.contains(c));
                let shown = word.iter().map(|c| match guessed.contains(c) || over {
                    true => c.to_string(),
                    false => "_".into(),
                });
                let left = TRIES.saturating_sub(misses(word, guessed));
                let used = guessed
                    .iter()
                    .map(char::to_string)
                    .collect::<Vec<_>>()
                    .join(" ");
                let end = match () {
                    _ if won => format!("{}{note}", tr("\n🏆 Erraten!")),
                    _ if over => tr("\n💀 Keine Versuche mehr.").into(),
                    _ => String::new(),
                };
                let body = say!(
                    "```\n{}\n```\nVersuche: {}\nGeraten: {used}{end}"
                        | "```\n{}\n```\nAttempts: {}\nGuessed: {used}{end}",
                    shown.collect::<Vec<_>>().join(" "),
                    "❤️".repeat(left),
                );
                let guess = button(key("ask"), tr("Raten"), ButtonStyle::Primary).disabled(over);
                response("", false)
                    .embed(embed(tr("🔤 Wort raten"), body))
                    .components(rows(vec![guess]))
            }
            Self::Number {
                max, tries, hint, ..
            } => {
                let state = match () {
                    _ if over => say!(
                        "🏆 Richtig, es war **{hint}**! Versuche: {tries}{note}"
                            | "🏆 Correct, it was **{hint}**! Attempts: {tries}{note}"
                    ),
                    _ if hint.is_empty() => tr("Noch kein Versuch.").into(),
                    _ => say!("{hint}\nVersuche: {tries}" | "{hint}\nAttempts: {tries}"),
                };
                let body = say!(
                    "Ich denke an eine Zahl von 1 bis {max}.\n{state}"
                        | "I'm thinking of a number from 1 to {max}.\n{state}"
                );
                let guess = button(key("ask"), tr("Raten"), ButtonStyle::Primary).disabled(over);
                response("", false)
                    .embed(embed(tr("🔢 Zahl raten"), body))
                    .components(rows(vec![guess]))
            }
            Self::Quiz {
                question,
                answers,
                right,
                solved: Some(user),
                ..
            } => {
                let body = say!(
                    "**{question}**\n✅ {}\n<@{user}> wusste es!{note}"
                        | "**{question}**\n✅ {}\n<@{user}> knew it!{note}",
                    answers.get(*right).copied().unwrap_or_default()
                );
                response("", false)
                    .embed(embed(tr("🧠 Quiz"), body))
                    .components(vec![])
            }
            Self::Quiz {
                question, answers, ..
            } => {
                let buttons = answers.iter().enumerate();
                let buttons =
                    buttons.map(|(i, a)| button(key(&i.to_string()), *a, ButtonStyle::Secondary));
                let body = say!(
                    "**{question}**\nJede Person hat einen Versuch."
                        | "**{question}**\nEveryone has one attempt."
                );
                response("", false)
                    .embed(embed(tr("🧠 Quiz"), body))
                    .components(rows(buttons.collect()))
            }
            Self::Hands { players, picked } => {
                let title = say!(
                    "<@{}> gegen <@{}>" | "<@{}> against <@{}>",
                    players[0],
                    players[1]
                );
                let state = match (picked[0], picked[1]) {
                    (Some(a), Some(b)) => {
                        let result = match beats(a, b) {
                            None => tr("Unentschieden!").into(),
                            Some(first) => {
                                say!(
                                    "🏆 <@{}> gewinnt!" | "🏆 <@{}> wins!",
                                    players[usize::from(!first)]
                                )
                            }
                        };
                        say!(
                            "{} gegen {}\n{result}" | "{} against {}\n{result}",
                            HANDS[a].0,
                            HANDS[b].0
                        )
                    }
                    _ => tr("Wählt geheim aus.").into(),
                };
                let buttons = HANDS.iter().map(|(label, value)| {
                    button(key(value), *label, ButtonStyle::Primary).disabled(over)
                });
                response(format!("{title}\n{state}"), false).components(rows(buttons.collect()))
            }
            Self::Pairs(game) => game.show(id, note),
            Self::Mines(game) => game.show(id, note),
            Self::Slide(game) => game.show(id, note),
            Self::Wordle(game) => game.show(id, note),
            Self::Ships(game) => game.show(id, note),
            Self::Click(game) => game.show(id, note),
            Self::Sums(game) => game.show(id, note),
            Self::Riddle(game) => game.show(id, note),
            Self::Dare(game) => game.show(id),
            Self::Rather(game) => game.show(id),
        }
    }
}

fn misses(word: &[char], guessed: &[char]) -> usize {
    guessed.iter().filter(|c| !word.contains(c)).count()
}

const GONE: &str = "Dieses Spiel ist vorbei. Starte mit `/game` ein neues.";

/// Antwort auf einen Klick: Nachricht ersetzen oder nur flüstern.
enum Move {
    Show(Box<Response>),
    Tell(String),
}

impl Game {
    fn press(&mut self, user: UserId, value: usize) -> Step {
        match self {
            Game::Board {
                players,
                cells,
                turn,
                four,
                bot,
            } => {
                let own = usize::from(*turn) - 1;
                if !players.contains(&user) {
                    return stranger();
                }
                if players[own] != user {
                    return waiting();
                }
                let cell = if *four {
                    drop_into(cells, value)
                } else {
                    Some(value).filter(|i| cells.get(*i) == Some(&0))
                };
                let Some(cell) = cell else {
                    return Step::Tell(tr("Da ist kein Platz.").into());
                };
                cells[cell] = *turn;
                let (width, need) = if *four { (COLUMNS, 4) } else { (3, 3) };
                if !*bot {
                    *turn = 3 - *turn;
                } else if winner(cells, width, need) == 0 {
                    if let Some(cell) = rival::reply(cells, *four, &mut rand::rng()) {
                        cells[cell] = 2;
                    }
                }
                match winner(cells, width, need) {
                    0 => Step::Show,
                    3 => Step::Over(vec![], 0),
                    w => Step::Over(vec![players[usize::from(w) - 1]], 25),
                }
            }
            Game::Quiz {
                right,
                tried,
                solved,
                ..
            } => {
                if !tried.insert(user) {
                    return Step::Tell(tr("Du hattest schon deinen Versuch.").into());
                }
                if value != *right {
                    return Step::Missed(tr("❌ Leider falsch.").into());
                }
                *solved = Some(user);
                Step::Over(vec![user], 25)
            }
            Game::Hands { players, picked } => {
                let Some(own) = players.iter().position(|p| *p == user) else {
                    return stranger();
                };
                if picked[own].is_some() || value > 2 {
                    return Step::Tell(tr("Du hast schon gewählt.").into());
                }
                picked[own] = Some(value);
                match picked {
                    [Some(a), Some(b)] => {
                        let first = beats(*a, *b);
                        let winner = first.map(|first| players[usize::from(!first)]);
                        Step::Over(winner.into_iter().collect(), 0)
                    }
                    _ => Step::Missed(say!(
                        "Du nimmst {}. Jetzt fehlt noch die andere Person."
                            | "You take {}. Now the other person is missing.",
                        HANDS[value].0
                    )),
                }
            }
            Game::Pairs(game) => game.press(user, value),
            Game::Mines(game) => game.press(user, value),
            Game::Slide(game) => game.press(user, value),
            Game::Ships(game) => game.press(user, value),
            Game::Click(game) => game.press(user, value),
            Game::Sums(game) => game.press(user, value),
            Game::Riddle(game) => game.press(user, value),
            Game::Dare(game) => game.press(user, value),
            Game::Rather(game) => game.press(user, value),
            Game::Hangman { .. } | Game::Number { .. } | Game::Wordle(_) => {
                Step::Tell(tr(GONE).into())
            }
        }
    }

    /// Eine Eingabe aus dem Formular. `part` ist die Aufgabe, zu der es offen war.
    fn typed(&mut self, user: UserId, part: u32, text: &str) -> Step {
        match self {
            Game::Hangman { word, guessed } => {
                let typed: Vec<char> = text.trim().to_uppercase().chars().collect();
                match typed.as_slice() {
                    [c] if !c.is_alphabetic() => {
                        return Step::Tell(tr("Nur Buchstaben.").into());
                    }
                    [c] if guessed.contains(c) => {
                        return Step::Tell(tr("Das wurde schon geraten.").into());
                    }
                    [c] => guessed.push(*c),
                    all if all == word.as_slice() => guessed.extend(all),
                    // Ein falsches Wort kostet einen Versuch, `·` steht dafür.
                    _ => guessed.push('·'),
                }
                match () {
                    _ if word.iter().all(|c| guessed.contains(c)) => Step::Over(vec![user], 25),
                    _ if misses(word, guessed) >= TRIES => Step::Over(vec![], 0),
                    _ => Step::Show,
                }
            }
            Game::Number {
                secret,
                tries,
                hint,
                max,
            } => {
                let Some(n) = text
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .filter(|n| (1..=*max).contains(n))
                else {
                    return Step::Tell(say!(
                        "Schreib eine Zahl von 1 bis {max}." | "Write a number from 1 to {max}."
                    ));
                };
                *tries += 1;
                *hint = match n.cmp(secret) {
                    std::cmp::Ordering::Less => say!("{n} ist zu klein." | "{n} is too small."),
                    std::cmp::Ordering::Greater => say!("{n} ist zu groß." | "{n} is too big."),
                    std::cmp::Ordering::Equal => n.to_string(),
                };
                match n == *secret {
                    true => Step::Over(vec![user], 25),
                    false => Step::Show,
                }
            }
            Game::Wordle(game) => game.typed(user, text),
            Game::Sums(game) => game.typed(user, part, text),
            Game::Riddle(game) => game.typed(user, text),
            _ => Step::Tell(tr(GONE).into()),
        }
    }

    /// Beschriftung des Eingabefelds und die Aufgabe, zu der es gehört.
    fn question(&self, user: UserId) -> Result<(String, u32), String> {
        Ok(match self {
            Game::Hangman { .. } => (tr("Buchstabe oder ganzes Wort").into(), 0),
            Game::Wordle(game) if !game.may_guess(user) => {
                return Err(tr("Du spielst hier nicht mit.").into());
            }
            Game::Wordle(_) => (say!("Wort mit fünf Buchstaben" | "Five-letter word"), 0),
            Game::Sums(game) => game.question(),
            Game::Riddle(_) => (say!("Was ist gemeint?" | "What is it?"), 0),
            _ => (tr("Zahl").into(), 0),
        })
    }

    /// Kennung für die Statistik. Ohne Sieger gibt es nichts zu zählen.
    fn kind(&self) -> Option<&'static str> {
        Some(match self {
            Game::Board { four: true, .. } => "connect4",
            Game::Board { .. } => "tictactoe",
            Game::Hangman { .. } => "hangman",
            Game::Number { .. } => "number",
            Game::Quiz { .. } => "quiz",
            Game::Hands { .. } => "rps",
            Game::Pairs(_) => "memory",
            Game::Mines(_) => "minesweeper",
            Game::Slide(_) => "2048",
            Game::Wordle(_) => "wordle",
            Game::Ships(_) => "battleship",
            Game::Click(_) => "reaction",
            Game::Sums(_) => "math",
            Game::Riddle(_) => "emoji",
            Game::Dare(_) | Game::Rather(_) => return None,
        })
    }
}

/// Führt einen Zug aus. Endet das Spiel damit, folgen Statistik und Belohnung.
fn act(
    bot: &Bot,
    guild: GuildId,
    user: UserId,
    id: u64,
    step: impl FnOnce(&mut Game) -> Step,
) -> Move {
    let store = bot.store();
    let mut all = lock(&store.rounds.0);
    let round = all.1.get_mut(&id);
    let Some(round) = round.filter(|r| r.at.elapsed() < MAX_AGE) else {
        return Move::Tell(tr(GONE).into());
    };
    let step = step(&mut round.game);
    if let Step::Tell(text) = step {
        return Move::Tell(text);
    }
    round.at = Instant::now();
    if round.who.len() < CROWD {
        round.who.insert(user);
    }
    let (winners, coins) = match step {
        Step::Tell(text) | Step::Missed(text) => return Move::Tell(text),
        Step::Show => return Move::Show(Box::new(round.game.show(id, ""))),
        Step::Over(winners, coins) => (winners, coins),
    };
    let Some(round) = all.1.remove(&id) else {
        return Move::Tell(tr(GONE).into());
    };
    drop(all);
    if let Some(kind) = round.game.kind() {
        let today = now() / DAY;
        store.games.with(guild, |g| {
            g.tally(kind, &round.who, &winners, today);
            if kind == "quiz" {
                *g.quiz.entry(user).or_default() += 1;
            }
        });
    }
    let note = prize(bot, guild, &winners, coins);
    Move::Show(Box::new(round.game.show(id, &note)))
}

/// Zahlt den Gewinn aus und liefert den Zusatz für die Nachricht.
fn prize(bot: &Bot, guild: GuildId, winners: &[UserId], coins: u64) -> String {
    let mut note = String::new();
    if coins == 0 || !bot.has("economy") {
        return note;
    }
    let today = now() / DAY;
    for user in winners {
        let store = bot.store();
        let paid = store
            .games
            .with(guild, |g| g.allowance(*user, coins, today));
        note = match paid {
            0 => say!(
                " (für heute gibt es kein Spielgeld mehr)" | " (no more coins from games today)"
            ),
            n => reward(bot, guild, *user, n),
        };
    }
    note
}

fn play(bot: &Bot, guild: GuildId, user: UserId, id: u64, value: usize) -> Move {
    act(bot, guild, user, id, |game| game.press(user, value))
}

fn guess(bot: &Bot, guild: GuildId, user: UserId, id: u64, part: u32, text: &str) -> Move {
    act(bot, guild, user, id, |game| game.typed(user, part, text))
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let mut parts = c.data.custom_id.split(':').skip(1);
    let id = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let value = parts.next().unwrap_or_default();
    if value == "ask" {
        let question = lock(&bot.store().rounds.0)
            .1
            .get(&id)
            .map(|r| r.game.question(c.user.id));
        let question = question.unwrap_or_else(|| Err(tr(GONE).into()));
        let (label, part) = match question {
            Ok(question) => question,
            Err(text) => return kit::whisper(ctx, c, text).await,
        };
        let input = CreateInputText::new(InputTextStyle::Short, label, "guess").max_length(60);
        let modal = CreateModal::new(format!("game:{id}:{part}"), tr("Dein Tipp"))
            .components(vec![CreateActionRow::InputText(input)]);
        return c
            .create_response(ctx, CreateInteractionResponse::Modal(modal))
            .await;
    }
    match play(
        bot,
        guild,
        c.user.id,
        id,
        value.parse().unwrap_or(usize::MAX),
    ) {
        Move::Show(message) => kit::replace(ctx, c, *message).await,
        Move::Tell(text) => kit::whisper(ctx, c, text).await,
    }
}

pub async fn on_modal(ctx: &Context, bot: &Bot, m: &ModalInteraction) -> serenity::Result<()> {
    let Some(guild) = m.guild_id else {
        return Ok(());
    };
    let mut parts = m.data.custom_id.split(':').skip(1);
    let id = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let part = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let typed = kit::inputs(m).into_iter().next().unwrap_or_default();
    match guess(bot, guild, m.user.id, id, part, &typed) {
        Move::Show(message) => {
            m.create_response(ctx, CreateInteractionResponse::UpdateMessage(*message))
                .await
        }
        Move::Tell(text) => kit::whisper_modal(ctx, m, text).await,
    }
}

#[derive(Debug, PartialEq)]
enum Counted {
    Right {
        record: bool,
    },
    /// So weit kam man, und warum es vorbei ist.
    Wrong(u64, &'static str),
}

impl Games {
    /// Zählt ein beendetes Spiel. Der Bot selbst hat nie geklickt und fehlt deshalb.
    fn tally(&mut self, kind: &str, who: &HashSet<UserId>, winners: &[UserId], today: u64) {
        for user in who {
            make_room(&mut self.scores, *user, MAX_PLAYERS, |r| r.day);
            let own = self.scores.entry(*user).or_default();
            if own.day != today {
                own.day = today;
                own.coins = 0;
            }
            let score = own.games.entry(kind.into()).or_default();
            score.played = score.played.saturating_add(1);
            if winners.contains(user) {
                score.won = score.won.saturating_add(1);
            }
        }
    }

    /// So viel vom Gewinn gibt es heute noch. Er zählt damit als ausgezahlt.
    fn allowance(&mut self, user: UserId, coins: u64, today: u64) -> u64 {
        let Some(own) = self.scores.get_mut(&user).filter(|r| r.day == today) else {
            return 0;
        };
        let paid = coins.min(DAILY_COINS.saturating_sub(own.coins));
        own.coins += paid;
        paid
    }

    fn statistics(&self, who: UserId) -> CreateEmbed {
        let own = self.scores.get(&who).cloned().unwrap_or_default();
        let Score { played, won } = own.total();
        let lines = TITLES.iter().filter_map(|(kind, title)| {
            let score = own.games.get(*kind)?;
            Some(say!(
                "{}: {} von {} gewonnen" | "{}: won {} of {}",
                tr(title),
                score.won,
                score.played
            ))
        });
        let lines = lines.collect::<Vec<_>>().join("\n");
        let body = match played {
            0 => say!("<@{who}> hat noch nichts gespielt." | "<@{who}> hasn't played yet."),
            _ => say!(
                "<@{who}> hat **{won}** von **{played}** Spielen gewonnen.\n\n{lines}"
                    | "<@{who}> won **{won}** of **{played}** games.\n\n{lines}"
            ),
        };
        let all = self.scores.iter();
        let all = all.map(|(user, r)| (*user, u64::from(r.total().won)));
        let list = ranking(all.collect(), &say!("Siege" | "wins"));
        embed(say!("🎮 Spiele" | "🎮 Games"), body).field(tr("🏆 Rangliste"), list, false)
    }

    /// Ein neuer Kanal beginnt bei 1, derselbe zählt weiter.
    fn count_in(&mut self, channel: Option<ChannelId>) {
        if self.count_channel != channel {
            self.count_channel = channel;
            self.count = 0;
            self.counted_by = None;
        }
    }

    fn count(&mut self, user: UserId, text: &str) -> Option<Counted> {
        let number = text.split_whitespace().next()?.parse::<u64>().ok()?;
        let reached = self.count;
        let error = match () {
            _ if number != reached + 1 => tr("Das war die falsche Zahl."),
            _ if self.counted_by == Some(user) => tr("Niemand darf zweimal hintereinander."),
            _ => {
                self.count = number;
                self.counted_by = Some(user);
                let record = number > self.record;
                self.record = self.record.max(number);
                return Some(Counted::Right { record });
            }
        };
        if reached == 0 {
            // Noch gar nicht angefangen, da gibt es nichts zu verlieren.
            return None;
        }
        self.count = 0;
        self.counted_by = None;
        Some(Counted::Wrong(reached, error))
    }
}

pub async fn on_message(ctx: &Context, bot: &Bot, guild: GuildId, m: &Message) {
    let result = bot.store().games.with(guild, |g| {
        (g.count_channel == Some(m.channel_id)).then(|| g.count(m.author.id, &m.content))?
    });
    match result {
        Some(Counted::Right { record }) => {
            let emoji = if record { "☑️" } else { "✅" };
            crate::journal::tell(
                "games",
                "Zählkanal, reagieren",
                m.react(ctx, ReactionType::Unicode(emoji.into())).await,
            );
        }
        Some(Counted::Wrong(reached, why)) => {
            crate::journal::tell("games", "Zählkanal, reagieren", m.react(ctx, '❌').await);
            let text = say!(
                "💥 <@{}> hat es bei **{reached}** beendet. {why} Weiter geht es mit **1**."
                    | "💥 <@{}> ended it at **{reached}**. {why} It continues with **1**.",
                m.author.id
            );
            crate::journal::tell(
                "games",
                "Zählkanal, antworten",
                m.channel_id.send_message(ctx, kit::message(text)).await,
            );
        }
        None => {}
    }
}

async fn meme(ctx: &Context, cmd: &CommandInteraction) -> serenity::Result<()> {
    cmd.defer(ctx).await?;
    let topic = match str_arg(&cmd.data.options(), "thema") {
        "" => "memes",
        t => t,
    };
    // Mehrere holen, damit nach dem Aussortieren etwas übrig bleibt.
    let found = match net::json(&format!("https://meme-api.com/gimme/{topic}/10")).await {
        Ok(v) => v,
        Err(e) => return finish(ctx, cmd, e).await,
    };
    let all = found["memes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let fine = |m: &&serde_json::Value| m["nsfw"] == false && m["spoiler"] == false;
    let Some(m) = all.iter().find(fine) else {
        return finish(ctx, cmd, tr("Gerade gibt es keine passenden Memes.")).await;
    };
    let text = |key: &str| m[key].as_str().unwrap_or_default().to_owned();
    let source = format!("r/{} · u/{}", text("subreddit"), text("author"));
    let picture = embed(text("title"), "")
        .url(text("postLink"))
        .image(text("url"))
        .footer(CreateEmbedFooter::new(source));
    let edit = serenity::all::EditInteractionResponse::new().embed(picture);
    cmd.edit_response(ctx, edit).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: UserId = UserId::new(1);
    const B: UserId = UserId::new(2);
    const G: GuildId = GuildId::new(1);

    fn show(m: Move) -> bool {
        matches!(m, Move::Show(_))
    }

    #[test]
    fn boards_know_their_winner() {
        assert_eq!(winner(&[1, 1, 1, 2, 2, 0, 0, 0, 0], 3, 3), 1);
        assert_eq!(winner(&[2, 1, 1, 0, 2, 0, 1, 0, 2], 3, 3), 2);
        assert_eq!(winner(&[1, 2, 1, 1, 2, 2, 2, 1, 1], 3, 3), 3);
        // Eine Reihe darf nicht über den Rand hinweg zählen.
        let mut cells = vec![0; COLUMNS * LINES];
        cells[5..9].fill(1);
        assert_eq!(winner(&cells, COLUMNS, 4), 0);
        let mut cells = vec![0; COLUMNS * LINES];
        for i in 0..4 {
            cells[(5 - i) * COLUMNS + i] = 2;
        }
        assert_eq!(winner(&cells, COLUMNS, 4), 2);
        assert_eq!(drop_into(&cells, 0), Some(4 * COLUMNS));
        assert_eq!(drop_into(&cells, 99), None);
    }

    #[test]
    fn only_the_player_on_turn_moves() {
        let bot = Bot::for_test(&["games", "economy"]);
        let store = bot.store();
        let id = store.rounds.add(Game::Board {
            players: [A, B],
            cells: vec![0; 9],
            turn: 1,
            four: false,
            bot: false,
        });
        assert!(!show(play(&bot, G, B, id, 0)));
        assert!(!show(play(&bot, G, UserId::new(9), id, 0)));
        for (who, cell) in [(A, 0), (B, 3), (A, 1), (B, 4)] {
            assert!(show(play(&bot, G, who, id, cell)));
        }
        assert!(!show(play(&bot, G, A, id, 0)) && !show(play(&bot, G, A, id, usize::MAX)));
        assert!(show(play(&bot, G, A, id, 2)));
        // Gewonnen: Belohnung da, Spiel weg.
        assert!(store.economy.with(G, |e| e.spend(A, 25)));
        assert!(!show(play(&bot, G, B, id, 5)));
    }

    #[test]
    fn everybody_gets_one_quiz_answer() {
        let bot = Bot::for_test(&["games"]);
        let store = bot.store();
        let game = question();
        let Game::Quiz { right, .. } = &game else {
            panic!()
        };
        let right = *right;
        let id = store.rounds.add(game);
        assert!(!show(play(&bot, G, A, id, (right + 1) % 4)));
        assert!(!show(play(&bot, G, A, id, right)));
        assert!(show(play(&bot, G, B, id, right)));
        let games = store.games.get(G);
        assert_eq!(games.quiz, HashMap::from([(B, 1)]));
        // Auch wer falsch lag, hat mitgespielt.
        let score = |user| games.scores[&user].games["quiz"];
        assert_eq!(score(A), Score { played: 1, won: 0 });
        assert_eq!(score(B), Score { played: 1, won: 1 });
    }

    #[test]
    fn guessing_games_end() {
        let bot = Bot::for_test(&["games"]);
        let store = bot.store();
        let id = store.rounds.add(Game::Hangman {
            word: "BAUM".chars().collect(),
            guessed: vec![],
        });
        assert!(show(guess(&bot, G, A, id, 0, "b")));
        assert!(!show(guess(&bot, G, A, id, 0, "B")) && !show(guess(&bot, G, A, id, 0, "7")));
        assert!(show(guess(&bot, G, A, id, 0, "haus")));
        assert!(show(guess(&bot, G, A, id, 0, " baum ")));
        assert!(!show(guess(&bot, G, A, id, 0, "x")));
        let id = store.rounds.add(Game::Number {
            secret: 5,
            max: 10,
            tries: 0,
            hint: String::new(),
        });
        assert!(!show(guess(&bot, G, A, id, 0, "11")) && !show(guess(&bot, G, A, id, 0, "x")));
        assert!(show(guess(&bot, G, A, id, 0, "4")) && show(guess(&bot, G, A, id, 0, "5")));
        assert!(!show(guess(&bot, G, A, id, 0, "5")));
    }

    #[test]
    fn hands_and_counting_follow_the_rules() {
        assert_eq!([beats(0, 2), beats(1, 0), beats(2, 1)], [Some(true); 3]);
        assert_eq!([beats(0, 0), beats(0, 1)], [None, Some(false)]);

        let mut g = Games::default();
        assert_eq!(g.count(A, "7"), None);
        assert_eq!(g.count(A, "1"), Some(Counted::Right { record: true }));
        assert_eq!(g.count(B, "hallo"), None);
        assert_eq!(g.count(B, "2 :)"), Some(Counted::Right { record: true }));
        assert!(matches!(g.count(B, "3"), Some(Counted::Wrong(2, _))));
        assert_eq!(g.count(A, "1"), Some(Counted::Right { record: false }));
    }

    #[test]
    fn the_bot_answers_and_never_gets_a_prize() {
        let bot = Bot::for_test(&["games", "economy"]);
        let store = bot.store();
        for four in [false, true] {
            let id = store.rounds.add(Game::Board {
                players: [A, B],
                cells: vec![0; if four { COLUMNS * LINES } else { 9 }],
                turn: 1,
                four,
                bot: true,
            });
            let stones = |who: u8| match &lock(&store.rounds.0).1.get(&id)?.game {
                Game::Board { cells, .. } => Some(cells.iter().filter(|c| **c == who).count()),
                _ => None,
            };
            assert!(show(play(&bot, G, A, id, 0)));
            assert_eq!((stones(1), stones(2)), (Some(1), Some(1)));
            // Bis zum Ende immer das erste freie Feld.
            for value in (0..9).cycle().take(200) {
                play(&bot, G, A, id, value);
            }
            assert_eq!(stones(1), None);
        }
        let games = store.games.get(G);
        assert_eq!(games.scores.keys().collect::<Vec<_>>(), [&A]);
        assert_eq!(games.scores[&A].total().played, 2);
        assert!(!store.economy.with(G, |e| e.spend(B, 1)));
    }

    #[test]
    fn prizes_stop_at_the_daily_limit() {
        let mut g = Games::default();
        let who = HashSet::from([A, B]);
        g.tally("quiz", &who, &[A], 5);
        g.tally("math", &who, &[A, B], 5);
        assert_eq!(g.scores[&A].total(), Score { played: 2, won: 2 });
        assert_eq!(g.scores[&B].total(), Score { played: 2, won: 1 });
        let paid: u64 = (0..100).map(|_| g.allowance(A, 30, 5)).sum();
        assert_eq!(paid, DAILY_COINS);
        assert_eq!(g.allowance(B, 30, 5), 30);
        // Am nächsten Tag beginnt es von vorn.
        assert_eq!(g.allowance(A, 30, 6), 0);
        g.tally("quiz", &who, &[], 6);
        assert_eq!(g.allowance(A, 30, 6), 30);
        assert_eq!(g.about(A).len(), 1);
        g.forget(A, true);
        assert!(g.about(A).is_empty() && !g.people().contains(&A));
    }

    #[test]
    fn every_game_shows_itself_within_the_limits_of_discord() {
        let rng = &mut rand::rng();
        let games = [
            Game::Pairs(pairs::Pairs::new(A, Some(B), rng)),
            Game::Pairs(pairs::Pairs::new(A, None, rng)),
            Game::Mines(mines::Mines::new(A, 4)),
            Game::Slide(slide::Slide::new(A, 512)),
            Game::Wordle(wordle::Wordle::new(A, rng)),
            Game::Ships(ships::Ships::new([A, B], rng)),
            Game::Click(race::Click::default()),
            Game::Sums(race::Sums::new(A, race::Level::Hard)),
            Game::Riddle(party::Riddle::new(A, rng)),
            Game::Dare(party::Dare::default()),
            Game::Rather(party::Rather::new(A)),
            question(),
        ];
        for mut game in games {
            let before = serde_json::to_value(game.show(u64::MAX, "")).unwrap();
            game.press(A, 1);
            let after = serde_json::to_value(game.show(u64::MAX, " (+25 🪙)")).unwrap();
            for shown in [before, after] {
                let rows = shown["components"].as_array().unwrap();
                assert!(rows.len() <= 5);
                let mut ids = HashSet::new();
                for button in rows
                    .iter()
                    .flat_map(|r| r["components"].as_array().unwrap())
                {
                    let label = button["label"].as_str().unwrap().chars().count();
                    assert!((1..=80).contains(&label));
                    assert!(ids.insert(button["custom_id"].as_str().unwrap().to_owned()));
                }
                assert!(rows
                    .iter()
                    .all(|r| (1..=5).contains(&r["components"].as_array().unwrap().len())));
            }
            if let Some(kind) = game.kind() {
                assert!(TITLES.iter().any(|(key, _)| *key == kind));
            }
            // Beschriftungen in Formularen sind auf 45 Zeichen begrenzt.
            if let Ok((label, _)) = game.question(A) {
                assert!(label.chars().count() <= 45);
            }
        }
    }

    #[test]
    fn old_games_make_room() {
        let rounds = Rounds::default();
        let first = rounds.add(question());
        let second = rounds.add(question());
        if let Some(round) = lock(&rounds.0).1.get_mut(&first) {
            round.at = Instant::now() + Duration::from_secs(5);
        }
        for _ in 2..=MAX_GAMES {
            rounds.add(question());
        }
        let all = lock(&rounds.0);
        assert_eq!(all.1.len(), MAX_GAMES);
        // Wer noch spielt, behält sein Spiel, auch wenn es früher begann.
        assert!(all.1.contains_key(&first) && !all.1.contains_key(&second));
    }

    #[test]
    fn questions_and_words_are_well_formed() {
        let quiz = [include_str!("quiz.txt"), include_str!("quiz_en.txt")];
        for line in quiz.iter().flat_map(|all| all.lines()) {
            let parts: Vec<_> = line.split('|').collect();
            assert_eq!(parts.len(), 5, "{line}");
            let answers: HashSet<_> = parts[1..].iter().collect();
            assert!(
                answers.len() == 4 && parts[1..].iter().all(|a| !a.is_empty()),
                "{line}"
            );
        }
        let words = [include_str!("words.txt"), include_str!("words_en.txt")];
        for word in words.iter().flat_map(|all| all.lines()) {
            assert!(
                word.chars().all(|c| c.is_alphabetic() && c.is_uppercase()),
                "{word}"
            );
        }
    }
}
