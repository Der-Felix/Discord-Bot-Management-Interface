//! Abenteuer: ein kleines Rollenspiel mit Kämpfen, Ausrüstung und einem Gegner am Tag, den
//! der ganze Server zusammen besiegt.

use crate::discord::tr;
use std::collections::HashMap;

use rand::{seq::IndexedRandom, Rng};
use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context,
    CreateAllowedMentions, CreateCommand, CreateInteractionResponse, GuildId, UserId,
};

use super::{
    economy::reward,
    kit::{
        self, bar, button, choices, either, embed, make_room, now, ranking, response, rows, text,
        user, user_arg, Both, Guilds, Response, GREEN, RED, YELLOW,
    },
    privacy::Personal,
    reply,
    settings::Places,
    slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

const DAY: u64 = 86_400;
const HOUR: u64 = 3600;
/// So viele Mitglieder je Server haben eine Figur. Danach fällt heraus, wer am längsten
/// nicht gespielt hat.
const MAX_HEROES: usize = 20_000;
const MAX_LEVEL: u32 = 50;
const ENERGY: u64 = 10;
/// Höchste Stufe für Waffe und Rüstung.
const MAX_GEAR: u8 = 10;
const MAX_POTIONS: u8 = 5;
const POTION: u64 = 25;
/// So viele Runden Pause braucht die Fähigkeit.
const PAUSE: u8 = 3;
/// Was der Wechsel der Klasse kostet.
const NEW_CLASS: u64 = 100;
/// So oft darf jeder am Tag gegen den Tagesgegner antreten.
const STRIKES: u8 = 3;
/// Wer so lange nichts getan hat, zählt nicht mehr für dessen Stärke.
const ACTIVE: u64 = 3 * DAY;
const DUEL_PAUSE: u64 = 600;
const DUEL_OFFER: u64 = 600;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Class {
    #[default]
    Warrior,
    Mage,
    Ranger,
    Healer,
}

struct Kind {
    class: Class,
    key: &'static str,
    emoji: &'static str,
    name: Both,
    skill: Both,
    about: Both,
    health: u32,
    attack: u32,
    defence: u32,
}

const CLASSES: [Kind; 4] = [
    Kind {
        class: Class::Warrior,
        key: "warrior",
        emoji: "🛡️",
        name: ("Krieger", "Warrior"),
        skill: ("Schildstoß", "Shield bash"),
        about: (
            "trifft hart und halbiert den nächsten Treffer",
            "hits hard and halves the next blow",
        ),
        health: 70,
        attack: 12,
        defence: 6,
    },
    Kind {
        class: Class::Mage,
        key: "mage",
        emoji: "🔮",
        name: ("Magier", "Mage"),
        skill: ("Feuerball", "Fireball"),
        about: (
            "macht mehr als doppelten Schaden",
            "deals more than double damage",
        ),
        health: 50,
        attack: 14,
        defence: 2,
    },
    Kind {
        class: Class::Ranger,
        key: "ranger",
        emoji: "🏹",
        name: ("Waldläufer", "Ranger"),
        skill: ("Doppelschuss", "Double shot"),
        about: ("schießt zweimal hintereinander", "shoots twice in a row"),
        health: 58,
        attack: 13,
        defence: 4,
    },
    Kind {
        class: Class::Healer,
        key: "healer",
        emoji: "✨",
        name: ("Heiler", "Healer"),
        skill: ("Heilendes Licht", "Healing light"),
        about: (
            "macht Schaden und heilt etwas",
            "deals damage and heals a little",
        ),
        health: 62,
        attack: 11,
        defence: 4,
    },
];

impl Class {
    fn kind(self) -> &'static Kind {
        let found = CLASSES.iter().find(|k| k.class == self);
        found.unwrap_or(&CLASSES[0])
    }

    fn parse(key: &str) -> Option<Self> {
        CLASSES.iter().find(|k| k.key == key).map(|k| k.class)
    }

    fn label(self) -> String {
        let kind = self.kind();
        format!("{} {}", kind.emoji, either(kind.name))
    }
}

/// Position ist die gespeicherte Kennung, neue nur hinten anfügen.
const MONSTERS: [(&str, Both); 14] = [
    ("🐀", ("Riesenratte", "Giant rat")),
    ("🦇", ("Höhlenfledermaus", "Cave bat")),
    ("🐺", ("Schattenwolf", "Shadow wolf")),
    ("🕷️", ("Kellerspinne", "Cellar spider")),
    ("🐗", ("Wildschwein mit Laune", "Moody boar")),
    ("👺", ("Kobold", "Goblin")),
    ("🧟", ("Müder Zombie", "Tired zombie")),
    ("🗿", ("Steingolem", "Stone golem")),
    ("🌵", ("Laufender Kaktus", "Walking cactus")),
    ("🦂", ("Wüstenskorpion", "Desert scorpion")),
    ("👻", ("Klappergeist", "Rattling ghost")),
    ("🧌", ("Brückentroll", "Bridge troll")),
    ("🦑", ("Tiefseekrake", "Deep sea kraken")),
    ("🐍", ("Sumpfschlange", "Swamp snake")),
];

const BOSSES: [(&str, Both); 7] = [
    ("🐲", ("Glutdrache Fauch", "Ember dragon Huff")),
    ("🦣", ("Eismammut Grummel", "Ice mammoth Grumble")),
    ("🧛", ("Graf Zahnweh", "Count Toothache")),
    ("🐙", ("Tintenfürst Oktavius", "Ink lord Octavius")),
    ("🤖", ("Rostkoloss XR-7", "Rust colossus XR-7")),
    ("🌪️", ("Sturmgeist Böe", "Storm spirit Gust")),
    ("🦖", ("Urzeitechse Knirsch", "Ancient lizard Crunch")),
];

const PLACES: [Both; 8] = [
    ("im Nebelwald", "in the misty forest"),
    ("in einer alten Mine", "in an old mine"),
    ("am Fuß des Vulkans", "at the foot of the volcano"),
    ("in den Ruinen", "in the ruins"),
    ("im verlassenen Turm", "in the abandoned tower"),
    ("am Kristallsee", "by the crystal lake"),
    ("auf der Hochebene", "on the high plain"),
    ("im Kanal unter der Stadt", "in the tunnels below the city"),
];

const WEAPONS: [Both; 11] = [
    ("Stabiler Ast", "Sturdy branch"),
    ("Holzwaffe", "Wooden weapon"),
    ("Bronzewaffe", "Bronze weapon"),
    ("Eisenwaffe", "Iron weapon"),
    ("Stahlwaffe", "Steel weapon"),
    ("Silberwaffe", "Silver weapon"),
    ("Mondsteinwaffe", "Moonstone weapon"),
    ("Kristallwaffe", "Crystal weapon"),
    ("Drachenwaffe", "Dragon weapon"),
    ("Sternenwaffe", "Star weapon"),
    ("Legendäre Waffe", "Legendary weapon"),
];

const ARMOURS: [Both; 11] = [
    ("Alter Pullover", "Old jumper"),
    ("Stoffrüstung", "Cloth armour"),
    ("Lederrüstung", "Leather armour"),
    ("Nietenrüstung", "Studded armour"),
    ("Kettenhemd", "Chain mail"),
    ("Eisenrüstung", "Iron armour"),
    ("Stahlrüstung", "Steel armour"),
    ("Mondsteinrüstung", "Moonstone armour"),
    ("Drachenrüstung", "Dragon armour"),
    ("Sternenrüstung", "Star armour"),
    ("Legendäre Rüstung", "Legendary armour"),
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Fight {
    monster: usize,
    level: u32,
    health: u32,
    /// Runden, bis die Fähigkeit wieder geht.
    wait: u8,
    /// In der letzten Runde abgewehrt, der nächste Angriff trifft härter.
    ready: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Hero {
    class: Class,
    xp: u64,
    gold: u64,
    /// Leben zum Zeitpunkt `at`. Seitdem heilt es von selbst.
    health: u32,
    at: u64,
    /// Bis hierhin ist die Energie verbraucht.
    used: u64,
    weapon: u8,
    armour: u8,
    potions: u8,
    fight: Option<Fight>,
    /// Laufende Nummer der Kämpfe. Schaltflächen eines alten gelten nicht mehr.
    fights: u32,
    wins: u32,
    duels: u32,
    duel_at: u64,
    /// Tag, Schaden und Versuche beim Tagesgegner.
    boss_day: u64,
    damage: u64,
    strikes: u8,
    seen: u64,
}

/// XP von einem Level zum nächsten.
fn need(level: u32) -> u64 {
    let level = u64::from(level);
    40 * level + 10 * level * level
}

/// Level, XP darin und XP bis zum nächsten.
fn level(xp: u64) -> (u32, u64, u64) {
    let (mut level, mut left) = (1, xp);
    while level < MAX_LEVEL && left >= need(level) {
        left -= need(level);
        level += 1;
    }
    (level, left, need(level))
}

/// Schaden eines Treffers. Verteidigung dämpft, macht aber nie unverwundbar.
fn blow(attack: u32, defence: u32, percent: u32, rng: &mut impl Rng) -> u32 {
    let roll = rng.random_range(80..=120) * percent;
    (attack * roll / 10_000 * 50 / (50 + defence)).max(1)
}

/// Werte einer Figur auf einem Level.
#[derive(Clone, Copy)]
struct Power {
    class: Class,
    health: u32,
    attack: u32,
    defence: u32,
}

impl Power {
    /// Einfacher Angriff, manchmal ein besonders guter.
    fn hit(&self, defence: u32, percent: u32, rng: &mut impl Rng) -> (u32, bool) {
        let chance = if self.class == Class::Ranger {
            0.25
        } else {
            0.1
        };
        let lucky = rng.random_bool(chance);
        let percent = if lucky { percent * 3 / 2 } else { percent };
        (blow(self.attack, defence, percent, rng), lucky)
    }

    /// Schaden und Heilung der Fähigkeit.
    fn skill(&self, defence: u32, rng: &mut impl Rng) -> (u32, u32) {
        let mut hit = |percent| blow(self.attack, defence, percent, rng);
        match self.class {
            Class::Warrior => (hit(140), 0),
            Class::Mage => (hit(230), 0),
            Class::Ranger => (hit(100) + hit(100), 0),
            Class::Healer => (hit(110), self.health / 8),
        }
    }
}

struct Monster {
    health: u32,
    attack: u32,
    defence: u32,
}

fn monster(level: u32) -> Monster {
    Monster {
        health: 32 + 9 * level,
        attack: 8 + 2 * level,
        defence: 2 + level / 2,
    }
}

impl Hero {
    fn new(class: Class, now: u64) -> Self {
        let mut new = Self {
            class,
            potions: 1,
            gold: 20,
            at: now,
            ..Self::default()
        };
        new.health = new.power().health;
        new
    }

    fn level(&self) -> u32 {
        level(self.xp).0
    }

    fn power_at(&self, level: u32) -> Power {
        let kind = self.class.kind();
        Power {
            class: self.class,
            health: kind.health + 10 * level,
            attack: kind.attack + 2 * level + 3 * u32::from(self.weapon),
            defence: kind.defence + level / 2 + 2 * u32::from(self.armour),
        }
    }

    fn power(&self) -> Power {
        self.power_at(self.level())
    }

    /// Leben jetzt. Außerhalb eines Kampfs heilt es in einer Stunde ganz.
    fn health(&self, now: u64) -> u32 {
        let max = self.power().health;
        if self.fight.is_some() {
            return self.health.min(max);
        }
        let hours = now.saturating_sub(self.at).min(HOUR);
        let healed = u64::from(max) * hours / HOUR;
        (self.health + healed as u32).min(max)
    }

    fn set_health(&mut self, health: u32, now: u64) {
        self.health = health.min(self.power().health);
        self.at = now;
    }

    fn energy(&self, now: u64, pace: u64) -> u64 {
        (now.saturating_sub(self.used) / pace).min(ENERGY)
    }

    /// Verbraucht einen Punkt, sonst der Zeitpunkt des nächsten.
    fn tire(&mut self, now: u64, pace: u64) -> Result<(), u64> {
        if self.energy(now, pace) == 0 {
            return Err(self.used + pace);
        }
        self.used = self.used.max(now.saturating_sub(ENERGY * pace)) + pace;
        Ok(())
    }

    /// Schreibt XP gut. Ein Aufstieg heilt ganz und liefert die Meldung dazu.
    fn learn(&mut self, xp: u64, now: u64) -> String {
        let before = self.level();
        self.xp = self.xp.saturating_add(xp);
        let level = self.level();
        if level == before {
            return String::new();
        }
        self.set_health(u32::MAX, now);
        say!(
            "\n🎉 **Level {level}!** Du bist wieder ganz gesund."
                | "\n🎉 **Level {level}!** You are fully healed."
        )
    }

    /// Preis der nächsten Stufe, `None` bei der besten Ausrüstung.
    fn price(tier: u8) -> Option<u64> {
        let next = u64::from(tier) + 1;
        (tier < MAX_GEAR).then_some(50 * next * next)
    }

    /// Beginnt neu zu zählen, wenn ein neuer Tag ist.
    fn today(&mut self, day: u64) {
        if self.boss_day != day {
            self.boss_day = day;
            self.damage = 0;
            self.strikes = 0;
        }
    }
}

/// Der Gegner eines Tages.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Boss {
    day: u64,
    health: u64,
    max: u64,
}

/// Was das Team einstellt.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    /// Nur dort lässt sich spielen.
    channel: Option<ChannelId>,
    /// So viele Minuten dauert ein Punkt Energie.
    minutes: u64,
    /// Stärke des Tagesgegners in Prozent.
    boss: u64,
    duels: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            channel: None,
            minutes: 10,
            boss: 100,
            duels: true,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Adventure {
    settings: Form,
    boss: Boss,
    heroes: HashMap<UserId, Hero>,
}

pub type Data = Guilds<Adventure>;

pub fn form(store: &Store, guild: GuildId) -> Form {
    store.adventure.read(guild, |a| a.settings.clone())
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    places.channel(form.channel)?;
    if !(1..=60).contains(&form.minutes) {
        return Err(say!(
            "Ein Punkt Energie braucht 1 bis 60 Minuten."
                | "One point of energy takes 1 to 60 minutes."
        ));
    }
    if !(50..=300).contains(&form.boss) {
        return Err(say!(
            "Der Gegner des Tages kann 50 bis 300 Prozent stark sein."
                | "The boss of the day can have a strength of 50 to 300 percent."
        ));
    }
    store.adventure.with(guild, |a| a.settings = form);
    Ok(())
}

impl Personal for Adventure {
    fn about(&self, user: UserId) -> Vec<String> {
        let own = self.heroes.get(&user).into_iter();
        own.map(|h| {
            say!(
                "Abenteuer: {} auf Level {}, {} Gold, {} Siege, {} gewonnene Duelle"
                    | "Adventure: {} at level {}, {} gold, {} wins, {} duels won",
                either(h.class.kind().name),
                h.level(),
                h.gold,
                h.wins,
                h.duels
            )
        })
        .collect()
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.heroes.remove(&user);
    }

    fn people(&self) -> Vec<UserId> {
        self.heroes.keys().copied().collect()
    }
}

/// Neue Nachricht oder der Grund, warum es nicht geht.
type Answer = Result<Response, String>;

fn no_hero() -> String {
    say!(
        "Du hast noch keine Figur. Mit `/adventure start` geht es los."
            | "You don't have a character yet. `/adventure start` gets you going."
    )
}

/// Tag in deutscher Zeit, seit 1970 gezählt.
fn day(now: u64) -> u64 {
    now.saturating_add_signed(kit::berlin(now)) / DAY
}

impl Adventure {
    fn pace(&self) -> u64 {
        self.settings.minutes.max(1) * 60
    }

    fn hero(&mut self, user: UserId, now: u64) -> Result<&mut Hero, String> {
        let hero = self.heroes.get_mut(&user).ok_or_else(no_hero)?;
        hero.seen = now;
        Ok(hero)
    }

    fn start(&mut self, user: UserId, class: Class, now: u64) -> Answer {
        if let Ok(hero) = self.hero(user, now) {
            if hero.class == class {
                return Err(say!(
                    "Das bist du schon. `/adventure hero` zeigt deine Figur."
                        | "You already are one. `/adventure hero` shows your character."
                ));
            }
            if hero.fight.is_some() {
                return Err(say!(
                    "Bring erst deinen Kampf zu Ende." | "Finish your fight first."
                ));
            }
            let Some(left) = hero.gold.checked_sub(NEW_CLASS) else {
                return Err(say!(
                    "Ein Wechsel der Klasse kostet {NEW_CLASS} Gold, du hast {}."
                        | "Changing your class costs {NEW_CLASS} gold, you have {}.",
                    hero.gold
                ));
            };
            hero.gold = left;
            let health = hero.health(now);
            hero.class = class;
            hero.set_health(health, now);
        } else {
            make_room(&mut self.heroes, user, MAX_HEROES, |h| h.seen);
            let hero = self.heroes.entry(user).or_insert(Hero::new(class, now));
            hero.seen = now;
        }
        self.card(user, now)
    }

    /// Die Figur mit allen Werten.
    fn card(&self, user: UserId, now: u64) -> Answer {
        let hero = self.heroes.get(&user).ok_or_else(no_hero)?;
        let power = hero.power();
        let (level, inside, next) = level(hero.xp);
        let health = hero.health(now);
        let energy = hero.energy(now, self.pace());
        let kind = hero.class.kind();
        let progress = match level {
            MAX_LEVEL => say!("Höchstes Level erreicht" | "Highest level reached"),
            _ => format!("`{}` {inside}/{next} XP", bar(inside, next)),
        };
        let body = say!(
            "<@{user}> · {} · Level **{level}**\n{progress}\n\n❤️ `{}` {health}/{}\n⚡ {energy}/{ENERGY} Energie\n⚔️ Angriff {} · 🛡️ Verteidigung {}\n💰 {} Gold · 🧪 {} Tränke\n\n**{}**: {}"
                | "<@{user}> · {} · Level **{level}**\n{progress}\n\n❤️ `{}` {health}/{}\n⚡ {energy}/{ENERGY} energy\n⚔️ Attack {} · 🛡️ Defence {}\n💰 {} gold · 🧪 {} potions\n\n**{}**: {}",
            hero.class.label(),
            bar(health.into(), power.health.into()),
            power.health,
            power.attack,
            power.defence,
            hero.gold,
            hero.potions,
            either(kind.skill),
            either(kind.about)
        );
        let id = |what: &str| format!("adventure:{what}:{user}");
        let drink = say!("Trank trinken" | "Drink a potion");
        let full = hero.potions == 0 || health == power.health || hero.fight.is_some();
        let buttons = vec![
            button(
                id("explore"),
                say!("Erkunden" | "Explore"),
                ButtonStyle::Primary,
            ),
            button(id("shop"), say!("Laden" | "Shop"), ButtonStyle::Secondary),
            button(id("drink"), drink, ButtonStyle::Success).disabled(full),
        ];
        let gear = say!(
            "{}\n{}\n{} Siege · {} Duelle" | "{}\n{}\n{} wins · {} duels",
            either(WEAPONS[usize::from(hero.weapon.min(MAX_GEAR))]),
            either(ARMOURS[usize::from(hero.armour.min(MAX_GEAR))]),
            hero.wins,
            hero.duels
        );
        let e = embed(say!("🗺️ Abenteuer" | "🗺️ Adventure"), body);
        let e = e.field(say!("Ausrüstung" | "Equipment"), gear, false);
        Ok(response("", false).embed(e).components(rows(buttons)))
    }

    /// Schickt die Figur los. Läuft noch ein Kampf, geht der weiter.
    fn explore(&mut self, user: UserId, now: u64, rng: &mut impl Rng) -> Answer {
        let pace = self.pace();
        let hero = self.hero(user, now)?;
        if hero.fight.is_some() {
            let going = say!("Der Kampf läuft noch." | "The fight is still going.");
            return Ok(battle(user, hero, now, &going));
        }
        hero.tire(now, pace).map_err(|next| {
            say!(
                "Du bist erschöpft. Neue Energie gibt es <t:{next}:R>."
                    | "You are exhausted. New energy arrives <t:{next}:R>."
            )
        })?;
        let place = either(PLACES.choose(rng).copied().unwrap_or(PLACES[0]));
        let level = hero.level();
        let grow = u64::from(level);
        let text = match rng.random_range(0..100) {
            0..60 => {
                let own = hero.health(now);
                hero.set_health(own, now);
                let level = (level + rng.random_range(0..=2)).saturating_sub(1).max(1);
                hero.fights = hero.fights.wrapping_add(1);
                hero.fight = Some(Fight {
                    monster: rng.random_range(0..MONSTERS.len()),
                    level,
                    health: monster(level).health,
                    ..Fight::default()
                });
                let text = say!("Du bist {place}." | "You are {place}.");
                return Ok(battle(user, hero, now, &text));
            }
            60..75 => {
                let gold = 8 + 3 * grow + rng.random_range(0..=5 + grow);
                hero.gold += gold;
                say!(
                    "📦 Du findest {place} eine Truhe mit **{gold}** Gold."
                        | "📦 You find a chest with **{gold}** gold {place}."
                )
            }
            75..85 if hero.potions < MAX_POTIONS => {
                hero.potions += 1;
                say!(
                    "🧪 Jemand hat {place} einen Trank vergessen. Er gehört jetzt dir."
                        | "🧪 Someone left a potion {place}. It's yours now."
                )
            }
            75..92 => {
                hero.set_health(u32::MAX, now);
                say!(
                    "⛲ Du trinkst {place} aus einer Quelle und bist wieder ganz gesund."
                        | "⛲ You drink from a spring {place} and are fully healed."
                )
            }
            _ => {
                let xp = 6 + 3 * grow;
                let up = hero.learn(xp, now);
                say!(
                    "📜 Du triffst {place} eine alte Abenteurerin. Ihre Geschichten bringen dir **{xp}** XP.{up}"
                        | "📜 You meet an old adventurer {place}. Her stories teach you **{xp}** XP.{up}"
                )
            }
        };
        Ok(after(user, hero, now, pace, &text, YELLOW))
    }

    /// Eine Runde im Kampf.
    fn fight(
        &mut self,
        user: UserId,
        number: u32,
        what: &str,
        now: u64,
        rng: &mut impl Rng,
    ) -> Answer {
        let pace = self.pace();
        let hero = self.hero(user, now)?;
        let over = || say!("Dieser Kampf ist schon vorbei." | "This fight is already over.");
        let mut fight = match hero.fight.clone() {
            Some(fight) if hero.fights == number => fight,
            _ => return Err(over()),
        };
        let power = hero.power();
        let enemy = monster(fight.level);
        let name = MONSTERS[fight.monster % MONSTERS.len()];
        let name = format!("{} {}", name.0, either(name.1));
        let mut own = hero.health.min(power.health);
        // So viel vom nächsten Treffer kommt an, in Prozent.
        let mut open = 100;
        let boost = if fight.ready { 150 } else { 100 };
        let mut damage = 0;
        let mut text = match what {
            "flee" => {
                hero.fight = None;
                hero.set_health(own, now);
                let text = say!(
                    "🏃 Du läufst weg. {name} schaut dir verdutzt nach."
                        | "🏃 You run away. {name} looks puzzled."
                );
                return Ok(after(user, hero, now, pace, &text, YELLOW));
            }
            "skill" if fight.wait > 0 => {
                return Err(say!(
                    "Deine Fähigkeit braucht noch {} Runden." | "Your skill needs {} more turns.",
                    fight.wait
                ));
            }
            "skill" => {
                let (hit, healed) = power.skill(enemy.defence, rng);
                damage = hit * boost / 100;
                own = (own + healed).min(power.health);
                // Gleich zählt diese Runde mit herunter.
                fight.wait = PAUSE + 1;
                if hero.class == Class::Warrior {
                    open = 50;
                }
                let skill = either(hero.class.kind().skill);
                match healed {
                    0 => say!(
                        "💫 {skill}: **{damage}** Schaden." | "💫 {skill}: **{damage}** damage."
                    ),
                    _ => say!(
                        "💫 {skill}: **{damage}** Schaden, **{healed}** geheilt."
                            | "💫 {skill}: **{damage}** damage, **{healed}** healed."
                    ),
                }
            }
            "guard" => {
                open = 25;
                say!("🛡️ Du wehrst ab und holst aus." | "🛡️ You block and get ready to strike.")
            }
            "potion" => {
                hero.potions = hero.potions.checked_sub(1).ok_or_else(|| {
                    say!("Du hast keinen Trank mehr." | "You have no potions left.")
                })?;
                own = (own + power.health / 2).min(power.health);
                say!("🧪 Der Trank wirkt." | "🧪 The potion works.")
            }
            "hit" => {
                let (hit, lucky) = power.hit(enemy.defence, boost, rng);
                damage = hit;
                match lucky {
                    true => say!(
                        "⚔️ Volltreffer! **{damage}** Schaden."
                            | "⚔️ Critical hit! **{damage}** damage."
                    ),
                    false => say!(
                        "⚔️ Du triffst: **{damage}** Schaden." | "⚔️ You hit: **{damage}** damage."
                    ),
                }
            }
            _ => return Err(over()),
        };
        fight.wait = fight.wait.saturating_sub(1);
        fight.ready = what == "guard" || fight.ready && damage == 0;
        fight.health = fight.health.saturating_sub(damage);
        let grow = u64::from(fight.level);
        if fight.health == 0 {
            hero.fight = None;
            hero.set_health(own, now);
            hero.wins = hero.wins.saturating_add(1);
            let gold = 5 + 2 * grow + rng.random_range(0..=3 + grow);
            let xp = 10 + 5 * grow;
            hero.gold += gold;
            text += &say!(
                "\n🏆 {name} ist besiegt! **{xp}** XP und **{gold}** Gold."
                    | "\n🏆 {name} is defeated! **{xp}** XP and **{gold}** gold."
            );
            if hero.potions < MAX_POTIONS && rng.random_bool(0.15) {
                hero.potions += 1;
                text += &say!("\n🧪 Dazu ein Trank." | "\n🧪 And a potion.");
            }
            text += &hero.learn(xp, now);
            return Ok(after(user, hero, now, pace, &text, GREEN));
        }
        let hit = (blow(enemy.attack, power.defence, 100, rng) * open / 100).max(1);
        own = own.saturating_sub(hit);
        text += &say!(
            "\n💢 {name} trifft dich: **{hit}** Schaden."
                | "\n💢 {name} hits you: **{hit}** damage."
        );
        if own == 0 {
            // Niemand stirbt, es kostet nur etwas Gold.
            let lost = hero.gold / 10;
            hero.gold -= lost;
            hero.fight = None;
            hero.set_health(power.health / 4, now);
            text += &say!(
                "\n😵 Du wachst im Gasthaus auf. **{lost}** Gold sind weg, sonst geht es dir gut."
                    | "\n😵 You wake up at the inn. **{lost}** gold are gone, otherwise you are fine."
            );
            return Ok(after(user, hero, now, pace, &text, RED));
        }
        hero.set_health(own, now);
        hero.fight = Some(fight);
        Ok(battle(user, hero, now, &text))
    }

    fn drink(&mut self, user: UserId, now: u64) -> Answer {
        let hero = self.hero(user, now)?;
        let (own, max) = (hero.health(now), hero.power().health);
        if hero.potions == 0 || own == max || hero.fight.is_some() {
            return Err(say!(
                "Gerade brauchst du keinen Trank oder hast keinen."
                    | "You don't need a potion right now, or you have none."
            ));
        }
        hero.potions -= 1;
        hero.set_health(own + max / 2, now);
        self.card(user, now)
    }

    fn shop(&self, user: UserId, note: &str) -> Answer {
        let hero = self.heroes.get(&user).ok_or_else(no_hero)?;
        let offer = |names: &[Both; 11], tier: u8| {
            let next = Hero::price(tier).zip(names.get(usize::from(tier) + 1));
            match next {
                Some((price, name)) => {
                    say!(
                        "{} für **{price}** Gold" | "{} for **{price}** gold",
                        either(*name)
                    )
                }
                None => say!("schon das Beste" | "already the best"),
            }
        };
        let body = say!(
            "<@{user}> hat **{}** Gold.\n\n⚔️ Waffe: {}\n🛡️ Rüstung: {}\n🧪 Trank: **{POTION}** Gold ({} von {MAX_POTIONS})\n\n{note}"
                | "<@{user}> has **{}** gold.\n\n⚔️ Weapon: {}\n🛡️ Armour: {}\n🧪 Potion: **{POTION}** gold ({} of {MAX_POTIONS})\n\n{note}",
            hero.gold,
            offer(&WEAPONS, hero.weapon),
            offer(&ARMOURS, hero.armour),
            hero.potions
        );
        let poor = |price: Option<u64>| price.is_none_or(|p| p > hero.gold);
        let id = |what: &str| format!("adventure:{what}:{user}");
        let style = ButtonStyle::Primary;
        let buttons = vec![
            button(id("weapon"), say!("Waffe" | "Weapon"), style)
                .disabled(poor(Hero::price(hero.weapon))),
            button(id("armour"), say!("Rüstung" | "Armour"), style)
                .disabled(poor(Hero::price(hero.armour))),
            button(id("potion"), say!("Trank" | "Potion"), style)
                .disabled(hero.potions >= MAX_POTIONS || hero.gold < POTION),
            button(
                id("hero"),
                say!("Meine Figur" | "My character"),
                ButtonStyle::Secondary,
            ),
        ];
        Ok(response("", false)
            .embed(embed(say!("🏪 Laden" | "🏪 Shop"), body.trim()))
            .components(rows(buttons)))
    }

    fn buy(&mut self, user: UserId, what: &str, now: u64) -> Answer {
        let hero = self.hero(user, now)?;
        let price = match what {
            "weapon" => Hero::price(hero.weapon),
            "armour" => Hero::price(hero.armour),
            _ => (hero.potions < MAX_POTIONS).then_some(POTION),
        };
        let left = price.and_then(|p| hero.gold.checked_sub(p));
        let Some(left) = left else {
            return Err(say!(
                "Dafür reicht dein Gold nicht, oder mehr davon geht nicht."
                    | "You can't afford that, or you can't have more of it."
            ));
        };
        hero.gold = left;
        match what {
            "weapon" => hero.weapon += 1,
            "armour" => hero.armour += 1,
            _ => hero.potions += 1,
        }
        self.shop(user, &say!("✅ Gekauft." | "✅ Bought."))
    }

    /// Der Gegner von heute. Er wird stärker, je mehr zuletzt gespielt haben.
    fn wake_boss(&mut self, now: u64) {
        let day = day(now);
        if self.boss.day == day {
            return;
        }
        let active = self.heroes.values();
        let active = active.filter(|h| now.saturating_sub(h.seen) < ACTIVE);
        let force: u64 = active.map(|h| u64::from(h.power().attack)).sum();
        let max = (force * 2 * self.settings.boss / 100).max(30);
        self.boss = Boss {
            day,
            health: max,
            max,
        };
    }

    /// Alle, die heute schon gegen ihn gekämpft haben, die Stärksten zuerst.
    fn strikers(&self) -> Vec<(UserId, u64)> {
        let all = self.heroes.iter();
        let mut all: Vec<_> = all
            .filter(|(_, h)| h.boss_day == self.boss.day && h.damage > 0)
            .map(|(user, h)| (*user, h.damage))
            .collect();
        all.sort_by_key(|(user, n)| (std::cmp::Reverse(*n), *user));
        all
    }

    fn boss(&mut self, now: u64, note: &str) -> Response {
        self.wake_boss(now);
        let boss = &self.boss;
        let kind = BOSSES[(boss.day % BOSSES.len() as u64) as usize];
        let strikers = self.strikers();
        let count = strikers.len();
        let state = match boss.health {
            0 => say!(
                "🏆 Besiegt von {count} Mitgliedern! Morgen kommt der nächste."
                    | "🏆 Defeated by {count} members! The next one arrives tomorrow."
            ),
            n => say!(
                "❤️ `{}` {n}/{}\nJede Figur darf heute {STRIKES}-mal angreifen."
                    | "❤️ `{}` {n}/{}\nEvery character may attack {STRIKES} times today.",
                bar(n, boss.max),
                boss.max
            ),
        };
        let body = format!("## {} {}\n{state}\n\n{note}", kind.0, either(kind.1));
        let mut e = embed(say!("👑 Gegner des Tages" | "👑 Boss of the day"), body);
        if count > 0 {
            let list = ranking(strikers, &say!("Schaden" | "damage"));
            e = e.field(say!("Beste Treffer" | "Best hits"), list, false);
        }
        let mut buttons = vec![];
        if boss.health > 0 {
            let attack = say!("Angreifen" | "Attack");
            buttons.push(button("adventure:boss", attack, ButtonStyle::Danger));
        }
        let shown = response("", false).components(rows(buttons));
        shown.embed(e.colour(if boss.health == 0 { GREEN } else { RED }))
    }

    /// Ein Angriff auf den Tagesgegner. Liefert alle, die beim Sieg dabei waren.
    fn strike(
        &mut self,
        user: UserId,
        now: u64,
        rng: &mut impl Rng,
    ) -> Result<(String, Vec<UserId>), String> {
        self.hero(user, now)?;
        self.wake_boss(now);
        let day = self.boss.day;
        if self.boss.health == 0 {
            return Err(say!(
                "Er ist schon besiegt. Morgen kommt der nächste."
                    | "It's already defeated. The next one arrives tomorrow."
            ));
        }
        let left = self.boss.health;
        let hero = self.hero(user, now)?;
        hero.today(day);
        if hero.strikes >= STRIKES {
            return Err(say!(
                "Für heute hast du alles gegeben. Morgen geht es weiter."
                    | "You gave it your all for today. Continue tomorrow."
            ));
        }
        hero.strikes += 1;
        let (damage, _) = hero.power().hit(0, 100, rng);
        let damage = u64::from(damage).min(left);
        hero.damage += damage;
        let level = u64::from(hero.level());
        let up = hero.learn(5 + level, now);
        self.boss.health -= damage;
        let text = say!(
            "⚔️ <@{user}> trifft für **{damage}**.{up}" | "⚔️ <@{user}> hits for **{damage}**.{up}"
        );
        if self.boss.health > 0 {
            return Ok((text, vec![]));
        }
        let all: Vec<_> = self.strikers().into_iter().map(|(user, _)| user).collect();
        for user in &all {
            if let Some(hero) = self.heroes.get_mut(user) {
                let level = u64::from(hero.level());
                hero.gold += 40 + 10 * level;
                // Der Aufstieg zeigt sich beim nächsten Blick auf die Figur.
                hero.learn(30 + 10 * level, now);
            }
        }
        let text = say!(
            "{text}\nAlle, die dabei waren, bekommen Gold und XP."
                | "{text}\nEveryone who took part gets gold and XP."
        );
        Ok((text, all))
    }

    /// Prüft, ob beide gerade ein Duell austragen können.
    fn may_duel(&self, users: [UserId; 2], now: u64) -> Result<(), String> {
        if !self.settings.duels {
            return Err(say!(
                "Duelle sind auf diesem Server ausgeschaltet."
                    | "Duels are turned off on this server."
            ));
        }
        for user in users {
            let Some(hero) = self.heroes.get(&user) else {
                return Err(say!(
                    "<@{user}> hat noch keine Figur. `/adventure start` legt eine an."
                        | "<@{user}> doesn't have a character yet. `/adventure start` creates one."
                ));
            };
            let next = hero.duel_at + DUEL_PAUSE;
            if now < next {
                return Err(say!(
                    "<@{user}> ruht sich noch vom letzten Duell aus, bis <t:{next}:R>."
                        | "<@{user}> is still resting from the last duel, until <t:{next}:R>."
                ));
            }
        }
        Ok(())
    }

    fn duel(&mut self, users: [UserId; 2], now: u64, rng: &mut impl Rng) -> Result<String, String> {
        self.may_duel(users, now)?;
        let heroes = users.map(|u| self.heroes.get(&u).cloned().unwrap_or_default());
        // Beide kämpfen auf dem niedrigeren Level, sonst stünde der Sieger schon fest.
        let level = heroes[0].level().min(heroes[1].level());
        let (first, rounds) = compete([&heroes[0], &heroes[1]].map(|h| h.power_at(level)), rng);
        let [winner, loser] = [users[usize::from(!first)], users[usize::from(first)]];
        for (user, xp) in [(winner, 15), (loser, 5)] {
            if let Some(hero) = self.heroes.get_mut(&user) {
                hero.duel_at = now;
                hero.seen = now;
                hero.learn(xp, now);
                hero.duels += u32::from(user == winner);
            }
        }
        Ok(say!(
            "⚔️ <@{}> gegen <@{}>, beide auf Level {level}.\n🏆 <@{winner}> gewinnt nach {rounds} Runden! Beide lernen etwas dazu."
                | "⚔️ <@{}> against <@{}>, both at level {level}.\n🏆 <@{winner}> wins after {rounds} rounds! Both learn something.",
            users[0],
            users[1]
        ))
    }
}

/// Ein ganzes Duell: Gewinnt der erste, und wie viele Runden dauert es?
fn compete(all: [Power; 2], rng: &mut impl Rng) -> (bool, u32) {
    let mut health = all.map(|p| p.health);
    let mut turn = usize::from(rng.random_bool(0.5));
    for step in 0..200u32 {
        let (own, other) = (&all[turn], &all[1 - turn]);
        let round = step / 2;
        let (damage, healed) = match round % u32::from(PAUSE + 1) {
            0 => own.skill(other.defence, rng),
            _ => (own.hit(other.defence, 100, rng).0, 0),
        };
        health[turn] = (health[turn] + healed).min(own.health);
        health[1 - turn] = health[1 - turn].saturating_sub(damage);
        if health[1 - turn] == 0 {
            return (turn == 0, round + 1);
        }
        turn = 1 - turn;
    }
    // Zwei Heilende können ewig kämpfen, dann zählt das übrige Leben.
    (health[0] >= health[1], 100)
}

/// Der laufende Kampf.
fn battle(user: UserId, hero: &Hero, now: u64, text: &str) -> Response {
    let Some(fight) = &hero.fight else {
        return response(text, false);
    };
    let power = hero.power();
    let (own, max) = (hero.health(now), monster(fight.level).health);
    let (emoji, name) = MONSTERS[fight.monster % MONSTERS.len()];
    let body = say!(
        "{text}\n\n{emoji} **{}** · Level {}\n❤️ `{}` {}/{max}\n\n<@{user}>\n❤️ `{}` {own}/{}"
            | "{text}\n\n{emoji} **{}** · Level {}\n❤️ `{}` {}/{max}\n\n<@{user}>\n❤️ `{}` {own}/{}",
        either(name),
        fight.level,
        bar(fight.health.into(), max.into()),
        fight.health,
        bar(own.into(), power.health.into()),
        power.health
    );
    let id = |what: &str| format!("adventure:{what}:{user}:{}", hero.fights);
    let skill = either(hero.class.kind().skill);
    let skill = match fight.wait {
        0 => skill.to_owned(),
        n => format!("{skill} ({n})"),
    };
    let potion = say!("Trank ({})" | "Potion ({})", hero.potions);
    let buttons = vec![
        button(id("hit"), say!("Angreifen" | "Attack"), ButtonStyle::Danger),
        button(id("skill"), skill, ButtonStyle::Primary).disabled(fight.wait > 0),
        button(
            id("guard"),
            say!("Abwehren" | "Block"),
            ButtonStyle::Secondary,
        ),
        button(id("quaff"), potion, ButtonStyle::Success).disabled(hero.potions == 0),
        button(id("flee"), say!("Fliehen" | "Flee"), ButtonStyle::Secondary),
    ];
    response("", false)
        .embed(embed(say!("⚔️ Kampf" | "⚔️ Fight"), body))
        .components(rows(buttons))
}

/// Was nach einem Erlebnis zu sehen ist, mit der Möglichkeit weiterzuziehen.
fn after(user: UserId, hero: &Hero, now: u64, pace: u64, text: &str, colour: u32) -> Response {
    let energy = hero.energy(now, pace);
    let body = say!(
        "<@{user}>\n{text}\n\n❤️ {}/{} · ⚡ {energy}/{ENERGY} · 💰 {}"
            | "<@{user}>\n{text}\n\n❤️ {}/{} · ⚡ {energy}/{ENERGY} · 💰 {}",
        hero.health(now),
        hero.power().health,
        hero.gold
    );
    let id = |what: &str| format!("adventure:{what}:{user}");
    let buttons = vec![
        button(
            id("explore"),
            say!("Weiterziehen" | "Move on"),
            ButtonStyle::Primary,
        )
        .disabled(energy == 0),
        button(
            id("hero"),
            say!("Meine Figur" | "My character"),
            ButtonStyle::Secondary,
        ),
        button(id("shop"), say!("Laden" | "Shop"), ButtonStyle::Secondary),
    ];
    let e = embed(say!("🗺️ Abenteuer" | "🗺️ Adventure"), body).colour(colour);
    response("", false).embed(e).components(rows(buttons))
}

/// Die eigene Figur für /menu.
pub fn own(bot: &Bot, guild: GuildId, user: UserId) -> Response {
    let shown = bot.store().adventure.read(guild, |a| a.card(user, now()));
    shown.unwrap_or_else(|text| response(text, true))
}

pub fn definition() -> CreateCommand {
    let classes = CLASSES.map(|k| (k.name.0, k.key));
    slash("adventure", "Erlebt Abenteuer mit einer eigenen Figur")
        .add_option(
            subcommand("start", "Erstellt deine Figur oder wechselt die Klasse")
                .add_sub_option(choices(text("klasse", "Was du sein willst", 10), &classes)),
        )
        .add_option(
            subcommand("hero", "Zeigt eine Figur")
                .add_sub_option(user("Standard: du selbst").required(false)),
        )
        .add_option(subcommand("explore", "Zieht los und erlebt etwas"))
        .add_option(subcommand("shop", "Kauft Waffen, Rüstung und Tränke"))
        .add_option(subcommand(
            "boss",
            "Der Gegner des Tages, alle kämpfen zusammen",
        ))
        .add_option(subcommand("duel", "Fordert jemanden heraus").add_sub_option(user("Gegen wen")))
        .add_option(subcommand("top", "Zeigt die erfahrensten Figuren"))
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let store = &store.adventure;
    if let Some(text) = kit::elsewhere(cmd, store.read(guild, |a| a.settings.channel)) {
        return reply(ctx, cmd, text, true).await;
    }
    let (sub, options) = sub_args(cmd.data.options());
    let (own, now) = (cmd.user.id, now());
    let other = user_arg(&options, "mitglied");
    let answer = match sub {
        "start" => match Class::parse(str_arg(&options, "klasse")) {
            Some(class) => store.with(guild, |a| a.start(own, class, now)),
            None => Err(tr("Unbekannter Befehl.").into()),
        },
        "hero" => {
            let who = other.map_or(own, |u| u.id);
            let card = store.read(guild, |a| a.card(who, now));
            card.map_err(|text| match who == own {
                true => text,
                false => say!(
                    "<@{who}> hat noch keine Figur." | "<@{who}> doesn't have a character yet."
                ),
            })
        }
        "explore" => store.with(guild, |a| a.explore(own, now, &mut rand::rng())),
        "shop" => store.read(guild, |a| a.shop(own, "")),
        "boss" => Ok(store.with(guild, |a| a.boss(now, ""))),
        "duel" => match other {
            Some(other) if !other.bot && other.id != own => store
                .read(guild, |a| a.may_duel([own, other.id], now))
                .map(|()| challenge(own, other.id, now)),
            _ => Err(tr("Wähle ein anderes Mitglied.").into()),
        },
        _ => {
            let all = store.read(guild, |a| {
                let all = a.heroes.iter().map(|(user, h)| (*user, h.xp));
                all.collect()
            });
            let list = embed(
                say!("🗺️ Erfahrenste Figuren" | "🗺️ Most experienced"),
                ranking(all, "XP"),
            );
            Ok(response("", false).embed(list))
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
fn challenge(from: UserId, to: UserId, now: u64) -> Response {
    let until = now + DUEL_OFFER;
    let text = say!(
        "⚔️ <@{to}>, <@{from}> fordert dich zum Duell! Beide kämpfen auf demselben Level, zu verlieren gibt es nichts."
            | "⚔️ <@{to}>, <@{from}> challenges you to a duel! Both fight at the same level and there is nothing to lose."
    );
    let id = |what: &str| format!("adventure:{what}:{from}:{to}:{until}");
    let buttons = vec![
        button(id("yes"), tr("Annehmen"), ButtonStyle::Success),
        button(id("no"), tr("Ablehnen"), ButtonStyle::Danger),
    ];
    response(text, false)
        .allowed_mentions(CreateAllowedMentions::new().users([to]))
        .components(rows(buttons))
}

/// Was ein Klick bewirkt. `rest` sind die Teile der Kennung hinter `adventure`.
fn press(bot: &Bot, guild: GuildId, user: UserId, rest: &[&str], now: u64) -> Answer {
    let store = bot.store();
    let number = |i: usize| rest.get(i).and_then(|p| p.parse::<u64>().ok()).unwrap_or(0);
    let what = rest.first().copied().unwrap_or_default();
    let rng = &mut rand::rng();
    match what {
        "boss" => {
            let struck = store.adventure.with(guild, |a| {
                let (text, all) = a.strike(user, now, rng)?;
                Ok::<_, String>((a.boss(now, &text), all))
            });
            let (shown, all) = struck?;
            for user in all {
                reward(bot, guild, user, 50);
            }
            return Ok(shown);
        }
        "yes" | "no" => {
            let (from, to) = (number(1), number(2));
            // Zurückziehen darf auch, wer gefragt hat.
            let own = user.get();
            if own != to && (what == "yes" || own != from) {
                return Err(say!(
                    "Diese Herausforderung ist nicht für dich." | "This challenge is not for you."
                ));
            }
            let end = |text: String| response(text, false).components(vec![]);
            if what == "no" {
                return Ok(end(say!(
                    "Das Duell fällt aus." | "The duel is called off."
                )));
            }
            if now > number(3) || from == 0 {
                return Err(say!(
                    "Diese Herausforderung ist abgelaufen." | "This challenge has expired."
                ));
            }
            let users = [UserId::new(from), user];
            let done = store.adventure.with(guild, |a| a.duel(users, now, rng));
            return done.map(end);
        }
        _ => {}
    }
    if number(1) != user.get() {
        return Err(say!(
            "Das ist nicht deine Figur. Deine zeigt `/adventure hero`."
                | "That's not your character. `/adventure hero` shows yours."
        ));
    }
    store.adventure.with(guild, |a| match what {
        "hero" => a.card(user, now),
        "explore" => a.explore(user, now, rng),
        "drink" => a.drink(user, now),
        "shop" => a.shop(user, ""),
        "weapon" | "armour" | "potion" => a.buy(user, what, now),
        "quaff" => a.fight(user, number(2) as u32, "potion", now, rng),
        _ => a.fight(user, number(2) as u32, what, now, rng),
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

    fn world() -> Adventure {
        let mut a = Adventure::default();
        for (user, class) in [(A, Class::Warrior), (B, Class::Mage)] {
            assert!(a.start(user, class, T).is_ok());
        }
        a
    }

    fn at_level(class: Class, wanted: u32) -> Hero {
        let mut hero = Hero::new(class, T);
        hero.xp = (1..wanted).map(need).sum();
        assert_eq!(hero.level(), wanted);
        hero.weapon = (wanted / 6).min(10) as u8;
        hero.armour = (wanted / 6).min(10) as u8;
        hero.health = hero.power().health;
        hero
    }

    #[test]
    fn levels_grow_and_stop() {
        assert_eq!(level(0), (1, 0, 50));
        assert_eq!(level(49).0, 1);
        assert_eq!(level(50), (2, 0, need(2)));
        assert_eq!(level(u64::MAX).0, MAX_LEVEL);
    }

    #[test]
    fn energy_returns_with_time_and_never_piles_up() {
        let mut hero = Hero::new(Class::Mage, T);
        for left in (0..ENERGY).rev() {
            assert_eq!(hero.tire(T, 600), Ok(()));
            assert_eq!(hero.energy(T, 600), left);
        }
        assert_eq!(hero.tire(T, 600), Err(T + 600));
        assert_eq!(hero.energy(T + 1200, 600), 2);
        assert_eq!(hero.energy(T + 100 * DAY, 600), ENERGY);
    }

    #[test]
    fn health_returns_within_an_hour_but_not_in_a_fight() {
        let mut hero = Hero::new(Class::Healer, T);
        let max = hero.power().health;
        hero.set_health(1, T);
        assert_eq!(hero.health(T), 1);
        assert_eq!(hero.health(T + HOUR / 2), 1 + max / 2);
        assert_eq!(hero.health(T + 9 * HOUR), max);
        hero.fight = Some(Fight::default());
        assert_eq!(hero.health(T + 9 * HOUR), 1);
    }

    /// Mit voller Gesundheit gewinnt man sicher, danach zählen Pausen und Tränke. Keine
    /// Klasse darf dabei herausstechen.
    #[test]
    fn fights_are_fair_on_every_level() {
        let rng = &mut rand::rng();
        for kind in &CLASSES {
            for level in [1, 3, 10, 25, 50] {
                let (mut lost, mut won) = (0, 0);
                while lost < 200 {
                    let mut a = Adventure::default();
                    let mut hero = at_level(kind.class, level);
                    hero.potions = 0;
                    a.heroes.insert(A, hero);
                    loop {
                        let hero = a.heroes.get_mut(&A).unwrap();
                        // Aufsteigen würde heilen.
                        hero.xp = (1..level).map(need).sum();
                        let before = hero.wins;
                        hero.fight = Some(Fight {
                            level,
                            health: monster(level).health,
                            ..Fight::default()
                        });
                        for turn in 0.. {
                            let Some(fight) = a.heroes[&A].fight.clone() else {
                                break;
                            };
                            assert!(turn < 50, "endlos");
                            let what = if fight.wait == 0 { "skill" } else { "hit" };
                            assert!(a.fight(A, 0, what, T, rng).is_ok());
                        }
                        if a.heroes[&A].wins == before {
                            break;
                        }
                        won += 1;
                    }
                    lost += 1;
                }
                let row = f64::from(won) / f64::from(lost);
                assert!((1.5..9.0).contains(&row), "{} {level}: {row}", kind.key);
            }
        }
    }

    #[test]
    fn losing_costs_little_and_old_buttons_do_nothing() {
        let rng = &mut rand::rng();
        let mut a = world();
        let hero = a.heroes.get_mut(&A).unwrap();
        hero.gold = 100;
        hero.fights = 7;
        hero.health = 1;
        hero.fight = Some(Fight {
            level: 50,
            health: 9999,
            ..Fight::default()
        });
        assert!(a.fight(A, 6, "hit", T, rng).is_err());
        assert!(a.fight(A, 7, "quatsch", T, rng).is_err());
        assert!(a.fight(A, 7, "hit", T, rng).is_ok());
        let hero = &a.heroes[&A];
        assert!(hero.fight.is_none());
        assert_eq!((hero.gold, hero.xp), (90, 0));
        assert_eq!(hero.health, hero.power().health / 4);
        assert!(a.fight(A, 7, "hit", T, rng).is_err());
    }

    #[test]
    fn exploring_ends_when_the_energy_is_gone() {
        let rng = &mut rand::rng();
        let mut a = world();
        assert!(a.explore(UserId::new(9), T, rng).is_err());
        for _ in 0..ENERGY {
            assert!(a.explore(A, T, rng).is_ok());
            let number = a.heroes[&A].fights;
            // Ein laufender Kampf kostet keine weitere Energie.
            let before = a.heroes[&A].used;
            if a.heroes[&A].fight.is_some() {
                assert!(a.explore(A, T, rng).is_ok());
                assert_eq!(a.heroes[&A].used, before);
                assert!(a.fight(A, number, "flee", T, rng).is_ok());
            }
        }
        assert!(a.explore(A, T, rng).is_err());
    }

    #[test]
    fn shopping_needs_gold_and_ends_at_the_top() {
        let mut a = world();
        a.heroes.get_mut(&A).unwrap().gold = 49;
        assert!(a.buy(A, "weapon", T).is_err());
        a.heroes.get_mut(&A).unwrap().gold = 1_000_000;
        for _ in 0..MAX_GEAR {
            assert!(a.buy(A, "weapon", T).is_ok());
        }
        assert!(a.buy(A, "weapon", T).is_err());
        assert!(a.shop(A, "").is_ok() && a.card(A, T).is_ok());
        for _ in 1..MAX_POTIONS {
            assert!(a.buy(A, "potion", T).is_ok());
        }
        assert!(a.buy(A, "potion", T).is_err());
        // Die Klasse zu wechseln kostet Gold, das Level bleibt.
        assert!(a.start(A, Class::Warrior, T).is_err());
        assert!(a.start(A, Class::Ranger, T).is_ok());
        assert!(a.start(B, Class::Ranger, T).is_err());
        assert_eq!(a.heroes[&A].weapon, MAX_GEAR);
    }

    #[test]
    fn the_server_beats_the_boss_together() {
        let rng = &mut rand::rng();
        let mut a = world();
        a.wake_boss(T);
        let force: u32 = [A, B].iter().map(|u| a.heroes[u].power().attack).sum();
        assert_eq!(a.boss.max, 2 * u64::from(force));
        a.boss.health = 1000;
        for _ in 0..STRIKES {
            assert!(a.strike(A, T, rng).unwrap().1.is_empty());
        }
        assert!(a.strike(A, T, rng).is_err());
        let gold = a.heroes[&A].gold;
        a.boss.health = 1;
        let (_, all) = a.strike(B, T, rng).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(a.heroes[&A].gold, gold + 50);
        assert!(a.strike(B, T, rng).is_err());
        // Am nächsten Tag steht ein neuer da und alle dürfen wieder.
        assert!(a.strike(A, T + DAY, rng).is_ok());
        assert_eq!(a.heroes[&A].strikes, 1);
        assert_ne!(a.boss.day, day(T));
    }

    #[test]
    fn duels_ignore_the_level_and_need_a_rest() {
        let rng = &mut rand::rng();
        let mut a = world();
        a.heroes.insert(B, at_level(Class::Warrior, 40));
        a.heroes.get_mut(&B).unwrap().weapon = 0;
        a.heroes.get_mut(&B).unwrap().armour = 0;
        let mut won = 0;
        for i in 0..400 {
            let now = T + (i + 1) * DAY;
            // Mit gleichem Level und gleicher Klasse ist es offen.
            a.heroes.get_mut(&A).unwrap().xp = 0;
            assert!(a.duel([A, B], now, rng).is_ok());
            assert!(a.duel([A, B], now + 5, rng).is_err());
            won = a.heroes[&A].duels;
        }
        assert!((120..=280).contains(&won), "{won}");
        a.settings.duels = false;
        assert!(a.may_duel([A, B], u64::MAX / 2).is_err());
        let healers = [at_level(Class::Healer, 50).power(); 2];
        assert!(compete(healers, rng).1 <= 100);
    }

    #[test]
    fn only_the_right_person_presses() {
        let bot = Bot::for_test(&["adventure", "economy"]);
        let store = bot.store();
        store.adventure.with(G, |a| *a = world());
        let click = |user, id: &str, now| {
            let rest: Vec<_> = id.split(':').collect();
            press(&bot, G, user, &rest, now)
        };
        assert!(click(B, "hero:1", T).is_err() && click(A, "hero:1", T).is_ok());
        assert!(click(A, "hero", T).is_err() && click(A, "", T).is_err());
        let offer = format!("yes:1:2:{}", T + 5);
        assert!(click(A, &offer, T).is_err() && click(UserId::new(3), &offer, T).is_err());
        assert!(click(B, &offer, T + 6).is_err());
        assert!(click(B, &offer, T).is_ok());
        // Doppelt geklickt gibt es kein zweites Duell.
        assert!(click(B, &offer, T).is_err());
        assert!(click(UserId::new(3), "no:1:2:0", T).is_err());
        assert!(click(A, "no:1:2:0", T).is_ok());
        store.adventure.with(G, |a| {
            a.wake_boss(T);
            a.boss.health = 1;
        });
        assert!(click(A, "boss", T).is_ok());
        assert!(store.economy.with(G, |e| e.spend(A, 50)));
        assert!(!store.economy.with(G, |e| e.spend(B, 1)));
    }

    #[test]
    fn old_data_and_new_settings_load() {
        let a: Adventure = serde_json::from_str(r#"{"heroes": {"1": {"xp": 60}}}"#).unwrap();
        assert_eq!(a.heroes[&A].level(), 2);
        assert!(a.settings == Form::default() && a.card(A, T).is_ok());
        let mut a = world();
        assert_eq!(a.about(A).len(), 1);
        a.forget(A, false);
        assert!(a.about(A).is_empty() && a.people() == [B]);
    }
}
