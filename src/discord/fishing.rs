//! Angeln: auswerfen, sammeln, verkaufen und mit besserer Ausrüstung Selteneres fangen.

use crate::discord::tr;
use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
};

use rand::{seq::IndexedRandom, Rng};
use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context, CreateCommand,
    CreateInteractionResponse, GuildId, UserId,
};

use super::{
    economy::{purse, reward},
    kit::{
        self, button, choices, either, embed, make_room, now, ranking, response, rows, text, user,
        user_arg, Both, Guilds, Response,
    },
    privacy::Personal,
    reply,
    settings::Places,
    slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::Bot;

/// So viele Mitglieder je Server haben eine Sammlung. Danach fällt heraus, wer am längsten
/// nicht geangelt hat.
const MAX_ANGLERS: usize = 20_000;
/// So viele Würfe sammeln sich höchstens an.
const MAX_CASTS: u64 = 10;
/// Köder kommen in Dosen.
const TIN: u32 = 5;
const TIN_PRICE: u64 = 20;
const MAX_BAIT: u32 = 100;
/// So viel mehr Glück bringt ein Köder.
const BAIT_LUCK: u32 = 5;

/// Name, Farbe und Gewicht beim Ziehen ohne Glück.
const RARITIES: [(&str, u32, u32); 5] = [
    ("Gewöhnlich", 0x95a5a6, 560),
    ("Ungewöhnlich", 0x2ecc71, 270),
    ("Selten", 0x3498db, 120),
    ("Episch", 0x9b59b6, 42),
    ("Legendär", 0xf1c40f, 8),
];

/// Name und Preis. Jede Angel bringt einen Punkt mehr Glück als die davor.
const RODS: [(Both, u64); 6] = [
    (("Stock mit Schnur", "Stick with a string"), 0),
    (("Bambusangel", "Bamboo rod"), 200),
    (("Glasfaserangel", "Fibreglass rod"), 500),
    (("Karbonangel", "Carbon rod"), 1200),
    (("Hochseeangel", "Deep sea rod"), 2500),
    (("Angel des Wasserkönigs", "Rod of the water king"), 5000),
];

struct Fish {
    rarity: usize,
    icon: &'static str,
    name: Both,
    /// Größe in Zentimetern.
    small: u32,
    large: u32,
    price: u64,
}

/// Die Position ist die gespeicherte Kennung: neue nur hinten anfügen.
fn pond() -> &'static [Fish] {
    static POND: OnceLock<Vec<Fish>> = OnceLock::new();
    POND.get_or_init(|| {
        let all = include_str!("fish.txt").lines().filter_map(|l| {
            let mut p = l.split('|');
            Some(Fish {
                rarity: p.next()?.parse().ok().filter(|r| *r < RARITIES.len())?,
                icon: p.next()?,
                name: (p.next()?, p.next()?),
                small: p.next()?.parse().ok()?,
                large: p.next()?.parse().ok()?,
                price: p.next()?.parse().ok()?,
            })
        });
        all.collect()
    })
}

impl Fish {
    fn label(&self) -> String {
        format!("{} {}", self.icon, either(self.name))
    }
}

/// Gewichte der Seltenheiten. Glück hilft umso mehr, je seltener etwas ist.
fn weights(luck: u32) -> [u32; 5] {
    std::array::from_fn(|i| RARITIES[i].2 * (10 + luck * i as u32))
}

/// Was anbeißt und wie groß es ist. Große sind seltener als kleine.
fn bite(luck: u32, rng: &mut impl Rng) -> (usize, u32) {
    let weights = weights(luck);
    let mut at = rng.random_range(0..weights.iter().sum::<u32>());
    let rarity = weights.iter().position(|w| {
        let hit = at < *w;
        at = at.saturating_sub(*w);
        hit
    });
    let rarity = rarity.unwrap_or(0);
    let all: Vec<_> = (0..pond().len())
        .filter(|i| pond()[*i].rarity == rarity)
        .collect();
    let fish = all.choose(rng).copied().unwrap_or(0);
    let Fish { small, large, .. } = pond()[fish];
    let share = rng.random_range(0.0..1.0f64).powi(2);
    let size = small + (f64::from(large - small + 1) * share) as u32;
    (fish, size.min(large))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Catch {
    count: u32,
    best: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Angler {
    /// Alles, was je am Haken war.
    caught: BTreeMap<usize, Catch>,
    /// Noch nicht verkauft.
    basket: BTreeMap<usize, u32>,
    /// Eigene Punkte, solange es kein Spielgeld gibt.
    points: u64,
    rod: usize,
    bait: u32,
    /// Bis hierhin sind die Würfe verbraucht.
    used: u64,
    seen: u64,
}

impl Angler {
    fn casts(&self, now: u64, pace: u64) -> u64 {
        (now.saturating_sub(self.used) / pace).min(MAX_CASTS)
    }

    /// Verbraucht einen Wurf, sonst der Zeitpunkt des nächsten.
    fn cast(&mut self, now: u64, pace: u64) -> Result<(), u64> {
        if self.casts(now, pace) == 0 {
            return Err(self.used + pace);
        }
        self.used = self.used.max(now.saturating_sub(MAX_CASTS * pace)) + pace;
        Ok(())
    }

    /// Nimmt einen Köder aus der Dose, wenn einer da ist, und liefert das Glück.
    fn luck(&mut self) -> u32 {
        let left = self.bait.checked_sub(1);
        self.bait = left.unwrap_or(0);
        self.rod.min(RODS.len() - 1) as u32 + left.map_or(0, |_| BAIT_LUCK)
    }

    /// Bucht einen Fang: Zum ersten Mal gefangen, und ist es ein eigener Rekord?
    fn keep(&mut self, fish: usize, size: u32) -> (bool, bool) {
        let own = self.caught.entry(fish).or_default();
        let first = own.count == 0;
        let record = !first && size > own.best;
        own.count = own.count.saturating_add(1);
        own.best = own.best.max(size);
        let waiting = self.basket.entry(fish).or_default();
        *waiting = waiting.saturating_add(1);
        (first, record)
    }

    fn total(&self) -> u64 {
        self.caught.values().map(|c| u64::from(c.count)).sum()
    }

    /// Stückzahl und Wert im Korb.
    fn worth(&self) -> (u64, u64) {
        let all = self.basket.iter();
        all.fold((0, 0), |(count, coins), (fish, n)| {
            let price = pond().get(*fish).map_or(0, |f| f.price);
            (count + u64::from(*n), coins + u64::from(*n) * price)
        })
    }
}

/// Was das Team einstellt.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    /// Nur dort lässt sich angeln.
    channel: Option<ChannelId>,
    /// So viele Minuten dauert es, bis ein Wurf dazukommt.
    minutes: u64,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            channel: None,
            minutes: 10,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Fishing {
    settings: Form,
    anglers: HashMap<UserId, Angler>,
}

pub type Data = Guilds<Fishing>;

pub fn form(store: &Store, guild: GuildId) -> Form {
    store.fishing.read(guild, |f| f.settings.clone())
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    places.channel(form.channel)?;
    if !(1..=60).contains(&form.minutes) {
        return Err(say!(
            "Ein neuer Wurf braucht 1 bis 60 Minuten." | "A new cast takes 1 to 60 minutes."
        ));
    }
    store.fishing.with(guild, |f| f.settings = form);
    Ok(())
}

impl Personal for Fishing {
    fn about(&self, user: UserId) -> Vec<String> {
        let own = self.anglers.get(&user).into_iter();
        own.map(|a| {
            say!(
                "Angeln: {} Fänge, {} verschiedene, {} Punkte"
                    | "Fishing: {} catches, {} different ones, {} points",
                a.total(),
                a.caught.len(),
                a.points
            )
        })
        .collect()
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.anglers.remove(&user);
    }

    fn people(&self) -> Vec<UserId> {
        self.anglers.keys().copied().collect()
    }
}

impl Fishing {
    fn pace(&self) -> u64 {
        self.settings.minutes.max(1) * 60
    }

    fn angler(&mut self, user: UserId, now: u64) -> &mut Angler {
        make_room(&mut self.anglers, user, MAX_ANGLERS, |a| a.seen);
        let own = self.anglers.entry(user).or_default();
        own.seen = now;
        own
    }
}

/// Neue Nachricht oder der Grund, warum es nicht geht.
type Answer = Result<Response, String>;

fn id(what: &str, user: UserId) -> String {
    format!("fishing:{what}:{user}")
}

/// Wirft die Angel aus.
fn cast(bot: &Bot, guild: GuildId, user: UserId, now: u64) -> Answer {
    bot.store().fishing.with(guild, |f| {
        let pace = f.pace();
        let own = f.angler(user, now);
        own.cast(now, pace).map_err(|next| {
            say!(
                "Die Fische haben sich verzogen. Der nächste Wurf geht <t:{next}:R>."
                    | "The fish have fled. Your next cast is ready <t:{next}:R>."
            )
        })?;
        let luck = own.luck();
        let (fish, size) = bite(luck, &mut rand::rng());
        let (first, record) = own.keep(fish, size);
        let left = own.casts(now, pace);
        let fish = &pond()[fish];
        let (name, colour, _) = RARITIES[fish.rarity];
        let state = match () {
            _ if first => say!("\n✨ Neu in deiner Sammlung!" | "\n✨ New in your collection!"),
            _ if record => say!("\n📏 Dein bisher größter!" | "\n📏 Your biggest one so far!"),
            _ => String::new(),
        };
        let body = say!(
            "<@{user}> zieht etwas aus dem Wasser:\n## {}\n{} · {size} cm{state}\n\nNoch {left} Würfe · {} Köder"
                | "<@{user}> pulls something out of the water:\n## {}\n{} · {size} cm{state}\n\n{left} casts left · {} bait",
            fish.label(),
            tr(name),
            own.bait
        );
        let again = say!("Noch einmal" | "Cast again");
        let buttons = vec![
            button(id("cast", user), again, ButtonStyle::Primary).disabled(left == 0),
            button(
                id("sell", user),
                say!("Alles verkaufen" | "Sell everything"),
                ButtonStyle::Success,
            ),
            button(
                id("shop", user),
                say!("Laden" | "Shop"),
                ButtonStyle::Secondary,
            ),
        ];
        let e = embed(say!("🎣 Angeln" | "🎣 Fishing"), body).colour(colour);
        Ok(response("", false).embed(e).components(rows(buttons)))
    })
}

/// Guthaben und Währung: Spielgeld, wenn es das gibt, sonst eigene Punkte.
fn wallet(bot: &Bot, guild: GuildId, user: UserId) -> (u64, String) {
    purse(bot, guild, user).unwrap_or_else(|| {
        let points = |f: &Fishing| f.anglers.get(&user).map_or(0, |a| a.points);
        let points = bot.store().fishing.read(guild, points);
        (points, say!("Punkte" | "points"))
    })
}

/// Verkauft den ganzen Korb. Die Sammlung bleibt.
fn sell(bot: &Bot, guild: GuildId, user: UserId, now: u64) -> Result<String, String> {
    let paid = bot.has("economy");
    let (count, coins) = bot.store().fishing.with(guild, |f| {
        let Some(own) = f.anglers.get_mut(&user) else {
            return (0, 0);
        };
        own.seen = now;
        let worth = own.worth();
        own.basket.clear();
        if !paid {
            own.points = own.points.saturating_add(worth.1);
        }
        worth
    });
    if count == 0 {
        return Err(say!("Dein Korb ist leer." | "Your basket is empty."));
    }
    let gain = match paid {
        true => reward(bot, guild, user, coins),
        false => say!(" (+{coins} Punkte)" | " (+{coins} points)"),
    };
    Ok(say!(
        "🧺 <@{user}> verkauft {count} Fänge.{gain}" | "🧺 <@{user}> sells {count} catches.{gain}"
    ))
}

fn shop(bot: &Bot, guild: GuildId, user: UserId, note: &str) -> Response {
    let own = bot.store().fishing.read(guild, |f| {
        let own = f.anglers.get(&user);
        own.map_or((0, 0), |a| (a.rod.min(RODS.len() - 1), a.bait))
    });
    let (rod, bait) = own;
    let (coins, unit) = wallet(bot, guild, user);
    let next = RODS.get(rod + 1);
    let better = match next {
        Some((name, price)) => say!(
            "Nächste: {} für **{price}** {unit}" | "Next: {} for **{price}** {unit}",
            either(*name)
        ),
        None => say!("Eine bessere gibt es nicht." | "There is no better one."),
    };
    let body = say!(
        "<@{user}> hat **{coins}** {unit}.\n\n🎣 **{}**\n{better}\n\n🪱 **{bait}** Köder\n{TIN} Köder für **{TIN_PRICE}** {unit}. Jeder Wurf verbraucht einen und lockt Selteneres an.\n\n{note}"
            | "<@{user}> has **{coins}** {unit}.\n\n🎣 **{}**\n{better}\n\n🪱 **{bait}** bait\n{TIN} bait for **{TIN_PRICE}** {unit}. Every cast uses one and attracts rarer fish.\n\n{note}",
        either(RODS[rod].0)
    );
    let buttons = vec![
        button(
            id("rod", user),
            say!("Bessere Angel" | "Better rod"),
            ButtonStyle::Primary,
        )
        .disabled(next.is_none_or(|(_, price)| *price > coins)),
        button(
            id("bait", user),
            say!("Köder" | "Bait"),
            ButtonStyle::Primary,
        )
        .disabled(coins < TIN_PRICE || bait + TIN > MAX_BAIT),
        button(
            id("cast", user),
            say!("Auswerfen" | "Cast"),
            ButtonStyle::Success,
        ),
    ];
    response("", false)
        .embed(embed(say!("🏪 Angelladen" | "🏪 Tackle shop"), body.trim()))
        .components(rows(buttons))
}

fn buy(bot: &Bot, guild: GuildId, user: UserId, what: &str, now: u64) -> Answer {
    let store = bot.store();
    let paid = bot.has("economy");
    let done = store.fishing.with(guild, |f| {
        let own = f.angler(user, now);
        let price = match what {
            "rod" => RODS.get(own.rod + 1).map(|(_, price)| *price),
            _ => (own.bait + TIN <= MAX_BAIT).then_some(TIN_PRICE),
        };
        let Some(price) = price else {
            return false;
        };
        // Erst zahlen, dann bekommen, beides in einem Schritt.
        let done = match paid {
            true => store.economy.with(guild, |e| e.spend(user, price)),
            false => match own.points.checked_sub(price) {
                Some(left) => {
                    own.points = left;
                    true
                }
                None => false,
            },
        };
        if done && what == "rod" {
            own.rod += 1;
        } else if done {
            own.bait += TIN;
        }
        done
    });
    match done {
        true => Ok(shop(bot, guild, user, &say!("✅ Gekauft." | "✅ Bought."))),
        false => Err(say!(
            "Dafür reicht es gerade nicht, oder mehr davon geht nicht."
                | "You can't afford that right now, or you can't have more of it."
        )),
    }
}

fn collection(bot: &Bot, guild: GuildId, who: UserId, now: u64) -> Response {
    let store = bot.store();
    let (own, pace) = store.fishing.read(guild, |f| {
        let own = f.anglers.get(&who).cloned().unwrap_or_default();
        (own, f.pace())
    });
    let (count, coins) = own.worth();
    let (_, unit) = wallet(bot, guild, who);
    let mut body = say!(
        "<@{who}> kennt **{}** von {} Arten, {} Fänge.\n🎣 {} · 🪱 {} Köder · {} Würfe bereit\n🧺 {count} im Korb, wert {coins} {unit}"
            | "<@{who}> knows **{}** of {} species, {} catches.\n🎣 {} · 🪱 {} bait · {} casts ready\n🧺 {count} in the basket, worth {coins} {unit}",
        own.caught.len(),
        pond().len(),
        own.total(),
        either(RODS[own.rod.min(RODS.len() - 1)].0),
        own.bait,
        own.casts(now, pace)
    );
    for (i, (name, ..)) in RARITIES.iter().enumerate().rev() {
        let all = own.caught.iter();
        let all = all.filter_map(|(fish, c)| Some((pond().get(*fish)?, c)));
        let all = all.filter(|(fish, _)| fish.rarity == i);
        let all: Vec<_> = all
            .map(|(fish, c)| format!("{} ×{} ({} cm)", fish.label(), c.count, c.best))
            .collect();
        if !all.is_empty() {
            body.push_str(&format!("\n\n**{}**\n{}", tr(name), all.join(", ")));
        }
    }
    let title = say!("🐟 Fangbuch" | "🐟 Catch book");
    response("", false).embed(embed(title, body))
}

fn best(fishing: &Fishing, by: &str) -> Vec<(UserId, u64)> {
    let value = |a: &Angler| match by {
        "total" => a.total(),
        "size" => {
            let best = a.caught.values().map(|c| c.best).max();
            u64::from(best.unwrap_or(0))
        }
        _ => a.caught.len() as u64,
    };
    let all = fishing.anglers.iter();
    all.map(|(user, a)| (*user, value(a))).collect()
}

/// Ein Wurf aus /menu.
pub fn own(bot: &Bot, guild: GuildId, user: UserId) -> Response {
    cast(bot, guild, user, now()).unwrap_or_else(|text| response(text, true))
}

pub fn definition() -> CreateCommand {
    let by = [
        ("Verschiedene Arten", "species"),
        ("Alle Fänge", "total"),
        ("Größter Fang", "size"),
    ];
    slash("fishing", "Angelt, sammelt und verkauft Fische")
        .add_option(subcommand("cast", "Wirft die Angel aus"))
        .add_option(
            subcommand("collection", "Zeigt Fänge, Ausrüstung und Korb")
                .add_sub_option(user("Standard: du selbst").required(false)),
        )
        .add_option(subcommand("sell", "Verkauft alles aus dem Korb"))
        .add_option(subcommand("shop", "Kauft Angeln und Köder"))
        .add_option(subcommand("top", "Zeigt die besten Angler").add_sub_option(
            choices(text("wonach", "Standard: Verschiedene Arten", 10), &by).required(false),
        ))
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let only = store.fishing.read(guild, |f| f.settings.channel);
    if let Some(text) = kit::elsewhere(cmd, only) {
        return reply(ctx, cmd, text, true).await;
    }
    let (sub, options) = sub_args(cmd.data.options());
    let (own, now) = (cmd.user.id, now());
    let answer = match sub {
        "cast" => cast(bot, guild, own, now),
        "collection" => {
            let who = user_arg(&options, "mitglied").map_or(own, |u| u.id);
            Ok(collection(bot, guild, who, now))
        }
        "sell" => sell(bot, guild, own, now).map(|text| response(text, false)),
        "shop" => Ok(shop(bot, guild, own, "")),
        _ => {
            let by = str_arg(&options, "wonach");
            let unit = match by {
                "total" => say!("Fänge" | "catches"),
                "size" => "cm".into(),
                _ => say!("Arten" | "species"),
            };
            let all = store.fishing.read(guild, |f| best(f, by));
            let title = say!("🎣 Beste Angler" | "🎣 Best anglers");
            Ok(response("", false).embed(embed(title, ranking(all, &unit))))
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

/// Was ein Klick bewirkt.
fn press(bot: &Bot, guild: GuildId, user: UserId, what: &str, owner: &str, now: u64) -> Answer {
    if owner != user.to_string() {
        return Err(say!(
            "Das ist nicht deine Angel. Wirf mit `/fishing cast` selbst eine aus."
                | "That's not your rod. Use `/fishing cast` for your own."
        ));
    }
    match what {
        "cast" => cast(bot, guild, user, now),
        "sell" => sell(bot, guild, user, now).map(|text| shop(bot, guild, user, &text)),
        "rod" | "bait" => buy(bot, guild, user, what, now),
        _ => Ok(shop(bot, guild, user, "")),
    }
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let mut parts = c.data.custom_id.split(':').skip(1);
    let what = parts.next().unwrap_or_default();
    let owner = parts.next().unwrap_or_default();
    match press(bot, guild, c.user.id, what, owner, now()) {
        Ok(message) => kit::replace(ctx, c, message).await,
        Err(text) => kit::whisper(ctx, c, text).await,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const A: UserId = UserId::new(1);
    const G: GuildId = GuildId::new(1);
    const T: u64 = 1_800_000_000;

    /// Durchschnittlicher Wert eines Fangs.
    fn average(luck: u32) -> f64 {
        let weights = weights(luck);
        let total: u32 = weights.iter().sum();
        let of = |rarity: usize| {
            let all: Vec<_> = pond().iter().filter(|f| f.rarity == rarity).collect();
            all.iter().map(|f| f.price as f64).sum::<f64>() / all.len() as f64
        };
        let parts = (0..5).map(|i| f64::from(weights[i]) / f64::from(total) * of(i));
        parts.sum()
    }

    #[test]
    fn the_pond_is_complete() {
        assert_eq!(pond().len(), include_str!("fish.txt").lines().count());
        assert!(pond().len() >= 40);
        let names: HashSet<_> = pond().iter().map(|f| f.name.0).collect();
        assert_eq!(names.len(), pond().len());
        assert!(pond()
            .iter()
            .all(|f| 0 < f.small && f.small < f.large && f.price > 0));
        for rarity in 0..RARITIES.len() {
            assert!(pond().iter().any(|f| f.rarity == rarity));
        }
        assert_eq!(weights(0).iter().sum::<u32>(), 10_000);
    }

    #[test]
    fn better_gear_pays_off_but_not_too_much() {
        for rod in 0..RODS.len() as u32 {
            // Ein Köder ist seinen Preis wert, egal mit welcher Angel.
            let gain = average(rod + BAIT_LUCK) - average(rod);
            let price = TIN_PRICE as f64 / f64::from(TIN);
            assert!(gain > price && gain < 4.0 * price, "{rod}: {gain}");
            assert!(average(rod + 1) > average(rod));
        }
        // Mit der Voreinstellung bleibt es nahe an /money work.
        assert!((8.0..25.0).contains(&average(0)), "{}", average(0));
    }

    #[test]
    fn catches_have_a_possible_size() {
        let rng = &mut rand::rng();
        let mut seen = HashSet::new();
        for _ in 0..20_000 {
            let (fish, size) = bite(10, rng);
            let f = &pond()[fish];
            assert!((f.small..=f.large).contains(&size));
            seen.insert(f.rarity);
        }
        assert_eq!(seen.len(), RARITIES.len());
    }

    #[test]
    fn casts_come_back_and_do_not_pile_up() {
        let mut own = Angler::default();
        for _ in 0..MAX_CASTS {
            assert_eq!(own.cast(T, 600), Ok(()));
        }
        assert_eq!(own.cast(T, 600), Err(T + 600));
        assert_eq!(own.casts(T + 1300, 600), 2);
        assert_eq!(own.casts(T + 1_000_000, 600), MAX_CASTS);
        own.bait = 1;
        own.rod = 2;
        assert_eq!((own.luck(), own.luck()), (2 + BAIT_LUCK, 2));
        assert_eq!(own.keep(3, 20), (true, false));
        assert_eq!(own.keep(3, 25), (false, true));
        assert_eq!(own.keep(3, 25), (false, false));
        assert_eq!(own.caught[&3], Catch { count: 3, best: 25 });
    }

    #[test]
    fn selling_and_buying_use_the_right_money() {
        for modules in [&["fishing"][..], &["fishing", "economy"]] {
            let bot = Bot::for_test(modules);
            let store = bot.store();
            assert!(sell(&bot, G, A, T).is_err());
            assert!(cast(&bot, G, A, T).is_ok());
            store.fishing.with(G, |f| {
                let own = f.angler(A, T);
                own.basket = BTreeMap::from([(3, 5), (999, 1)]);
            });
            assert!(sell(&bot, G, A, T).is_ok() && sell(&bot, G, A, T).is_err());
            assert_eq!(wallet(&bot, G, A).0, 20);
            // Die Sammlung bleibt beim Verkaufen erhalten.
            assert_eq!(store.fishing.get(G).anglers[&A].total(), 1);
            assert!(buy(&bot, G, A, "rod", T).is_err());
            assert!(buy(&bot, G, A, "bait", T).is_ok() && buy(&bot, G, A, "bait", T).is_err());
            assert_eq!(wallet(&bot, G, A).0, 0);
            assert_eq!(store.fishing.get(G).anglers[&A].bait, TIN);
            store
                .fishing
                .with(G, |f| f.angler(A, T).rod = RODS.len() - 1);
            assert!(buy(&bot, G, A, "rod", T).is_err());
            assert!(press(&bot, G, A, "shop", "1", T).is_ok());
            assert!(press(&bot, G, A, "cast", "2", T).is_err());
        }
    }

    #[test]
    fn lists_and_privacy() {
        let mut f = Fishing::default();
        f.angler(A, T).caught = BTreeMap::from([
            (1, Catch { count: 4, best: 30 }),
            (2, Catch { count: 1, best: 9 }),
        ]);
        for (by, value) in [("", 2), ("total", 5), ("size", 30)] {
            assert_eq!(best(&f, by), [(A, value)]);
        }
        assert_eq!((f.about(A).len(), f.people()), (1, vec![A]));
        f.forget(A, false);
        assert!(f.people().is_empty() && f.about(A).is_empty());
        let old: Fishing = serde_json::from_str(r#"{"anglers": {"1": {"rod": 99}}}"#).unwrap();
        assert_eq!(old.settings.minutes, 10);
        assert_eq!(old.anglers[&A].clone().luck(), RODS.len() as u32 - 1);
    }
}
