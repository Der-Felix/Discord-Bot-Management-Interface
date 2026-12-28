//! Sammelspiel mit eigenen Figuren: ziehen, sammeln, tauschen.

use crate::discord::{is_english, tr};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use rand::Rng;
use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, CommandInteraction, ComponentInteraction, Context, CreateAllowedMentions,
    CreateCommand, CreateEmbed, CreateInteractionResponse, GuildId, UserId,
};

use super::{
    economy::reward,
    kit::{self, button, embed, now, ranking, response, rows, text, user, user_arg, Guilds},
    privacy::Personal,
    reply, slash, str_arg, sub_args, subcommand,
};
use crate::manager::{lock, Bot};

/// So viele Züge sammeln sich höchstens an, einer je Stunde.
const MAX_PULLS: u64 = 5;
const HOUR: u64 = 3600;
const OFFER_TIME: Duration = Duration::from_secs(600);

struct Rarity {
    name: &'static str,
    colour: u32,
    /// Von 1000 Zügen.
    chance: u32,
    /// Was eine doppelte Karte beim Verkauf bringt.
    coins: u64,
}

const RARITIES: [Rarity; 5] = [
    Rarity {
        name: "Gewöhnlich",
        colour: 0x95a5a6,
        chance: 600,
        coins: 5,
    },
    Rarity {
        name: "Ungewöhnlich",
        colour: 0x2ecc71,
        chance: 250,
        coins: 15,
    },
    Rarity {
        name: "Selten",
        colour: 0x3498db,
        chance: 110,
        coins: 50,
    },
    Rarity {
        name: "Episch",
        colour: 0x9b59b6,
        chance: 35,
        coins: 200,
    },
    Rarity {
        name: "Legendär",
        colour: 0xf1c40f,
        chance: 5,
        coins: 1500,
    },
];

struct Card {
    rarity: usize,
    icon: &'static str,
    name: &'static str,
    text: &'static str,
    english: &'static str,
}

/// Die Position ist die gespeicherte Kennung: neue Karten nur hinten anfügen.
fn deck() -> &'static [Card] {
    static DECK: OnceLock<Vec<Card>> = OnceLock::new();
    DECK.get_or_init(|| {
        let lines = include_str!("cards.txt").lines();
        let cards = lines.filter_map(|l| {
            let mut p = l.split('|');
            Some(Card {
                rarity: p.next()?.parse().ok().filter(|r| *r < RARITIES.len())?,
                icon: p.next()?,
                name: p.next()?,
                text: p.next()?,
                english: p.next()?,
            })
        });
        cards.collect()
    })
}

impl Card {
    fn label(&self) -> String {
        format!("{} {}", self.icon, self.name)
    }

    fn embed(&self) -> CreateEmbed {
        let r = &RARITIES[self.rarity];
        let text = match is_english() {
            true => self.english,
            false => self.text,
        };
        embed(self.label(), text)
            .colour(r.colour)
            .field(tr("Seltenheit"), tr(r.name), true)
    }
}

/// Karte zu einem getippten Namen, auch zu einem eindeutigen Anfang.
fn find(name: &str) -> Option<usize> {
    let name = name.trim().to_lowercase();
    let names = || deck().iter().map(|c| c.name.to_lowercase()).enumerate();
    let exact = names().find(|(_, n)| *n == name).map(|(i, _)| i);
    exact.or_else(|| {
        let mut close = names().filter(|(_, n)| !name.is_empty() && n.contains(&name));
        let first = close.next().map(|(i, _)| i);
        first.filter(|_| close.next().is_none())
    })
}

fn pull(rng: &mut impl Rng) -> usize {
    let mut at = rng.random_range(0..1000);
    let rarity = RARITIES.iter().position(|r| {
        let hit = at < r.chance;
        at = at.saturating_sub(r.chance);
        hit
    });
    let rarity = rarity.unwrap_or(0);
    let all: Vec<_> = (0..deck().len())
        .filter(|i| deck()[*i].rarity == rarity)
        .collect();
    all[rng.random_range(0..all.len())]
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Album {
    cards: BTreeMap<usize, u32>,
    /// Bis hierhin sind die Züge verbraucht.
    used: u64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cards {
    albums: HashMap<UserId, Album>,
}

pub type Data = Guilds<Cards>;

impl Personal for Cards {
    fn about(&self, user: UserId) -> Vec<String> {
        let own = self.albums.get(&user).into_iter();
        own.map(|a| {
            say!(
                "Sammelkarten: {} verschiedene, zusammen {}"
                    | "Trading cards: {} different ones, {} in total",
                a.cards.len(),
                a.cards.values().map(|n| u64::from(*n)).sum::<u64>()
            )
        })
        .collect()
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.albums.remove(&user);
    }

    fn people(&self) -> Vec<UserId> {
        self.albums.keys().copied().collect()
    }
}

impl Album {
    fn ready(&self, now: u64) -> u64 {
        (now.saturating_sub(self.used) / HOUR).min(MAX_PULLS)
    }

    /// Verbraucht einen Zug, sonst der Zeitpunkt des nächsten.
    fn take_turn(&mut self, now: u64) -> Result<u64, u64> {
        let ready = self.ready(now);
        if ready == 0 {
            return Err(self.used + HOUR);
        }
        // Mehr als das Höchstmaß verfällt.
        self.used = self.used.max(now - MAX_PULLS * HOUR) + HOUR;
        Ok(ready - 1)
    }

    fn remove(&mut self, card: usize) -> bool {
        let Some(count) = self.cards.get_mut(&card) else {
            return false;
        };
        *count -= 1;
        if *count == 0 {
            self.cards.remove(&card);
        }
        true
    }
}

impl Cards {
    fn trade(&mut self, t: &Trade) -> bool {
        let has = |user, card| {
            self.albums
                .get(&user)
                .is_some_and(|a| a.cards.contains_key(&card))
        };
        if !has(t.from, t.give) || !has(t.to, t.want) {
            return false;
        }
        for (loser, winner, card) in [(t.from, t.to, t.give), (t.to, t.from, t.want)] {
            self.albums.entry(loser).or_default().remove(card);
            *self
                .albums
                .entry(winner)
                .or_default()
                .cards
                .entry(card)
                .or_default() += 1;
        }
        true
    }
}

#[derive(Clone)]
struct Trade {
    from: UserId,
    to: UserId,
    give: usize,
    want: usize,
    at: Instant,
}

/// Offene Tauschangebote.
#[derive(Default)]
pub struct Trades(Mutex<(u64, HashMap<u64, Trade>)>);

pub fn definition() -> CreateCommand {
    let card = |name: &str, about: &str| text(name, about, 40);
    slash("cards", "Sammelt Karten mit eigenen Figuren")
        .add_option(subcommand("pull", "Zieht eine Karte, ein Zug je Stunde"))
        .add_option(
            subcommand("album", "Zeigt eine Sammlung")
                .add_sub_option(user("Standard: du selbst").required(false)),
        )
        .add_option(subcommand("show", "Zeigt eine Karte").add_sub_option(card("karte", "Welche")))
        .add_option(
            subcommand("trade", "Bietet einen Tausch an")
                .add_sub_option(user("Mit wem"))
                .add_sub_option(card("gibst", "Diese Karte gibst du"))
                .add_sub_option(card("bekommst", "Diese Karte willst du")),
        )
        .add_option(subcommand(
            "sell",
            "Verkauft alle doppelten Karten für Spielgeld",
        ))
        .add_option(subcommand("top", "Zeigt die größten Sammlungen"))
}

/// Zieht eine Karte. Ein Fehler nennt den nächsten freien Zug.
pub fn draw(bot: &Bot, guild: GuildId, user: UserId) -> Result<kit::Response, String> {
    let card = pull(&mut rand::rng());
    let result = bot.store().cards.with(guild, |c| {
        let album = c.albums.entry(user).or_default();
        let left = album.take_turn(now())?;
        let count = album.cards.entry(card).or_default();
        *count += 1;
        Ok((left, *count))
    });
    let (left, count) = result.map_err(|next: u64| {
        say!("Der nächste Zug ist <t:{next}:R> bereit." | "Your next draw is ready <t:{next}:R>.")
    })?;
    let state = if count == 1 {
        tr("✨ Neu!").into()
    } else {
        say!("Davon hast du jetzt {count}." | "You now have {count} of these.")
    };
    let e = deck()[card].embed().field(tr("Sammlung"), state, true);
    let text = say!(
        "<@{user}> zieht eine Karte. Noch {left} Züge."
            | "<@{user}> draws a card. {left} draws left."
    );
    Ok(response(text, false).embed(e))
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    let own = cmd.user.id;
    match sub {
        "pull" => match draw(bot, guild, own) {
            Ok(message) => {
                let message = CreateInteractionResponse::Message(message);
                cmd.create_response(ctx, message).await
            }
            Err(text) => reply(ctx, cmd, text, true).await,
        },
        "album" => {
            let who = user_arg(&options, "mitglied").map_or(own, |u| u.id);
            let album = store
                .cards
                .get(guild)
                .albums
                .remove(&who)
                .unwrap_or_default();
            let mut body = say!(
                "<@{who}> hat **{}** von {} Karten." | "<@{who}> has **{}** of {} cards.",
                album.cards.len(),
                deck().len()
            );
            for (i, r) in RARITIES.iter().enumerate().rev() {
                let own = album
                    .cards
                    .iter()
                    .filter_map(|(c, n)| Some((deck().get(*c)?, n)));
                let own = own.filter(|(c, _)| c.rarity == i).map(|(c, n)| match n {
                    1 => c.label(),
                    n => format!("{} ×{n}", c.label()),
                });
                let own = own.collect::<Vec<_>>();
                if !own.is_empty() {
                    body.push_str(&format!("\n\n**{}**\n{}", r.name, own.join(", ")));
                }
            }
            kit::show(ctx, cmd, embed(tr("🎴 Sammlung"), body), false).await
        }
        "show" => match find(str_arg(&options, "karte")) {
            Some(i) => {
                let all = store.cards.get(guild).albums;
                let count = all.values().filter(|a| a.cards.contains_key(&i)).count();
                let e = deck()[i]
                    .embed()
                    .field(tr("Besitzen"), count.to_string(), true);
                kit::show(ctx, cmd, e, false).await
            }
            None => reply(ctx, cmd, tr("Diese Karte gibt es nicht."), true).await,
        },
        "trade" => {
            let give = find(str_arg(&options, "gibst"));
            let want = find(str_arg(&options, "bekommst"));
            let other = user_arg(&options, "mitglied").filter(|u| !u.bot && u.id != own);
            let (Some(give), Some(want), Some(other)) = (give, want, other) else {
                let text = tr("Prüfe die Kartennamen und wähle ein anderes Mitglied.");
                return reply(ctx, cmd, text, true).await;
            };
            let all = store.cards.get(guild).albums;
            let has = |u: UserId, c| all.get(&u).is_some_and(|a| a.cards.contains_key(&c));
            if !has(own, give) || !has(other.id, want) {
                return reply(ctx, cmd, tr("Eine der Karten fehlt in der Sammlung."), true).await;
            }
            let id = {
                let mut all = lock(&store.trades.0);
                all.1.retain(|_, t| t.at.elapsed() < OFFER_TIME);
                all.0 += 1;
                let id = all.0;
                let trade = Trade {
                    from: own,
                    to: other.id,
                    give,
                    want,
                    at: Instant::now(),
                };
                all.1.insert(id, trade);
                id
            };
            let text = say!(
                "🔄 <@{}>, <@{own}> bietet dir **{}** für dein(e) **{}**."
                    | "🔄 <@{}>, <@{own}> offers you **{}** for your **{}**.",
                other.id,
                deck()[give].label(),
                deck()[want].label()
            );
            let buttons = vec![
                button(
                    format!("cards:yes:{id}"),
                    tr("Tauschen"),
                    ButtonStyle::Success,
                ),
                button(
                    format!("cards:no:{id}"),
                    tr("Ablehnen"),
                    ButtonStyle::Danger,
                ),
            ];
            let message = response(text, false)
                .allowed_mentions(CreateAllowedMentions::new().users([other.id]))
                .components(rows(buttons));
            cmd.create_response(ctx, CreateInteractionResponse::Message(message))
                .await
        }
        "sell" => {
            if !bot.has("economy") {
                return reply(
                    ctx,
                    cmd,
                    tr("Dafür muss das Modul „Spielgeld“ aktiv sein."),
                    true,
                )
                .await;
            }
            let (count, coins) = store.cards.with(guild, |c| {
                let album = c.albums.entry(own).or_default();
                let (mut count, mut coins) = (0, 0);
                for (card, n) in &mut album.cards {
                    let extra = u64::from(*n - 1);
                    let rarity = deck().get(*card).map_or(0, |c| c.rarity);
                    count += extra;
                    coins += extra * RARITIES[rarity].coins;
                    *n = 1;
                }
                (count, coins)
            });
            let text = match count {
                0 => tr("Du hast keine doppelten Karten.").into(),
                n => say!(
                    "{n} doppelte Karten verkauft.{}" | "Sold {n} duplicate cards.{}",
                    reward(bot, guild, own, coins)
                ),
            };
            reply(ctx, cmd, text, false).await
        }
        _ => {
            let all = store.cards.get(guild).albums;
            let all = all
                .iter()
                .map(|(u, a)| (*u, a.cards.len() as u64))
                .collect();
            kit::show(
                ctx,
                cmd,
                embed(tr("🎴 Größte Sammlungen"), ranking(all, tr("Karten"))),
                false,
            )
            .await
        }
    }
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let store = bot.store();
    let mut parts = c.data.custom_id.split(':').skip(1);
    let yes = parts.next() == Some("yes");
    let id = parts
        .next()
        .and_then(|p| p.parse::<u64>().ok())
        .unwrap_or(0);
    let trade = lock(&store.trades.0).1.get(&id).cloned();
    let Some(t) = trade.filter(|t| t.at.elapsed() < OFFER_TIME) else {
        return kit::whisper(ctx, c, tr("Dieses Angebot ist abgelaufen.")).await;
    };
    // Anbieten und zurückziehen darf, wer fragt, annehmen nur die andere Person.
    if c.user.id != t.to && (yes || c.user.id != t.from) {
        return kit::whisper(ctx, c, tr("Dieses Angebot ist nicht für dich.")).await;
    }
    if lock(&store.trades.0).1.remove(&id).is_none() {
        return kit::whisper(ctx, c, tr("Dieses Angebot ist abgelaufen.")).await;
    }
    let text = match () {
        _ if !yes => tr("Der Tausch wurde abgelehnt.").to_owned(),
        _ if store.cards.with(guild, |c| c.trade(&t)) => say!(
            "✅ Getauscht: <@{}> bekommt **{}**, <@{}> bekommt **{}**."
                | "✅ Traded: <@{}> gets **{}**, <@{}> gets **{}**.",
            t.to,
            deck()[t.give].label(),
            t.from,
            deck()[t.want].label()
        ),
        _ => tr("Eine der Karten ist nicht mehr da.").into(),
    };
    kit::replace(ctx, c, response(text, false).components(vec![])).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn deck_is_complete() {
        assert_eq!(deck().len(), include_str!("cards.txt").lines().count());
        let names: HashSet<_> = deck().iter().map(|c| c.name.to_lowercase()).collect();
        assert_eq!(names.len(), deck().len());
        assert_eq!(RARITIES.iter().map(|r| r.chance).sum::<u32>(), 1000);
        for i in 0..RARITIES.len() {
            assert!(deck().iter().any(|c| c.rarity == i));
        }
        assert_eq!(find("knollo"), Some(1));
        assert_eq!(find("zeitweber"), Some(deck().len() - 1));
        assert_eq!((find("bert"), find("")), (None, None));
        let mut rng = rand::rng();
        assert!((0..2000).all(|_| pull(&mut rng) < deck().len()));
    }

    #[test]
    fn turns_come_back_every_hour() {
        let mut a = Album::default();
        let t = 1_000_000;
        for left in (0..MAX_PULLS).rev() {
            assert_eq!(a.take_turn(t), Ok(left));
        }
        assert_eq!(a.take_turn(t), Err(t + HOUR));
        assert_eq!(a.take_turn(t + HOUR), Ok(0));
        assert_eq!(a.ready(t + 100 * HOUR), MAX_PULLS);
    }

    #[test]
    fn trades_move_exactly_one_card_each() {
        let (a, b) = (UserId::new(1), UserId::new(2));
        let mut c = Cards::default();
        c.albums.entry(a).or_default().cards = BTreeMap::from([(0, 2)]);
        c.albums.entry(b).or_default().cards = BTreeMap::from([(5, 1)]);
        let t = Trade {
            from: a,
            to: b,
            give: 0,
            want: 5,
            at: Instant::now(),
        };
        assert!(c.trade(&t));
        assert_eq!(c.albums[&a].cards, BTreeMap::from([(0, 1), (5, 1)]));
        assert_eq!(c.albums[&b].cards, BTreeMap::from([(0, 1)]));
        // Die gewünschte Karte ist weg, also ändert sich nichts.
        assert!(!c.trade(&t));
        assert_eq!(c.albums[&a].cards.len(), 2);
    }
}
