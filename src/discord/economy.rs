//! Spielgeld: Verdienen, Überweisen, Shop und Glücksspiele. Es hat keinen echten Wert.

use crate::discord::tr;
use std::{
    collections::{BTreeMap, HashMap},
    sync::Mutex,
};

use rand::Rng;
use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, CommandInteraction, ComponentInteraction, Context, CreateCommand,
    CreateCommandOption, CreateEmbed, CreateInteractionResponse, GuildId, Permissions, RoleId,
    UserId,
};

use super::{
    describe, finish, int_arg,
    kit::{
        self, allowed, button, choices, embed, now, number, plain, ranking, role, role_arg, rows,
        text, user, user_arg, Guilds, GREEN, RED,
    },
    manage::group,
    privacy::Personal,
    reaction::check_role,
    reply,
    settings::{length, Places},
    slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::{lock, Bot};

const DAY: u64 = 86_400;
const DAILY: u64 = 200;
const WORK_PAUSE: u64 = 3600;
const MAX_BET: u64 = 1_000_000;
pub const MAX_COINS: u64 = 1_000_000_000_000;
const MAX_OFFERS: usize = 25;
const JOBS: [&str; 10] = [
    "Du hast Pizza ausgeliefert",
    "Du hast einen Server repariert",
    "Du hast Hunde ausgeführt",
    "Du hast ein Konzert gemischt",
    "Du hast im Café ausgeholfen",
    "Du hast einen Garten umgegraben",
    "Du hast Kisten geschleppt",
    "Du hast ein Logo entworfen",
    "Du hast Nachhilfe gegeben",
    "Du hast ein Fahrrad geflickt",
];

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Purse {
    coins: u64,
    daily: u64,
    streak: u32,
    work: u64,
    items: BTreeMap<String, u32>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Offer {
    name: String,
    price: u64,
    role: Option<RoleId>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Economy {
    users: HashMap<UserId, Purse>,
    offers: Vec<Offer>,
    unit: String,
}

pub type Data = Guilds<Economy>;

impl Personal for Economy {
    fn about(&self, user: UserId) -> Vec<String> {
        let Some(own) = self.users.get(&user) else {
            return vec![];
        };
        let mut all = vec![say!(
            "Spielgeld: {}, Tagesserie: {}" | "Coins: {}, daily streak: {}",
            own.coins,
            own.streak
        )];
        all.extend(own.items.iter().map(|(name, n)| {
            say!("Gekauft im Shop: {n}× {name}" | "Bought in the shop: {n}× {name}")
        }));
        all
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.users.remove(&user);
    }

    fn people(&self) -> Vec<UserId> {
        self.users.keys().copied().collect()
    }
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    unit: String,
    offers: Vec<Offer>,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    store.economy.with(guild, |e| Form {
        unit: e.unit.clone(),
        offers: e.offers.clone(),
    })
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    length(form.unit.trim(), 20)?;
    if form.offers.len() > MAX_OFFERS {
        return Err(format!("Höchstens {MAX_OFFERS} Angebote im Shop."));
    }
    let mut offers: Vec<Offer> = vec![];
    for offer in form.offers {
        let name = plain(&offer.name, 50);
        if name.is_empty() {
            return Err("Jedes Angebot braucht einen Namen.".into());
        }
        let same = |o: &Offer| o.name.to_lowercase() == name.to_lowercase();
        if offers.iter().any(same) {
            return Err(format!("„{name}“ gibt es im Shop doppelt."));
        }
        if !(1..=MAX_COINS).contains(&offer.price) {
            return Err(format!("„{name}“ braucht einen Preis ab 1."));
        }
        places.assignable(offer.role)?;
        offers.push(Offer { name, ..offer });
    }
    store.economy.with(guild, |e| {
        e.unit = plain(&form.unit, 20);
        e.offers = offers;
    });
    Ok(())
}

impl Economy {
    fn unit(&self) -> &str {
        if self.unit.is_empty() {
            "🪙"
        } else {
            &self.unit
        }
    }

    /// Setzt ein Guthaben und sagt es.
    pub fn set(&mut self, user: UserId, coins: u64) -> String {
        let coins = coins.min(MAX_COINS);
        self.users.entry(user).or_default().coins = coins;
        say!(
            "<@{user}> hat jetzt **{coins}** {}." | "<@{user}> now has **{coins}** {}.",
            self.unit()
        )
    }

    pub fn earn(&mut self, user: UserId, coins: u64) {
        let purse = self.users.entry(user).or_default();
        purse.coins = purse.coins.saturating_add(coins).min(MAX_COINS);
    }

    /// Zieht den Betrag ab, wenn er da ist.
    pub fn spend(&mut self, user: UserId, coins: u64) -> bool {
        let purse = self.users.entry(user).or_default();
        let left = purse.coins.checked_sub(coins);
        purse.coins = left.unwrap_or(purse.coins);
        left.is_some()
    }

    pub fn coins(&self, user: UserId) -> u64 {
        self.users.get(&user).map_or(0, |p| p.coins)
    }

    /// Verdienst und Serie, sonst der Zeitpunkt der nächsten Abholung.
    fn daily(&mut self, user: UserId, now: u64) -> Result<(u64, u32), u64> {
        let purse = self.users.entry(user).or_default();
        if now < purse.daily + DAY {
            return Err(purse.daily + DAY);
        }
        // Wer einen ganzen Tag auslässt, beginnt von vorn.
        let kept = purse.daily > 0 && now < purse.daily + 2 * DAY;
        purse.streak = if kept { purse.streak + 1 } else { 1 };
        purse.daily = now;
        let streak = purse.streak;
        let coins = DAILY + 20 * u64::from(streak.min(30) - 1);
        self.earn(user, coins);
        Ok((coins, streak))
    }

    fn work(&mut self, user: UserId, coins: u64, now: u64) -> Result<(), u64> {
        let purse = self.users.entry(user).or_default();
        if now < purse.work + WORK_PAUSE {
            return Err(purse.work + WORK_PAUSE);
        }
        purse.work = now;
        self.earn(user, coins);
        Ok(())
    }
}

/// Belohnung aus einem anderen Modul, nur wenn es hier Spielgeld gibt.
pub fn reward(bot: &Bot, guild: GuildId, user: UserId, coins: u64) -> String {
    if !bot.has("economy") {
        return String::new();
    }
    bot.store().economy.with(guild, |e| {
        e.earn(user, coins);
        format!(" (+{coins} {})", e.unit())
    })
}

/// Guthaben und Währung für ein anderes Modul, `None` ohne Spielgeld.
pub fn purse(bot: &Bot, guild: GuildId, user: UserId) -> Option<(u64, String)> {
    let store = bot.store();
    let own = |e: &Economy| (e.coins(user), e.unit().to_owned());
    bot.has("economy").then(|| store.economy.read(guild, own))
}

/// Holt die tägliche Belohnung ab.
pub fn daily(bot: &Bot, guild: GuildId, user: UserId) -> String {
    let store = bot.store();
    store.economy.with(guild, |e| match e.daily(user, now()) {
        Ok((coins, days)) => say!(
            "🎁 Du bekommst **{coins}** {}. Serie: {days} Tage."
                | "🎁 You get **{coins}** {}. Streak: {days} days.",
            e.unit()
        ),
        Err(next) => say!(
            "Die nächste Belohnung gibt es <t:{next}:R>."
                | "Your next reward is ready <t:{next}:R>."
        ),
    })
}

pub fn balance(bot: &Bot, guild: GuildId, who: UserId) -> CreateEmbed {
    let e = bot.store().economy.get(guild);
    let purse = e.users.get(&who).cloned().unwrap_or_default();
    let items = purse.items.iter().map(|(n, c)| format!("{c}× {n}"));
    let items = items.collect::<Vec<_>>().join(", ");
    let items = if items.is_empty() {
        tr("nichts").into()
    } else {
        items
    };
    let body = say!(
        "<@{who}> hat **{}** {}\nBesitz: {items}" | "<@{who}> has **{}** {}\nOwns: {items}",
        purse.coins,
        e.unit()
    );
    embed(tr("💰 Guthaben"), body)
}

pub fn definitions() -> Vec<CreateCommand> {
    let bet = || number("einsatz", "Wie viel du setzt", 1, MAX_BET);
    let sides = [("Kopf", "kopf"), ("Zahl", "zahl")];
    vec![
        slash("money", "Spielgeld ohne echten Wert")
            .add_option(
                subcommand("balance", "Zeigt Guthaben und Besitz")
                    .add_sub_option(user("Standard: du selbst").required(false)),
            )
            .add_option(subcommand("daily", "Holt die tägliche Belohnung ab"))
            .add_option(subcommand("work", "Verdient stündlich etwas dazu"))
            .add_option(
                subcommand("pay", "Schenkt jemandem Spielgeld")
                    .add_sub_option(user("Wem"))
                    .add_sub_option(number("betrag", "Wie viel", 1, MAX_COINS)),
            )
            .add_option(subcommand("top", "Zeigt die Reichsten")),
        slash("shop", "Kauft Rollen und Dinge für Spielgeld")
            .add_option(subcommand("list", "Zeigt das Angebot"))
            .add_option(subcommand("buy", "Kauft etwas").add_sub_option(text("name", "Was", 50))),
        slash("casino", "Glücksspiele um Spielgeld ohne echten Wert")
            .add_option(subcommand("slots", "Drei gleiche gewinnen").add_sub_option(bet()))
            .add_option(
                subcommand("coinflip", "Kopf oder Zahl")
                    .add_sub_option(bet())
                    .add_sub_option(choices(text("seite", "Worauf du setzt", 10), &sides)),
            )
            .add_option(
                subcommand("roulette", "Rot, Schwarz oder eine Zahl")
                    .add_sub_option(bet())
                    .add_sub_option(text(
                        "feld",
                        "rot, schwarz, gerade, ungerade oder 0 bis 36",
                        10,
                    )),
            )
            .add_option(subcommand("blackjack", "Näher an 21 als die Bank").add_sub_option(bet())),
    ]
}

pub fn manage() -> Vec<CreateCommandOption> {
    vec![
        group("money", "Spielgeld")
            .add_sub_option(
                subcommand("set", "Setzt ein Guthaben")
                    .add_sub_option(user("Wessen"))
                    .add_sub_option(number("betrag", "Neues Guthaben", 0, MAX_COINS)),
            )
            .add_sub_option(
                subcommand("unit", "Name oder Emoji der Währung").add_sub_option(text(
                    "name",
                    "Zum Beispiel 🪙 oder Taler",
                    20,
                )),
            ),
        group("shop", "Angebote im Shop")
            .add_sub_option(
                subcommand("add", "Bietet etwas an")
                    .add_sub_option(text("name", "Was", 50))
                    .add_sub_option(number("preis", "Was es kostet", 1, MAX_COINS))
                    .add_sub_option(role("Rolle, die man dafür bekommt").required(false)),
            )
            .add_sub_option(
                subcommand("remove", "Entfernt ein Angebot")
                    .add_sub_option(text("name", "Was", 50)),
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
        "money" => money(ctx, bot, cmd, guild).await,
        "shop" => shop(ctx, bot, cmd, guild).await,
        _ => casino(ctx, bot, cmd, guild).await,
    }
}

async fn money(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let store = &store.economy;
    let (sub, options) = sub_args(cmd.data.options());
    let own = cmd.user.id;
    if matches!(sub, "set" | "unit") && !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
    }
    let target = user_arg(&options, "mitglied");
    let amount = int_arg(&options, "betrag").unwrap_or(0).max(0) as u64;
    let text = match sub {
        "top" => {
            let e = store.get(guild);
            let all = e.users.iter().map(|(u, p)| (*u, p.coins)).collect();
            let list = embed(tr("💰 Die Reichsten"), ranking(all, e.unit()));
            return kit::show(ctx, cmd, list, false).await;
        }
        "balance" => {
            let who = target.map_or(own, |u| u.id);
            return kit::show(ctx, cmd, balance(bot, guild, who), false).await;
        }
        "daily" => daily(bot, guild, own),
        "work" => {
            let (coins, job) = {
                let mut rng = rand::rng();
                (
                    rng.random_range(20..=80),
                    tr(JOBS[rng.random_range(0..JOBS.len())]),
                )
            };
            store.with(guild, |e| match e.work(own, coins, now()) {
                Ok(()) => say!(
                    "💼 {job} und **{coins}** {} verdient." | "💼 {job} and earned **{coins}** {}.",
                    e.unit()
                ),
                Err(next) => say!(
                    "Du bist müde. Arbeiten geht wieder <t:{next}:R>."
                        | "You are tired. You can work again <t:{next}:R>."
                ),
            })
        }
        "pay" => match target {
            Some(u) if u.bot || u.id == own => tr("Wähle ein anderes Mitglied.").into(),
            Some(u) => store.with(guild, |e| {
                if !e.spend(own, amount) {
                    return tr("So viel hast du nicht.").into();
                }
                e.earn(u.id, amount);
                say!(
                    "💸 <@{own}> schenkt <@{}> **{amount}** {}."
                        | "💸 <@{own}> gives <@{}> **{amount}** {}.",
                    u.id,
                    e.unit()
                )
            }),
            None => tr("Das Mitglied ist ungültig.").into(),
        },
        "set" => match target {
            Some(u) => store.with(guild, |e| e.set(u.id, amount)),
            None => tr("Das Mitglied ist ungültig.").into(),
        },
        _ => store.with(guild, |e| {
            e.unit = plain(str_arg(&options, "name"), 20);
            say!(
                "Die Währung heißt jetzt {}." | "The currency is now called {}.",
                e.unit()
            )
        }),
    };
    reply(ctx, cmd, text, false).await
}

async fn shop(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let store = &store.economy;
    let (sub, options) = sub_args(cmd.data.options());
    let name = plain(str_arg(&options, "name").trim(), 50);
    let same = |o: &Offer| o.name.to_lowercase() == name.to_lowercase();
    if sub == "list" {
        let e = store.get(guild);
        let lines = e.offers.iter().map(|o| {
            let role = o.role.map_or(String::new(), |r| format!(" (<@&{r}>)"));
            format!("**{}**{role} · {} {}", o.name, o.price, e.unit())
        });
        let body = match lines.collect::<Vec<_>>().join("\n") {
            t if t.is_empty() => tr("Noch leer. Mit `/manage shop add` kommt etwas dazu.").into(),
            t => t,
        };
        return kit::show(ctx, cmd, embed(tr("🛒 Shop"), body), false).await;
    }
    if sub == "buy" {
        cmd.defer(ctx).await?;
        let offer = store.get(guild).offers.into_iter().find(same);
        let Some(offer) = offer else {
            return finish(
                ctx,
                cmd,
                tr("Das gibt es hier nicht. Schau in `/shop list`."),
            )
            .await;
        };
        let has = cmd
            .member
            .as_ref()
            .map(|m| m.roles.as_slice())
            .unwrap_or_default();
        if offer.role.is_some_and(|r| has.contains(&r)) {
            return finish(ctx, cmd, tr("Diese Rolle hast du schon.")).await;
        }
        let user = cmd.user.id;
        if !store.with(guild, |e| e.spend(user, offer.price)) {
            return finish(ctx, cmd, tr("Dafür reicht dein Guthaben nicht.")).await;
        }
        if let Some(role) = offer.role {
            let reason = Some(tr("Im Shop gekauft"));
            if let Err(e) = ctx.http.add_member_role(guild, user, role, reason).await {
                // Ohne Ware kein Geld.
                store.with(guild, |e| e.earn(user, offer.price));
                return finish(
                    ctx,
                    cmd,
                    say!(
                        "{} Du hast nichts bezahlt." | "{} You were not charged.",
                        describe(&e)
                    ),
                )
                .await;
            }
        } else {
            store.with(guild, |e| {
                let items = &mut e.users.entry(user).or_default().items;
                *items.entry(offer.name.clone()).or_default() += 1;
            });
        }
        return finish(
            ctx,
            cmd,
            say!(
                "🛍️ Du hast **{}** gekauft." | "🛍️ You bought **{}**.",
                offer.name
            ),
        )
        .await;
    }
    if !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let role = role_arg(&options, "rolle");
    if let Some(role) = role {
        if let Err(text) = check_role(ctx, cmd, guild, role).await {
            return finish(ctx, cmd, text).await;
        }
    }
    let text = store.with(guild, |e| {
        let before = e.offers.len();
        e.offers.retain(|o| !same(o));
        if sub == "remove" {
            let gone = e.offers.len() < before;
            return if gone {
                tr("Entfernt.")
            } else {
                tr("Das gibt es nicht.")
            };
        }
        if name.is_empty() || e.offers.len() >= MAX_OFFERS {
            return tr("Der Name fehlt oder der Shop ist voll (höchstens 25 Angebote).");
        }
        e.offers.push(Offer {
            name: name.clone(),
            price: int_arg(&options, "preis").unwrap_or(1).max(1) as u64,
            role: role.map(|r| r.id),
        });
        tr("Gespeichert.")
    });
    finish(ctx, cmd, text).await
}

const REELS: [&str; 6] = ["🍒", "🍋", "🍇", "🔔", "⭐", "💎"];

/// Vielfaches des Einsatzes.
fn slots(reels: [usize; 3]) -> u64 {
    let [a, b, c] = reels;
    match () {
        _ if a == b && b == c => [6, 8, 10, 14, 20, 40][a],
        _ if a == b || b == c || a == c => 1,
        _ => 0,
    }
}

const RED_FIELDS: [u32; 18] = [
    1, 3, 5, 7, 9, 12, 14, 16, 18, 19, 21, 23, 25, 27, 30, 32, 34, 36,
];

/// Vielfaches des Einsatzes, `None` bei einem Feld, das es nicht gibt.
fn roulette(field: &str, ball: u32) -> Option<u64> {
    let win = match field.trim().to_lowercase().as_str() {
        "rot" | "red" | "rojo" | "rouge" | "vermelho" | "красное" | "merah" => {
            RED_FIELDS.contains(&ball)
        }
        "schwarz" | "black" | "negro" | "noir" | "preto" | "чёрное" | "черное" | "hitam" => {
            ball > 0 && !RED_FIELDS.contains(&ball)
        }
        "gerade" | "even" | "par" | "pair" | "чёт" | "чет" | "genap" => {
            ball > 0 && ball.is_multiple_of(2)
        }
        "ungerade" | "odd" | "impar" | "ímpar" | "impair" | "нечет" | "ganjil" => {
            ball % 2 == 1
        }
        number => {
            let number = number.parse::<u32>().ok().filter(|n| *n <= 36)?;
            return Some(if number == ball { 36 } else { 0 });
        }
    };
    Some(if win { 2 } else { 0 })
}

/// Wert einer Karte: 1 = Ass, 11 bis 13 = Bube, Dame, König.
fn value(hand: &[u8]) -> u32 {
    let sum: u32 = hand.iter().map(|c| u32::from((*c).min(10))).sum();
    if hand.contains(&1) && sum <= 11 {
        sum + 10
    } else {
        sum
    }
}

fn cards(hand: &[u8]) -> String {
    let all = hand.iter().map(|c| match c {
        1 => "A".to_owned(),
        11 => "B".into(),
        12 => "D".into(),
        13 => "K".into(),
        n => n.to_string(),
    });
    let all = all.map(|c| format!("`{c}`"));
    format!(
        "{} = **{}**",
        all.collect::<Vec<_>>().join(" "),
        value(hand)
    )
}

fn draw() -> u8 {
    rand::rng().random_range(1..=13)
}

struct Hand {
    bet: u64,
    own: Vec<u8>,
    bank: Vec<u8>,
}

/// Laufende Blackjack-Runden, eine je Mitglied.
#[derive(Default)]
pub struct Tables(Mutex<HashMap<(GuildId, UserId), Hand>>);

/// Auszahlung am Ende einer Runde.
fn payout(own: &[u8], bank: &[u8], bet: u64) -> u64 {
    let (a, b) = (value(own), value(bank));
    match () {
        _ if a > 21 => 0,
        _ if a == 21 && own.len() == 2 && !(b == 21 && bank.len() == 2) => bet * 5 / 2,
        _ if b > 21 || a > b => bet * 2,
        _ if a == b => bet,
        _ => 0,
    }
}

fn table(hand: &Hand, user: UserId) -> kit::Response {
    let body = say!(
        "Einsatz: {}\nDu: {}\nBank: {} `?`" | "Bet: {}\nYou: {}\nDealer: {} `?`",
        hand.bet,
        cards(&hand.own),
        cards(&hand.bank[..1])
    );
    let id = |what: &str| format!("blackjack:{what}:{user}");
    let buttons = vec![
        button(id("hit"), tr("Karte"), ButtonStyle::Primary),
        button(id("stand"), tr("Halten"), ButtonStyle::Secondary),
    ];
    kit::response("", false)
        .embed(embed(tr("🃏 Blackjack"), body))
        .components(rows(buttons))
}

/// Die Bank zieht, danach wird abgerechnet.
fn settle(bot: &Bot, guild: GuildId, user: UserId, mut hand: Hand) -> kit::Response {
    while value(&hand.own) <= 21 && value(&hand.bank) < 17 {
        hand.bank.push(draw());
    }
    let won = payout(&hand.own, &hand.bank, hand.bet);
    let coins = bot.store().economy.with(guild, |e| {
        e.earn(user, won);
        format!("{} {}", e.coins(user), e.unit())
    });
    let (result, colour) = match won {
        0 => (say!("Verloren (−{})" | "Lost (−{})", hand.bet), RED),
        w if w == hand.bet => (tr("Unentschieden, Einsatz zurück").into(), kit::BLUE),
        w => (say!("Gewonnen (+{})" | "Won (+{})", w - hand.bet), GREEN),
    };
    let body = say!(
        "Du: {}\nBank: {}\n\n**{result}** · Guthaben: {coins}"
            | "You: {}\nDealer: {}\n\n**{result}** · Balance: {coins}",
        cards(&hand.own),
        cards(&hand.bank)
    );
    kit::response("", false)
        .embed(embed(tr("🃏 Blackjack"), body).colour(colour))
        .components(vec![])
}

async fn casino(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    let user = cmd.user.id;
    let bet = int_arg(&options, "einsatz").unwrap_or(1).max(1) as u64;
    let bet = bet.min(MAX_BET);
    let field = str_arg(&options, "feld");
    if sub == "roulette" && roulette(field, 0).is_none() {
        let text =
            tr("Setze auf `rot`, `schwarz`, `gerade`, `ungerade` oder eine Zahl von 0 bis 36.");
        return reply(ctx, cmd, text, true).await;
    }
    if sub == "blackjack" && lock(&store.tables.0).contains_key(&(guild, user)) {
        // Die alte Nachricht kann weg sein, deshalb hier weiterspielen.
        let message = lock(&store.tables.0)
            .get(&(guild, user))
            .map(|h| table(h, user));
        if let Some(message) = message {
            let message = CreateInteractionResponse::Message(message);
            return cmd.create_response(ctx, message).await;
        }
    }
    if !store.economy.with(guild, |e| e.spend(user, bet)) {
        let text = tr("So viel hast du nicht. `/money daily` und `/money work` helfen.");
        return reply(ctx, cmd, text, true).await;
    }
    if sub == "blackjack" {
        let hand = Hand {
            bet,
            own: vec![draw(), draw()],
            bank: vec![draw(), draw()],
        };
        let message = if value(&hand.own) == 21 {
            settle(bot, guild, user, hand)
        } else {
            let message = table(&hand, user);
            lock(&store.tables.0).insert((guild, user), hand);
            message
        };
        let message = CreateInteractionResponse::Message(message);
        return cmd.create_response(ctx, message).await;
    }
    let (shown, factor) = {
        let mut rng = rand::rng();
        match sub {
            "slots" => {
                let reels = [(); 3].map(|()| rng.random_range(0..REELS.len()));
                let shown = reels.map(|r| REELS[r]).join(" ");
                (format!("🎰 {shown}"), slots(reels))
            }
            "roulette" => {
                let ball = rng.random_range(0..=36);
                let colour = match ball {
                    0 => "🟢",
                    n if RED_FIELDS.contains(&n) => "🔴",
                    _ => "⚫",
                };
                (
                    format!("🎡 {colour} {ball}"),
                    roulette(field, ball).unwrap_or(0),
                )
            }
            _ => {
                let side = if rng.random_bool(0.5) { "kopf" } else { "zahl" };
                let won = str_arg(&options, "seite") == side;
                (format!("🪙 {}", tr(side)), if won { 2 } else { 0 })
            }
        }
    };
    let text = store.economy.with(guild, |e| {
        e.earn(user, bet * factor);
        let result = match factor {
            0 => say!("Verloren (−{bet})" | "Lost (−{bet})"),
            1 => tr("Einsatz zurück").into(),
            f => say!("Gewonnen (+{})" | "Won (+{})", bet * (f - 1)),
        };
        say!(
            "{shown}\n**{result}** · Guthaben: {} {}" | "{shown}\n**{result}** · Balance: {} {}",
            e.coins(user),
            e.unit()
        )
    });
    reply(ctx, cmd, text, false).await
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let mut parts = c.data.custom_id.split(':').skip(1);
    let (what, owner) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let user = c.user.id;
    if owner != user.to_string() {
        return kit::whisper(
            ctx,
            c,
            tr("Das ist nicht dein Spiel. Starte mit `/casino blackjack`."),
        )
        .await;
    }
    let hand = lock(&bot.store().tables.0).remove(&(guild, user));
    let Some(mut hand) = hand else {
        return kit::whisper(ctx, c, tr("Diese Runde ist schon vorbei.")).await;
    };
    if what == "hit" {
        hand.own.push(draw());
    }
    let message = if what == "stand" || value(&hand.own) >= 21 {
        settle(bot, guild, user, hand)
    } else {
        let message = table(&hand, user);
        lock(&bot.store().tables.0).insert((guild, user), hand);
        message
    };
    kit::replace(ctx, c, message).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const U: UserId = UserId::new(1);

    #[test]
    fn nobody_spends_what_they_do_not_have() {
        let mut e = Economy::default();
        assert!(!e.spend(U, 1));
        e.earn(U, 10);
        assert!(!e.spend(U, 11) && e.coins(U) == 10);
        assert!(e.spend(U, 10) && e.coins(U) == 0);
        e.earn(U, u64::MAX);
        assert_eq!(e.coins(U), MAX_COINS);
    }

    #[test]
    fn daily_rewards_grow_and_reset() {
        let mut e = Economy::default();
        let t = 1_000_000;
        assert_eq!(e.daily(U, t), Ok((DAILY, 1)));
        assert_eq!(e.daily(U, t + 5), Err(t + DAY));
        assert_eq!(e.daily(U, t + DAY), Ok((DAILY + 20, 2)));
        assert_eq!(e.daily(U, t + 4 * DAY), Ok((DAILY, 1)));
        assert_eq!(e.work(U, 5, t), Ok(()));
        assert_eq!(e.work(U, 5, t), Err(t + WORK_PAUSE));
    }

    #[test]
    fn games_favour_the_house_a_little() {
        let mut paid = 0;
        for a in 0..6 {
            for b in 0..6 {
                for c in 0..6 {
                    paid += slots([a, b, c]);
                }
            }
        }
        assert!((180..216).contains(&paid), "{paid}");
        for field in ["rot", "schwarz", "gerade", "ungerade", "0", "17"] {
            let paid: u64 = (0..=36).map(|b| roulette(field, b).unwrap()).sum();
            assert_eq!(paid, 36, "{field}");
        }
        assert_eq!(roulette("37", 0), None);
        assert_eq!(roulette("blau", 0), None);
    }

    #[test]
    fn blackjack_counts_aces_and_pays() {
        assert_eq!(value(&[1, 13]), 21);
        assert_eq!(value(&[1, 1, 9]), 21);
        assert_eq!(value(&[1, 13, 12]), 21);
        assert_eq!(payout(&[1, 13], &[10, 9], 10), 25);
        assert_eq!(payout(&[1, 13], &[1, 12], 10), 10);
        assert_eq!(payout(&[10, 9], &[10, 6, 10], 10), 20);
        assert_eq!(payout(&[10, 9, 5], &[10, 6, 10], 10), 0);
        assert_eq!(payout(&[10, 7], &[10, 8], 10), 0);
    }
}
