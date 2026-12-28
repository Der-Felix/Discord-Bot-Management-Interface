//! Kleine Spiele per Schaltfläche, Quiz, Zählkanal und Memes.

use crate::discord::{is_english, tr};
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};

use rand::{seq::SliceRandom, Rng};
use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context, CreateActionRow,
    CreateCommand, CreateEmbedFooter, CreateInputText, CreateInteractionResponse, CreateModal,
    GuildId, InputTextStyle, Message, ModalInteraction, Permissions, ReactionType, UserId,
};

use super::{
    economy::reward,
    finish, int_arg,
    kit::{
        self, allowed, button, channel, channel_arg, choices, embed, number, plain, ranking,
        response, rows, text, user, user_arg, Guilds, Response,
    },
    net,
    privacy::Personal,
    reply,
    settings::Places,
    slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::{lock, Bot};

const MAX_AGE: Duration = Duration::from_secs(3600);
const MAX_GAMES: usize = 500;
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

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    count_channel: Option<ChannelId>,
    count: u64,
    counted_by: Option<UserId>,
    record: u64,
    /// Richtige Antworten im Quiz.
    quiz: HashMap<UserId, u64>,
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
        self.counted_by = self.counted_by.filter(|by| *by != user);
    }

    fn people(&self) -> Vec<UserId> {
        self.quiz.keys().copied().chain(self.counted_by).collect()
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
    },
    Hands {
        players: [UserId; 2],
        picked: [Option<usize>; 2],
    },
}

/// Laufende Spiele, nach einer Stunde vergessen.
#[derive(Default)]
pub struct Rounds(Mutex<(u64, Running)>);

type Running = HashMap<u64, (Instant, Game)>;

impl Rounds {
    fn add(&self, game: Game) -> u64 {
        let mut all = lock(&self.0);
        all.1.retain(|_, (at, _)| at.elapsed() < MAX_AGE);
        if all.1.len() >= MAX_GAMES {
            if let Some(old) = all.1.keys().min().copied() {
                all.1.remove(&old);
            }
        }
        all.0 += 1;
        let id = all.0;
        all.1.insert(id, (Instant::now(), game));
        id
    }
}

pub fn definitions() -> Vec<CreateCommand> {
    vec![
        slash("game", "Kleine Spiele")
            .add_option(
                subcommand("tictactoe", "Drei in einer Reihe").add_sub_option(user("Gegen wen")),
            )
            .add_option(subcommand("connect4", "Vier gewinnt").add_sub_option(user("Gegen wen")))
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
        "tictactoe" | "connect4" | "rps" if other.is_some_and(|u| u.bot || u.id == own) => {
            return reply(ctx, cmd, tr("Wähle ein anderes Mitglied."), true).await;
        }
        "rps" => Game::Hands {
            players: [own, other.map_or(ctx.cache.current_user().id, |u| u.id)],
            picked: [
                None,
                other.is_none().then(|| rand::rng().random_range(0..3)),
            ],
        },
        "hangman" => Game::Hangman {
            word: word().chars().collect(),
            guessed: vec![],
        },
        "number" => {
            let max = int_arg(&options, "bis").unwrap_or(100);
            Game::Number {
                secret: rand::rng().random_range(1..=max),
                max,
                tries: 0,
                hint: String::new(),
            }
        }
        "quiz" => question(),
        _ => {
            let four = sub == "connect4";
            Game::Board {
                players: [own, other.map_or(own, |u| u.id)],
                cells: vec![0; if four { COLUMNS * LINES } else { 9 }],
                turn: 1,
                four,
            }
        }
    };
    let store = bot.store();
    let id = store.rounds.add(game);
    let message = lock(&store.rounds.0).1.get(&id).map(|(_, g)| g.show(id));
    let message = message.unwrap_or_else(|| response(tr("Bitte noch einmal."), true));
    let message = CreateInteractionResponse::Message(message);
    cmd.create_response(ctx, message).await
}

fn word() -> &'static str {
    let all = match is_english() {
        true => include_str!("words_en.txt"),
        false => include_str!("words.txt"),
    };
    let all: Vec<_> = all.lines().collect();
    all[rand::rng().random_range(0..all.len())]
}

fn question() -> Game {
    let all = match is_english() {
        true => include_str!("quiz_en.txt"),
        false => include_str!("quiz.txt"),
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
            // Endet mit der richtigen Antwort.
            Self::Quiz { .. } => false,
            Self::Hands { picked, .. } => picked.iter().all(Option::is_some),
        }
    }

    fn show(&self, id: u64) -> Response {
        let key = |value: &str| format!("game:{id}:{value}");
        let over = self.over();
        match self {
            Self::Board {
                players,
                cells,
                turn,
                four,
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
                            "🏆 {} <@{}> gewinnt!" | "🏆 {} <@{}> wins!",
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
                    _ if won => tr("\n🏆 Erraten!"),
                    _ if over => tr("\n💀 Keine Versuche mehr."),
                    _ => "",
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
                        "🏆 Richtig, es war **{hint}**! Versuche: {tries}"
                            | "🏆 Correct, it was **{hint}**! Attempts: {tries}"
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

fn play(bot: &Bot, guild: GuildId, user: UserId, id: u64, value: usize) -> Move {
    let store = bot.store();
    let mut all = lock(&store.rounds.0);
    let Some((_, game)) = all.1.get_mut(&id) else {
        return Move::Tell(tr(GONE).into());
    };
    let mut won = None;
    match game {
        Game::Board {
            players,
            cells,
            turn,
            four,
        } => {
            let own = usize::from(*turn) - 1;
            if !players.contains(&user) {
                return Move::Tell(tr("Du spielst hier nicht mit.").into());
            }
            if players[own] != user {
                return Move::Tell(tr("Du bist noch nicht dran.").into());
            }
            let cell = if *four {
                drop_into(cells, value)
            } else {
                Some(value).filter(|i| cells.get(*i) == Some(&0))
            };
            let Some(cell) = cell else {
                return Move::Tell(tr("Da ist kein Platz.").into());
            };
            cells[cell] = *turn;
            let (width, need) = if *four { (COLUMNS, 4) } else { (3, 3) };
            if winner(cells, width, need) == *turn {
                won = Some(user);
            }
            *turn = 3 - *turn;
        }
        Game::Quiz {
            question,
            answers,
            right,
            tried,
        } => {
            if !tried.insert(user) {
                return Move::Tell(tr("Du hattest schon deinen Versuch.").into());
            }
            if value != *right {
                return Move::Tell(tr("❌ Leider falsch.").into());
            }
            let body = format!("**{question}**\n✅ {}", answers[*right]);
            all.1.remove(&id);
            drop(all);
            store
                .games
                .with(guild, |g| *g.quiz.entry(user).or_default() += 1);
            let coins = reward(bot, guild, user, 25);
            let body =
                say!("{body}\n<@{user}> wusste es!{coins}" | "{body}\n<@{user}> knew it!{coins}");
            let message = response("", false).embed(embed(tr("🧠 Quiz"), body));
            return Move::Show(Box::new(message.components(vec![])));
        }
        Game::Hands { players, picked } => {
            let Some(own) = players.iter().position(|p| *p == user) else {
                return Move::Tell(tr("Du spielst hier nicht mit.").into());
            };
            if picked[own].is_some() || value > 2 {
                return Move::Tell(tr("Du hast schon gewählt.").into());
            }
            picked[own] = Some(value);
            if picked[1 - own].is_none() {
                return Move::Tell(say!(
                    "Du nimmst {}. Jetzt fehlt noch die andere Person."
                        | "You take {}. Now the other person is missing.",
                    HANDS[value].0
                ));
            }
        }
        _ => return Move::Tell(tr(GONE).into()),
    }
    let message = game.show(id);
    if game.over() {
        all.1.remove(&id);
    }
    drop(all);
    if let Some(user) = won {
        reward(bot, guild, user, 25);
    }
    Move::Show(Box::new(message))
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let mut parts = c.data.custom_id.split(':').skip(1);
    let id = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let value = parts.next().unwrap_or_default();
    if value == "ask" {
        let letters = lock(&bot.store().rounds.0)
            .1
            .get(&id)
            .map(|(_, g)| matches!(g, Game::Hangman { .. }));
        let Some(letters) = letters else {
            return kit::whisper(ctx, c, tr(GONE)).await;
        };
        let label = if letters {
            tr("Buchstabe oder ganzes Wort")
        } else {
            tr("Zahl")
        };
        let input = CreateInputText::new(InputTextStyle::Short, label, "guess").max_length(30);
        let modal = CreateModal::new(format!("game:{id}"), tr("Dein Tipp"))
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

fn guess(bot: &Bot, guild: GuildId, user: UserId, id: u64, text: &str) -> Move {
    let store = bot.store();
    let mut all = lock(&store.rounds.0);
    let Some((_, game)) = all.1.get_mut(&id) else {
        return Move::Tell(tr(GONE).into());
    };
    match game {
        Game::Hangman { word, guessed } => {
            let typed: Vec<char> = text.trim().to_uppercase().chars().collect();
            match typed.as_slice() {
                [c] if !c.is_alphabetic() => return Move::Tell(tr("Nur Buchstaben.").into()),
                [c] if guessed.contains(c) => {
                    return Move::Tell(tr("Das wurde schon geraten.").into())
                }
                [c] => guessed.push(*c),
                all if all == word.as_slice() => guessed.extend(all),
                // Ein falsches Wort kostet einen Versuch, `·` steht dafür.
                _ => guessed.push('·'),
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
                return Move::Tell(say!(
                    "Schreib eine Zahl von 1 bis {max}." | "Write a number from 1 to {max}."
                ));
            };
            *tries += 1;
            *hint = match n.cmp(secret) {
                std::cmp::Ordering::Less => say!("{n} ist zu klein." | "{n} is too small."),
                std::cmp::Ordering::Greater => say!("{n} ist zu groß." | "{n} is too big."),
                std::cmp::Ordering::Equal => n.to_string(),
            };
        }
        _ => return Move::Tell(tr(GONE).into()),
    }
    let message = game.show(id);
    let won = match game {
        Game::Hangman { word, guessed } => word.iter().all(|c| guessed.contains(c)),
        _ => game.over(),
    };
    if game.over() {
        all.1.remove(&id);
    }
    drop(all);
    if won {
        reward(bot, guild, user, 25);
    }
    Move::Show(Box::new(message))
}

pub async fn on_modal(ctx: &Context, bot: &Bot, m: &ModalInteraction) -> serenity::Result<()> {
    let Some(guild) = m.guild_id else {
        return Ok(());
    };
    let id = m
        .data
        .custom_id
        .strip_prefix("game:")
        .and_then(|p| p.parse().ok());
    let typed = kit::inputs(m).into_iter().next().unwrap_or_default();
    match guess(bot, guild, m.user.id, id.unwrap_or(0), &typed) {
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
        assert_eq!(store.games.get(G).quiz, HashMap::from([(B, 1)]));
    }

    #[test]
    fn guessing_games_end() {
        let bot = Bot::for_test(&["games"]);
        let store = bot.store();
        let id = store.rounds.add(Game::Hangman {
            word: "BAUM".chars().collect(),
            guessed: vec![],
        });
        assert!(show(guess(&bot, G, A, id, "b")));
        assert!(!show(guess(&bot, G, A, id, "B")) && !show(guess(&bot, G, A, id, "7")));
        assert!(show(guess(&bot, G, A, id, "haus")));
        assert!(show(guess(&bot, G, A, id, " baum ")));
        assert!(!show(guess(&bot, G, A, id, "x")));
        let id = store.rounds.add(Game::Number {
            secret: 5,
            max: 10,
            tries: 0,
            hint: String::new(),
        });
        assert!(!show(guess(&bot, G, A, id, "11")) && !show(guess(&bot, G, A, id, "x")));
        assert!(show(guess(&bot, G, A, id, "4")) && show(guess(&bot, G, A, id, "5")));
        assert!(!show(guess(&bot, G, A, id, "5")));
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
