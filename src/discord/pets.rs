//! Haustiere: füttern, spielen, schlafen, trainieren und sich mit anderen messen.
//!
//! Bedürfnisse sinken langsam mit der Zeit. Gerechnet wird erst, wenn jemand hinschaut,
//! im Hintergrund läuft nichts. Kein Tier wird krank, stirbt oder läuft weg.

use crate::discord::tr;
use std::collections::HashMap;

use rand::Rng;
use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context,
    CreateAllowedMentions, CreateCommand, CreateInteractionResponse, GuildId, UserId,
};

use super::{
    kit::{
        self, bar, button, choices, either, embed, make_room, now, ranking, response, rows, text,
        user, user_arg, Both, Guilds, Response,
    },
    privacy::Personal,
    reply,
    settings::Places,
    slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

const HOUR: u64 = 3600;
/// So viele Mitglieder je Server haben ein Tier. Danach fällt heraus, wer sich am längsten
/// nicht gekümmert hat.
const MAX_PETS: usize = 20_000;
/// Voll zufrieden. Tausend Schritte je Prozent, damit beim Umrechnen nichts verloren geht.
const FULL: u64 = 100_000;
const PERCENT: u64 = FULL / 100;
const NAP: u64 = 1800;
const TRAIN_PAUSE: u64 = HOUR;
const VISIT_PAUSE: u64 = 4 * HOUR;
const CONTEST_PAUSE: u64 = 600;
const OFFER: u64 = 600;
const MAX_LEVEL: u32 = 100;
const MAX_SKILL: u32 = 100;
const MAX_NAME: usize = 24;

/// Links die gespeicherte Kennung.
const KINDS: [(&str, &str, Both); 12] = [
    ("dog", "🐶", ("Hund", "Dog")),
    ("cat", "🐱", ("Katze", "Cat")),
    ("rabbit", "🐰", ("Hase", "Rabbit")),
    ("hamster", "🐹", ("Hamster", "Hamster")),
    ("fox", "🦊", ("Fuchs", "Fox")),
    ("panda", "🐼", ("Panda", "Panda")),
    ("penguin", "🐧", ("Pinguin", "Penguin")),
    ("turtle", "🐢", ("Schildkröte", "Turtle")),
    ("owl", "🦉", ("Eule", "Owl")),
    ("frog", "🐸", ("Frosch", "Frog")),
    ("dragon", "🐲", ("Drache", "Dragon")),
    ("unicorn", "🦄", ("Einhorn", "Unicorn")),
];

/// Fähigkeiten und der Wettbewerb, bei dem sie zählen.
const SKILLS: [(&str, &str, Both, Both); 3] = [
    (
        "strength",
        "💪",
        ("Kraft", "Strength"),
        ("Tauziehen", "Tug of war"),
    ),
    ("speed", "💨", ("Tempo", "Speed"), ("Wettrennen", "Race")),
    (
        "wit",
        "🧠",
        ("Klugheit", "Wit"),
        ("Rätselrunde", "Puzzle round"),
    ),
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Pet {
    kind: String,
    name: String,
    xp: u64,
    /// Futter, Laune und Kraft zum Zeitpunkt `at`.
    food: u64,
    fun: u64,
    rest: u64,
    at: u64,
    /// Schläft bis dahin, 0 = wach.
    asleep: u64,
    /// Kraft, Tempo und Klugheit.
    skills: [u32; 3],
    trained: u64,
    visited: u64,
    contest: u64,
    wins: u32,
    born: u64,
    seen: u64,
}

/// XP von einem Level zum nächsten.
fn need(level: u32) -> u64 {
    20 + 15 * u64::from(level)
}

fn level(xp: u64) -> (u32, u64, u64) {
    let (mut level, mut left) = (1, xp);
    while level < MAX_LEVEL && left >= need(level) {
        left -= need(level);
        level += 1;
    }
    (level, left, need(level))
}

impl Pet {
    fn new(kind: &str, name: String, now: u64) -> Self {
        Self {
            kind: kind.into(),
            name,
            food: 60 * PERCENT,
            fun: 60 * PERCENT,
            rest: 80 * PERCENT,
            at: now,
            born: now,
            seen: now,
            ..Self::default()
        }
    }

    fn kind(&self) -> (&'static str, &'static str, Both) {
        let found = KINDS.iter().find(|(key, ..)| *key == self.kind);
        *found.unwrap_or(&KINDS[0])
    }

    fn label(&self) -> String {
        format!("{} **{}**", self.kind().1, self.name)
    }

    fn level(&self) -> u32 {
        level(self.xp).0
    }

    /// Rechnet die Zeit seit dem letzten Mal ein. Von voll bis leer dauert es `hours`.
    fn settle(&mut self, now: u64, hours: u64) {
        let empty = hours.max(1) * HOUR;
        let lost = |from: u64| {
            let time = now.saturating_sub(from).min(empty);
            FULL * time / empty
        };
        self.food = self.food.saturating_sub(lost(self.at));
        self.fun = self.fun.saturating_sub(lost(self.at));
        if self.asleep == 0 {
            self.rest = self.rest.saturating_sub(lost(self.at));
        } else if now >= self.asleep {
            // Ausgeschlafen, seitdem geht es wieder langsam abwärts.
            self.rest = FULL - lost(self.asleep);
            self.asleep = 0;
        }
        self.at = self.at.max(now);
    }

    fn give(&mut self, food: i64, fun: i64, rest: i64) {
        for (value, change) in [
            (&mut self.food, food),
            (&mut self.fun, fun),
            (&mut self.rest, rest),
        ] {
            let change = change * PERCENT as i64;
            *value = value.saturating_add_signed(change).min(FULL);
        }
    }

    /// Wie gut es dem Tier insgesamt geht, in Prozent.
    fn mood(&self) -> u64 {
        (self.food + self.fun + self.rest) / 3 / PERCENT
    }

    /// Schreibt XP gut und meldet einen Aufstieg.
    fn learn(&mut self, xp: u64) -> String {
        let before = self.level();
        self.xp = self.xp.saturating_add(xp);
        match self.level() {
            level if level > before => say!(
                "\n🎉 {} ist jetzt Level **{level}**!" | "\n🎉 {} is now level **{level}**!",
                self.name
            ),
            _ => String::new(),
        }
    }

    fn awake(&self) -> Result<(), String> {
        match self.asleep {
            0 => Ok(()),
            until => Err(say!(
                "💤 {} schläft noch bis <t:{until}:R>." | "💤 {} is asleep until <t:{until}:R>.",
                self.name
            )),
        }
    }

    /// Wie stark das Tier in einem Wettbewerb ist, ohne Glück.
    fn force(&self, skill: usize) -> u64 {
        let own = self.skills.get(skill).copied().unwrap_or(0);
        20 + 2 * u64::from(own.min(MAX_SKILL)) + u64::from(self.level()) / 2 + self.mood() / 5
    }
}

/// Was das Team einstellt.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    /// Nur dort lässt sich spielen.
    channel: Option<ChannelId>,
    /// So viele Stunden dauert es von satt bis hungrig.
    hours: u64,
    contests: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            channel: None,
            hours: 48,
            contests: true,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pets {
    settings: Form,
    pets: HashMap<UserId, Pet>,
}

pub type Data = Guilds<Pets>;

pub fn form(store: &Store, guild: GuildId) -> Form {
    store.pets.read(guild, |p| p.settings.clone())
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    places.channel(form.channel)?;
    if !(12..=336).contains(&form.hours) {
        return Err(say!(
            "Von satt bis hungrig sind 12 bis 336 Stunden möglich."
                | "From full to hungry can take 12 to 336 hours."
        ));
    }
    let now = now();
    store.pets.with(guild, |p| {
        // Was bis jetzt vergangen ist, zählt noch nach der alten Einstellung.
        let hours = p.settings.hours;
        if hours != form.hours {
            p.pets.values_mut().for_each(|pet| pet.settle(now, hours));
        }
        p.settings = form;
    });
    Ok(())
}

impl Personal for Pets {
    fn about(&self, user: UserId) -> Vec<String> {
        let own = self.pets.get(&user).into_iter();
        own.map(|p| {
            say!(
                "Haustier: {} ({}), Level {}, {} gewonnene Wettbewerbe"
                    | "Pet: {} ({}), level {}, {} contests won",
                p.name,
                either(p.kind().2),
                p.level(),
                p.wins
            )
        })
        .collect()
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.pets.remove(&user);
    }

    fn people(&self) -> Vec<UserId> {
        self.pets.keys().copied().collect()
    }
}

/// Name ohne Zeichen, die in Discord etwas auslösen. `None`, wenn nichts übrig bleibt.
fn clean(name: &str) -> Option<String> {
    let fine = |c: &char| c.is_alphanumeric() || " -'’".contains(*c);
    let name: String = name.chars().filter(fine).take(MAX_NAME).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

fn no_pet() -> String {
    say!(
        "Du hast noch kein Haustier. Mit `/pet adopt` zieht eins bei dir ein."
            | "You don't have a pet yet. `/pet adopt` brings one home."
    )
}

fn bad_name() -> String {
    say!("Der Name braucht Buchstaben oder Zahlen." | "The name needs letters or numbers.")
}

/// Neue Nachricht oder der Grund, warum es nicht geht.
type Answer = Result<Response, String>;

impl Pets {
    /// Das eigene Tier mit den Werten von jetzt.
    fn own(&mut self, user: UserId, now: u64) -> Result<&mut Pet, String> {
        let hours = self.settings.hours;
        let pet = self.pets.get_mut(&user).ok_or_else(no_pet)?;
        pet.settle(now, hours);
        pet.seen = now;
        Ok(pet)
    }

    fn adopt(&mut self, user: UserId, kind: &str, name: &str, now: u64) -> Answer {
        if let Some(pet) = self.pets.get(&user) {
            return Err(say!(
                "Bei dir wohnt schon {}. Mit `/pet release` gibst du es in gute Hände."
                    | "{} already lives with you. `/pet release` finds it a new home.",
                pet.label()
            ));
        }
        let name = clean(name).ok_or_else(bad_name)?;
        if !KINDS.iter().any(|(key, ..)| *key == kind) {
            return Err(say!("Dieses Tier gibt es nicht." | "There is no such pet."));
        }
        make_room(&mut self.pets, user, MAX_PETS, |p| p.seen);
        let pet = Pet::new(kind, name, now);
        let text = say!("🏡 {} zieht ein!" | "🏡 {} moves in!", pet.label());
        self.pets.insert(user, pet);
        self.card(user, now, &text)
    }

    /// Alles über ein Tier. Wer nur hinschaut, ändert nichts.
    fn card(&self, user: UserId, now: u64, note: &str) -> Answer {
        let mut pet = self.pets.get(&user).cloned().ok_or_else(no_pet)?;
        pet.settle(now, self.settings.hours);
        let (level, inside, next) = level(pet.xp);
        let line = |emoji: &str, name: String, value: u64| {
            let percent = value / PERCENT;
            format!("{emoji} `{}` {percent} % {name}", bar(percent, 100))
        };
        let state = match pet.mood() {
            _ if pet.asleep > 0 => {
                say!(
                    "💤 schläft bis <t:{0}:R>" | "💤 asleep until <t:{0}:R>",
                    pet.asleep
                )
            }
            75.. => say!("😍 rundum glücklich" | "😍 perfectly happy"),
            50.. => say!("😊 zufrieden" | "😊 content"),
            25.. => say!("😐 könnte Zuwendung brauchen" | "😐 could use some care"),
            _ => say!("🥺 vermisst dich" | "🥺 misses you"),
        };
        let skills = SKILLS.iter().zip(pet.skills);
        let skills =
            skills.map(|((_, emoji, name, _), n)| format!("{emoji} {} {n}", either(*name)));
        let body = say!(
            "{note}\n\nGehört <@{user}> · {} · Level **{level}** · {state}\n`{}` {inside}/{next} XP\n\n{}\n{}\n{}\n\n{}\n🏅 {} Siege · eingezogen <t:{}:R>"
                | "{note}\n\nLives with <@{user}> · {} · Level **{level}** · {state}\n`{}` {inside}/{next} XP\n\n{}\n{}\n{}\n\n{}\n🏅 {} wins · moved in <t:{}:R>",
            either(pet.kind().2),
            bar(inside, next),
            line("🍖", say!("satt" | "fed"), pet.food),
            line("🎾", say!("Laune" | "fun"), pet.fun),
            line("⚡", say!("ausgeruht" | "rested"), pet.rest),
            skills.collect::<Vec<_>>().join(" · "),
            pet.wins,
            pet.born
        );
        let id = |what: &str| format!("pets:{what}:{user}");
        let style = ButtonStyle::Primary;
        let shut = pet.asleep > 0;
        let buttons = vec![
            button(id("feed"), say!("🍖 Füttern" | "🍖 Feed"), style).disabled(shut),
            button(id("play"), say!("🎾 Spielen" | "🎾 Play"), style).disabled(shut),
            button(
                id("sleep"),
                say!("💤 Schlafen" | "💤 Sleep"),
                ButtonStyle::Secondary,
            )
            .disabled(shut),
            button(
                id("look"),
                say!("Nachsehen" | "Check"),
                ButtonStyle::Secondary,
            ),
        ];
        let title = format!("{} {}", pet.kind().1, pet.name);
        Ok(response("", false)
            .embed(embed(title, body.trim()))
            .components(rows(buttons)))
    }

    /// Füttern, spielen oder schlafen legen.
    fn care(&mut self, user: UserId, what: &str, now: u64) -> Answer {
        let pet = self.own(user, now)?;
        pet.awake()?;
        let text = match what {
            "feed" if pet.food >= 90 * PERCENT => {
                return Err(say!("{} ist satt." | "{} is full.", pet.name));
            }
            "feed" => {
                pet.give(35, 3, 0);
                let up = pet.learn(3);
                say!(
                    "🍖 {} schmatzt zufrieden.{up}" | "🍖 {} munches happily.{up}",
                    pet.name
                )
            }
            "play" if pet.rest < 15 * PERCENT => {
                return Err(say!(
                    "{} ist zu müde zum Spielen. Etwas Schlaf hilft."
                        | "{} is too tired to play. Some sleep helps.",
                    pet.name
                ));
            }
            "play" if pet.fun >= 95 * PERCENT => {
                return Err(say!(
                    "{} hat gerade genug gespielt." | "{} has played enough for now.",
                    pet.name
                ));
            }
            "play" => {
                pet.give(-5, 30, -12);
                let up = pet.learn(5);
                say!(
                    "🎾 {} tobt mit dir herum.{up}" | "🎾 {} romps around with you.{up}",
                    pet.name
                )
            }
            _ if pet.rest >= 90 * PERCENT => {
                return Err(say!("{} ist hellwach." | "{} is wide awake.", pet.name));
            }
            _ => {
                pet.asleep = now + NAP;
                say!(
                    "💤 {} rollt sich zusammen und schläft ein."
                        | "💤 {} curls up and falls asleep.",
                    pet.name
                )
            }
        };
        self.card(user, now, &text)
    }

    fn train(&mut self, user: UserId, skill: &str, now: u64) -> Answer {
        let pet = self.own(user, now)?;
        pet.awake()?;
        let Some(i) = SKILLS.iter().position(|(key, ..)| *key == skill) else {
            return Err(say!(
                "Diese Übung gibt es nicht." | "There is no such exercise."
            ));
        };
        let next = pet.trained + TRAIN_PAUSE;
        if now < next {
            return Err(say!(
                "{} braucht eine Pause. Training geht wieder <t:{next}:R>."
                    | "{} needs a break. Training is possible again <t:{next}:R>.",
                pet.name
            ));
        }
        if pet.rest < 20 * PERCENT || pet.food < 15 * PERCENT {
            return Err(say!(
                "{} ist zu müde oder zu hungrig zum Trainieren."
                    | "{} is too tired or too hungry to train.",
                pet.name
            ));
        }
        if pet.skills[i] >= MAX_SKILL {
            return Err(say!(
                "Darin ist {} schon perfekt." | "{} is already perfect at that.",
                pet.name
            ));
        }
        pet.trained = now;
        // Ein gut gelauntes Tier lernt doppelt.
        let more = if pet.mood() >= 70 { 2 } else { 1 };
        pet.skills[i] = (pet.skills[i] + more).min(MAX_SKILL);
        pet.give(-10, 0, -20);
        let up = pet.learn(10);
        let (_, emoji, name, _) = SKILLS[i];
        let text = say!(
            "{emoji} Training: {} +{more}{up}" | "{emoji} Training: {} +{more}{up}",
            either(name)
        );
        self.card(user, now, &text)
    }

    /// Besuch tut beiden Tieren gut.
    fn visit(&mut self, user: UserId, other: UserId, now: u64) -> Result<String, String> {
        if !self.pets.contains_key(&other) {
            return Err(lonely(other));
        }
        let pet = self.own(user, now)?;
        pet.awake()?;
        let next = pet.visited + VISIT_PAUSE;
        if now < next {
            return Err(say!(
                "Der nächste Besuch geht <t:{next}:R>."
                    | "The next visit is possible <t:{next}:R>."
            ));
        }
        pet.visited = now;
        pet.give(0, 25, -5);
        let mut up = pet.learn(6);
        let guest = pet.label();
        let hours = self.settings.hours;
        let mut host = String::new();
        if let Some(pet) = self.pets.get_mut(&other) {
            pet.settle(now, hours);
            // Schläft das andere Tier, legt sich der Besuch leise daneben.
            pet.give(0, 15, 0);
            up += &pet.learn(3);
            host = pet.label();
        }
        Ok(say!(
            "🏡 {guest} besucht {host}. Beide haben bessere Laune!{up}"
                | "🏡 {guest} visits {host}. Both are in a better mood!{up}"
        ))
    }

    /// Prüft, ob beide Tiere gerade antreten können.
    fn may_compete(&mut self, users: [UserId; 2], now: u64) -> Result<(), String> {
        if !self.settings.contests {
            return Err(say!(
                "Wettbewerbe sind auf diesem Server ausgeschaltet."
                    | "Contests are turned off on this server."
            ));
        }
        let hours = self.settings.hours;
        for user in users {
            let pet = self.pets.get_mut(&user).ok_or_else(|| lonely(user))?;
            pet.settle(now, hours);
            pet.awake()?;
            let next = pet.contest + CONTEST_PAUSE;
            if now < next {
                return Err(say!(
                    "{} verschnauft noch bis <t:{next}:R>." | "{} is resting until <t:{next}:R>.",
                    pet.name
                ));
            }
        }
        Ok(())
    }

    fn compete(
        &mut self,
        users: [UserId; 2],
        skill: usize,
        now: u64,
        rng: &mut impl Rng,
    ) -> Result<String, String> {
        self.may_compete(users, now)?;
        let (_, emoji, _, contest) = SKILLS[skill % SKILLS.len()];
        let scores = users.map(|user| {
            let force = self.pets.get(&user).map_or(0, |p| p.force(skill));
            // Glück entscheidet mit, damit auch Neue eine Chance haben.
            force + rng.random_range(0..=40)
        });
        let first = match scores[0].cmp(&scores[1]) {
            std::cmp::Ordering::Equal => rng.random_bool(0.5),
            order => order.is_gt(),
        };
        let winner = users[usize::from(!first)];
        let mut lines = vec![];
        for (user, score) in users.into_iter().zip(scores) {
            let Some(pet) = self.pets.get_mut(&user) else {
                continue;
            };
            pet.contest = now;
            pet.give(-3, 8, -8);
            let won = user == winner;
            pet.wins += u32::from(won);
            let up = pet.learn(if won { 12 } else { 6 });
            let medal = if won { "🏆" } else { "🥈" };
            lines.push(format!("{medal} {} · {score}{up}", pet.label()));
        }
        Ok(format!(
            "{emoji} **{}**: <@{}> · <@{}>\n{}",
            either(contest),
            users[0],
            users[1],
            lines.join("\n")
        ))
    }
}

fn lonely(user: UserId) -> String {
    say!("<@{user}> hat noch kein Haustier." | "<@{user}> doesn't have a pet yet.")
}

/// Das eigene Tier für /menu.
pub fn own(bot: &Bot, guild: GuildId, user: UserId) -> Response {
    let shown = bot.store().pets.read(guild, |p| p.card(user, now(), ""));
    shown.unwrap_or_else(|text| response(text, true))
}

pub fn definition() -> CreateCommand {
    let kinds = KINDS.map(|(key, _, name)| (name.0, key));
    let skills = SKILLS.map(|(key, _, name, _)| (name.0, key));
    let name = || text("name", "Wie es heißen soll", MAX_NAME as u16);
    slash("pet", "Kümmert euch um eigene Haustiere")
        .add_option(
            subcommand("adopt", "Holt ein Haustier nach Hause")
                .add_sub_option(choices(text("tier", "Welches Tier", 20), &kinds))
                .add_sub_option(name()),
        )
        .add_option(
            subcommand("show", "Zeigt ein Haustier")
                .add_sub_option(user("Standard: du selbst").required(false)),
        )
        .add_option(subcommand("feed", "Füttert dein Haustier"))
        .add_option(subcommand("play", "Spielt mit deinem Haustier"))
        .add_option(subcommand("sleep", "Lässt dein Haustier schlafen"))
        .add_option(
            subcommand("train", "Trainiert eine Fähigkeit, einmal in der Stunde")
                .add_sub_option(choices(text("uebung", "Was trainiert wird", 20), &skills)),
        )
        .add_option(
            subcommand("visit", "Besucht ein anderes Haustier").add_sub_option(user("Bei wem")),
        )
        .add_option(
            subcommand("compete", "Fordert ein anderes Haustier heraus")
                .add_sub_option(user("Gegen wen"))
                .add_sub_option(choices(text("uebung", "Was gefragt ist", 20), &skills)),
        )
        .add_option(subcommand("top", "Zeigt die erfahrensten Haustiere"))
        .add_option(subcommand("rename", "Gibt einen neuen Namen").add_sub_option(name()))
        .add_option(subcommand("release", "Gibt dein Haustier in gute Hände"))
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let store = &store.pets;
    if let Some(text) = kit::elsewhere(cmd, store.read(guild, |p| p.settings.channel)) {
        return reply(ctx, cmd, text, true).await;
    }
    let (sub, options) = sub_args(cmd.data.options());
    let (own, now) = (cmd.user.id, now());
    let other = user_arg(&options, "mitglied");
    // Für alles, was zwei Tiere braucht.
    let partner = other.filter(|u| !u.bot && u.id != own).map(|u| u.id);
    let skill = str_arg(&options, "uebung");
    let answer = match (sub, partner) {
        ("adopt", _) => {
            let (kind, name) = (str_arg(&options, "tier"), str_arg(&options, "name"));
            store.with(guild, |p| p.adopt(own, kind, name, now))
        }
        ("show", _) => {
            let who = other.map_or(own, |u| u.id);
            let card = store.read(guild, |p| p.card(who, now, ""));
            card.map_err(|text| if who == own { text } else { lonely(who) })
        }
        ("feed" | "play" | "sleep", _) => store.with(guild, |p| p.care(own, sub, now)),
        ("train", _) => store.with(guild, |p| p.train(own, skill, now)),
        ("visit" | "compete", None) => Err(tr("Wähle ein anderes Mitglied.").into()),
        ("visit", Some(other)) => store
            .with(guild, |p| p.visit(own, other, now))
            .map(|text| response(text, false)),
        ("compete", Some(other)) => {
            let skill = SKILLS.iter().position(|(key, ..)| *key == skill);
            let skill = skill.unwrap_or(0);
            store
                .with(guild, |p| p.may_compete([own, other], now))
                .map(|()| challenge(own, other, skill, now))
        }
        ("rename", _) => store.with(guild, |p| {
            let name = clean(str_arg(&options, "name")).ok_or_else(bad_name)?;
            p.own(own, now)?.name = name;
            p.card(own, now, "")
        }),
        ("release", _) => store.read(guild, |p| {
            let pet = p.pets.get(&own).ok_or_else(no_pet)?;
            let text = say!(
                "Willst du {} wirklich abgeben? Level und Fähigkeiten sind dann weg."
                    | "Do you really want to give {} away? Its level and skills will be gone.",
                pet.label()
            );
            let yes = say!("Ja, in gute Hände geben" | "Yes, find it a new home");
            let id = format!("pets:release:{own}:{}", pet.born);
            let yes = button(id, yes, ButtonStyle::Danger);
            Ok(response(text, true).components(rows(vec![yes])))
        }),
        _ => {
            let all = store.read(guild, |p| {
                let all = p.pets.iter().map(|(user, pet)| (*user, pet.xp));
                all.collect()
            });
            let title = say!("🐾 Erfahrenste Haustiere" | "🐾 Most experienced pets");
            Ok(response("", false).embed(embed(title, ranking(all, "XP"))))
        }
    };
    match answer {
        Ok(message) => {
            let message = CreateInteractionResponse::Message(message);
            cmd.create_response(ctx, message).await
        }
        Err(text) => reply(ctx, cmd, text, true).await,
    }
}

/// Die Herausforderung steht ganz in den Schaltflächen und braucht deshalb keinen Speicher.
fn challenge(from: UserId, to: UserId, skill: usize, now: u64) -> Response {
    let until = now + OFFER;
    let (_, emoji, _, contest) = SKILLS[skill % SKILLS.len()];
    let text = say!(
        "{emoji} <@{to}>, <@{from}> fordert dein Haustier heraus: **{}**!"
            | "{emoji} <@{to}>, <@{from}> challenges your pet: **{}**!",
        either(contest)
    );
    let id = |what: &str| format!("pets:{what}:{from}:{to}:{until}:{skill}");
    let buttons = vec![
        button(id("yes"), tr("Annehmen"), ButtonStyle::Success),
        button(id("no"), tr("Ablehnen"), ButtonStyle::Danger),
    ];
    response(text, false)
        .allowed_mentions(CreateAllowedMentions::new().users([to]))
        .components(rows(buttons))
}

/// Was ein Klick bewirkt. `rest` sind die Teile der Kennung hinter `pets`.
fn press(bot: &Bot, guild: GuildId, user: UserId, rest: &[&str], now: u64) -> Answer {
    let store = bot.store();
    let number = |i: usize| rest.get(i).and_then(|p| p.parse::<u64>().ok()).unwrap_or(0);
    let what = rest.first().copied().unwrap_or_default();
    let end = |text: String| response(text, false).components(vec![]);
    if matches!(what, "yes" | "no") {
        let (from, to, own) = (number(1), number(2), user.get());
        // Zurückziehen darf auch, wer gefragt hat.
        if own != to && (what == "yes" || own != from) {
            return Err(say!(
                "Diese Herausforderung ist nicht für dich." | "This challenge is not for you."
            ));
        }
        if what == "no" {
            return Ok(end(say!(
                "Der Wettbewerb fällt aus." | "The contest is called off."
            )));
        }
        if now > number(3) || from == 0 {
            return Err(say!(
                "Diese Herausforderung ist abgelaufen." | "This challenge has expired."
            ));
        }
        let users = [UserId::new(from), user];
        let skill = number(4) as usize;
        let done = store
            .pets
            .with(guild, |p| p.compete(users, skill, now, &mut rand::rng()));
        return done.map(end);
    }
    if number(1) != user.get() {
        return Err(say!(
            "Das ist nicht dein Haustier. Deins zeigt `/pet show`."
                | "That's not your pet. `/pet show` shows yours."
        ));
    }
    store.pets.with(guild, |p| match what {
        "feed" | "play" | "sleep" => p.care(user, what, now),
        "release" => {
            // Eine alte Nachricht darf kein neues Tier weggeben.
            let pet = p.pets.get(&user).filter(|pet| pet.born == number(2));
            let name = pet.map(Pet::label).ok_or_else(no_pet)?;
            p.pets.remove(&user);
            Ok(end(say!(
                "👋 {name} hat ein schönes neues Zuhause gefunden."
                    | "👋 {name} has found a lovely new home."
            )))
        }
        _ => p.card(user, now, ""),
    })
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let rest: Vec<_> = c.data.custom_id.split(':').skip(1).collect();
    match press(bot, guild, c.user.id, &rest, now()) {
        Ok(message) => kit::replace(ctx, c, message).await,
        Err(text) => kit::whisper(ctx, c, text).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: UserId = UserId::new(1);
    const B: UserId = UserId::new(2);
    const G: GuildId = GuildId::new(1);
    const T: u64 = 1_800_000_000;

    fn home() -> Pets {
        let mut p = Pets::default();
        assert!(p.adopt(A, "dog", "Bello", T).is_ok());
        assert!(p.adopt(B, "cat", "Mimi", T).is_ok());
        p
    }

    fn full(pet: &mut Pet) {
        (pet.food, pet.fun, pet.rest) = (FULL, FULL, FULL);
    }

    #[test]
    fn needs_fall_slowly_and_never_below_zero() {
        let mut pet = Pet::new("dog", "Bello".into(), T);
        full(&mut pet);
        pet.settle(T + 24 * HOUR, 48);
        assert_eq!(
            (pet.food, pet.fun, pet.rest),
            (FULL / 2, FULL / 2, FULL / 2)
        );
        pet.settle(T + 1000 * HOUR, 48);
        assert_eq!((pet.food, pet.mood()), (0, 0));
        // Eine Uhr, die zurückgeht, schadet nicht.
        pet.settle(T, 48);
        assert_eq!(pet.at, T + 1000 * HOUR);
    }

    #[test]
    fn looking_often_changes_nothing() {
        let (mut often, mut once) = (Pet::default(), Pet::default());
        for pet in [&mut often, &mut once] {
            full(pet);
            pet.at = T;
        }
        for minute in 1..=600 {
            often.settle(T + minute * 60, 48);
        }
        once.settle(T + 600 * 60, 48);
        assert!(
            often.food.abs_diff(once.food) <= PERCENT,
            "{} {}",
            often.food,
            once.food
        );
    }

    #[test]
    fn sleep_restores_strength() {
        let mut p = home();
        assert!(p.care(A, "sleep", T).is_ok());
        assert!(p.care(A, "feed", T + 60).is_err() && p.care(A, "sleep", T + 60).is_err());
        assert!(p.train(A, "speed", T + 60).is_err());
        let pet = p.own(A, T + NAP).unwrap();
        assert_eq!((pet.rest, pet.asleep), (FULL, 0));
        assert!(p.care(A, "sleep", T + NAP).is_err());
        assert!(p.care(A, "feed", T + NAP).is_ok());
        // Wer lange wegbleibt, findet es trotzdem wieder müde vor.
        let mut p = home();
        assert!(p.care(A, "sleep", T).is_ok());
        assert_eq!(p.own(A, T + NAP + 24 * HOUR).unwrap().rest, FULL / 2);
    }

    #[test]
    fn caring_has_natural_limits() {
        let mut p = home();
        let fed = (0..20).filter(|_| p.care(A, "feed", T).is_ok()).count();
        assert_eq!(fed, 1);
        let played = (0..20).filter(|_| p.care(A, "play", T).is_ok()).count();
        assert!((1..=4).contains(&played), "{played}");
        assert!(p.train(A, "wit", T).is_ok());
        assert!(p.train(A, "wit", T + 60).is_err());
        assert!(p.train(A, "fliegen", T + HOUR).is_err());
        assert!(p.train(UserId::new(9), "wit", T).is_err());
        assert!(p.pets[&A].skills[2] > 0 && p.pets[&A].xp > 10);
    }

    #[test]
    fn names_stay_harmless() {
        assert_eq!(clean(" <@1> **Bello** "), Some("1 Bello".into()));
        assert_eq!(clean("discord.gg/x"), Some("discordggx".into()));
        assert_eq!(clean("***"), None);
        assert_eq!(clean(&"a".repeat(99)).unwrap().len(), MAX_NAME);
        let mut p = Pets::default();
        assert!(p.adopt(A, "dog", "``", T).is_err());
        assert!(p.adopt(A, "wal", "Willi", T).is_err());
        assert!(p.adopt(A, "dog", "Bello", T).is_ok());
        assert!(p.adopt(A, "cat", "Mimi", T).is_err());
    }

    #[test]
    fn visits_and_contests_need_a_break() {
        let rng = &mut rand::rng();
        let mut p = home();
        let before = p.pets[&B].fun;
        assert!(p.visit(A, B, T).is_ok());
        assert!(p.pets[&B].fun > before);
        assert!(p.visit(A, B, T + 60).is_err() && p.visit(A, UserId::new(9), T).is_err());
        assert!(p.compete([A, B], 1, T, rng).is_ok());
        assert!(p.compete([B, A], 1, T + 60, rng).is_err());
        assert_eq!(p.pets[&A].wins + p.pets[&B].wins, 1);
        // Training zahlt sich aus, entscheidet aber nicht allein.
        p.pets.get_mut(&A).unwrap().skills[0] = 8;
        for i in 1..=300 {
            for user in [A, B] {
                full(p.pets.get_mut(&user).unwrap());
                p.pets.get_mut(&user).unwrap().xp = 0;
            }
            assert!(p.compete([A, B], 0, T + i * HOUR, rng).is_ok());
        }
        assert!(p.pets[&A].wins > p.pets[&B].wins && p.pets[&B].wins > 0);
        p.settings.contests = false;
        assert!(p.may_compete([A, B], T + 999 * HOUR).is_err());
    }

    #[test]
    fn only_the_right_person_presses() {
        let bot = Bot::for_test(&["pets"]);
        let store = bot.store();
        store.pets.with(G, |p| *p = home());
        let click = |user, id: &str, now| {
            let rest: Vec<_> = id.split(':').collect();
            press(&bot, G, user, &rest, now)
        };
        assert!(click(B, "feed:1", T).is_err() && click(A, "feed:1", T).is_ok());
        assert!(click(A, "", T).is_err() && click(A, "look:1", T).is_ok());
        let offer = format!("yes:1:2:{}:9", T + 5);
        assert!(click(A, &offer, T).is_err() && click(B, &offer, T + 6).is_err());
        assert!(click(B, &offer, T).is_ok() && click(B, &offer, T).is_err());
        assert!(click(A, "release:1:5", T).is_err());
        assert!(click(A, &format!("release:1:{T}"), T).is_ok());
        assert!(store
            .pets
            .read(G, |p| p.people() == [B] && p.about(A).is_empty()));
        store.pets.with(G, |p| p.forget(B, false));
        assert!(store.pets.read(G, |p| p.pets.is_empty()));
    }

    #[test]
    fn levels_and_old_data() {
        assert_eq!(level(34).0, 1);
        assert_eq!(level(35), (2, 0, need(2)));
        assert_eq!(level(u64::MAX).0, MAX_LEVEL);
        let p: Pets = serde_json::from_str(r#"{"pets": {"1": {"name": "Alt"}}}"#).unwrap();
        assert!(p.settings == Form::default() && p.card(A, T, "").is_ok());
    }
}
