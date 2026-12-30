//! `/menu` als Zentrale und `/help`, beide nach denselben Bereichen geordnet.

use super::{adventure, basic, cards, economy, fishing, kit, levels, music, no_mentions, pets};
use crate::discord::tr;
use crate::manager::Bot;
use serenity::all::*;

pub struct Area {
    pub key: &'static str,
    pub name: &'static str,
    emoji: &'static str,
    text: &'static str,
    pub modules: &'static [&'static str],
}

/// Dieselbe Einteilung wie im Dashboard (`areas` in `web/app.js`).
pub const AREAS: [Area; 6] = [
    Area {
        key: "audio",
        name: "Musik & Sprache",
        emoji: "🎵",
        text: "Musik hören, Sounds abspielen und eigene Sprachkanäle.",
        modules: &["music", "voice"],
    },
    Area {
        key: "safety",
        name: "Moderation & Schutz",
        emoji: "🛡️",
        text: "Regeln, Filter, Protokoll und Werkzeuge für das Team.",
        modules: &["moderation", "automod", "protection", "logs", "rules"],
    },
    Area {
        key: "community",
        name: "Community",
        emoji: "👋",
        text: "Level, Umfragen, Termine, Gewinnspiele und Rollen.",
        modules: &[
            "welcome",
            "levels",
            "community",
            "reaction",
            "poll",
            "events",
            "giveaway",
            "temproles",
            "daily",
            "confess",
        ],
    },
    Area {
        key: "games",
        name: "Spiele",
        emoji: "🎮",
        text: "Minispiele, Abenteuer, Haustiere, Angeln und Spielgeld.",
        modules: &["games", "economy", "cards", "adventure", "pets", "fishing"],
    },
    Area {
        key: "tools",
        name: "Server-Werkzeuge",
        emoji: "🧰",
        text: "Hilfe vom Team, Bewerbungen, eigene Befehle und Statistik.",
        modules: &[
            "tickets",
            "modmail",
            "applications",
            "custom",
            "stats",
            "backup",
            "ping",
            "channels",
            "bump",
        ],
    },
    Area {
        key: "web",
        name: "Internet & KI",
        emoji: "🌐",
        text: "Meldungen aus dem Netz, Übersetzer und KI-Chat.",
        modules: &["feeds", "translate", "ai"],
    },
];

/// Wer Befehle des Teams sieht. Ob sie jemand nutzen darf, prüft jeder Befehl selbst.
fn is_team(member: Option<&Member>) -> bool {
    let any = Permissions::ADMINISTRATOR
        | Permissions::MANAGE_GUILD
        | Permissions::MANAGE_ROLES
        | Permissions::MANAGE_CHANNELS
        | Permissions::MANAGE_MESSAGES
        | Permissions::MANAGE_EVENTS
        | Permissions::MODERATE_MEMBERS
        | Permissions::KICK_MEMBERS
        | Permissions::BAN_MEMBERS;
    member
        .and_then(|m| m.permissions)
        .is_some_and(|p| p.intersects(any))
}

/// Bereiche mit mindestens einem Befehl. Ohne `team` zählen nur Befehle für alle.
fn active(bot: &Bot, team: bool) -> impl Iterator<Item = &'static Area> + '_ {
    let used = move |a: &&Area| !basic::help(bot, a.modules, team).is_empty();
    AREAS.iter().filter(used)
}

fn find(bot: &Bot, key: &str, team: bool) -> Option<&'static Area> {
    active(bot, team).find(|a| a.key == key)
}

fn button(key: &str, label: &str, style: ButtonStyle) -> CreateButton {
    kit::button(format!("menu:{key}"), label, style)
}

fn button_row(items: &[(&str, &str, ButtonStyle)]) -> CreateActionRow {
    let all = items
        .iter()
        .map(|(key, label, style)| button(key, label, *style));
    CreateActionRow::Buttons(all.collect())
}

/// Schaltflächen aller Bereiche, `current` ist schon offen.
fn area_rows(bot: &Bot, kind: &str, current: &str, team: bool) -> Vec<CreateActionRow> {
    let buttons: Vec<_> = active(bot, team)
        .map(|a| {
            let label = format!("{} {}", a.emoji, tr(a.name));
            button(&format!("{kind}:{}", a.key), &label, ButtonStyle::Secondary)
                .disabled(a.key == current)
        })
        .collect();
    let rows = buttons.chunks(3);
    rows.map(|r| CreateActionRow::Buttons(r.to_vec())).collect()
}

fn page(title: &str, body: String, rows: Vec<CreateActionRow>) -> kit::Response {
    CreateInteractionResponseMessage::new()
        .embed(kit::embed(title, body))
        .components(rows)
        .allowed_mentions(no_mentions())
}

fn overview(bot: &Bot, intro: &str, team: bool) -> String {
    let lines: Vec<_> = active(bot, team)
        .map(|a| format!("{} **{}**\n{}", a.emoji, tr(a.name), tr(a.text)))
        .collect();
    match lines.is_empty() {
        true if team => tr("Auf diesem Bot ist noch kein Modul aktiv.").into(),
        true => tr("Hier gibt es noch keine Befehle für dich.").into(),
        false => format!("{intro}\n\n{}", lines.join("\n")),
    }
}

fn home(bot: &Bot, team: bool) -> kit::Response {
    let body = overview(
        bot,
        tr("Was möchtest du machen? Nur du siehst dieses Menü."),
        team,
    );
    page(tr("Hauptmenü"), body, area_rows(bot, "area", "", team))
}

/// Was man in einem Bereich direkt anklicken kann, höchstens vier Reihen.
fn actions(bot: &Bot, area: &Area) -> Vec<CreateActionRow> {
    use ButtonStyle::*;
    if area.key == "audio" && bot.has("music") {
        return vec![
            button_row(&[
                ("play", tr("Titel suchen oder Link öffnen"), Primary),
                ("upload", tr("Datei hinzufügen"), Secondary),
                ("queue", tr("Warteschlange"), Secondary),
            ]),
            button_row(&[
                ("pause", tr("Pause"), Secondary),
                ("resume", tr("Weiter"), Success),
                ("skip", tr("Überspringen"), Secondary),
                ("stop", tr("Stopp"), Danger),
            ]),
            button_row(&[
                ("quieter", tr("Leiser"), Secondary),
                ("louder", tr("Lauter"), Secondary),
                ("tone", tr("Klang"), Secondary),
                ("sounds", tr("Soundboard"), Primary),
            ]),
            button_row(&[
                ("nowplaying", tr("Jetzt läuft"), Secondary),
                ("loop", tr("Wiederholen"), Secondary),
                ("shuffle", tr("Mischen"), Secondary),
                ("favorites", tr("⭐ Favoriten"), Secondary),
                ("recent", tr("Zuletzt gespielt"), Secondary),
            ]),
        ];
    }
    let all = [
        ("rules", "rules", tr("Serverregeln"), Primary),
        ("levels", "rank", tr("Mein Level"), Primary),
        ("levels", "top", tr("Rangliste"), Secondary),
        ("economy", "daily", tr("Tagesgeld abholen"), Primary),
        ("economy", "coins", tr("Mein Guthaben"), Secondary),
        ("cards", "card", tr("Karte ziehen"), Secondary),
        ("adventure", "hero", tr("Meine Figur"), Secondary),
        ("pets", "pet", tr("Mein Haustier"), Secondary),
        ("fishing", "fish", tr("Angel auswerfen"), Secondary),
        ("tickets", "ticket", tr("Ticket öffnen"), Primary),
        ("applications", "apply", tr("Bewerben"), Primary),
        ("ping", "server", tr("Serverinfo"), Secondary),
    ];
    let buttons: Vec<_> = all
        .into_iter()
        .filter(|(module, ..)| area.modules.contains(module) && bot.has(module))
        .map(|(_, key, label, style)| match key {
            // Dieselbe Schaltfläche wie unter der Nachricht von /manage ticket setup.
            "ticket" => kit::button("ticket:open", label, style),
            "apply" => kit::button("apply:list", label, style),
            _ => button(key, label, style),
        })
        .collect();
    kit::rows(buttons)
}

fn area_page(bot: &Bot, area: &Area, team: bool) -> kit::Response {
    let mut rows = actions(bot, area);
    // Ohne Schaltflächen bleiben nur die Befehle.
    if rows.is_empty() {
        return help_page(bot, area, team);
    }
    let befehle = format!("help:{}", area.key);
    rows.push(button_row(&[
        ("home", tr("← Menü"), ButtonStyle::Secondary),
        (
            &befehle,
            tr("Alle Befehle dieses Bereichs"),
            ButtonStyle::Secondary,
        ),
    ]));
    let title = format!("{} {}", area.emoji, tr(area.name));
    page(&title, tr(area.text).into(), rows)
}

fn help_page(bot: &Bot, area: &Area, team: bool) -> kit::Response {
    let mut rows = area_rows(bot, "help", area.key, team);
    rows.push(button_row(&[(
        "home",
        tr("← Menü"),
        ButtonStyle::Secondary,
    )]));
    let title = format!("❔ {}", tr(area.name));
    page(&title, basic::help(bot, area.modules, team), rows)
}

fn help_home(bot: &Bot, team: bool) -> kit::Response {
    let body = overview(
        bot,
        tr("Wähle einen Bereich, dann siehst du seine Befehle."),
        team,
    );
    let mut rows = area_rows(bot, "help", "", team);
    rows.push(button_row(&[(
        "home",
        tr("← Menü"),
        ButtonStyle::Secondary,
    )]));
    page(tr("❔ Befehle"), body, rows)
}

pub async fn open(ctx: &Context, bot: &Bot, cmd: &CommandInteraction) -> serenity::Result<()> {
    let message = home(bot, is_team(cmd.member.as_deref())).ephemeral(true);
    cmd.create_response(ctx, CreateInteractionResponse::Message(message))
        .await
}

pub fn help_definition(bot: &Bot) -> CreateCommand {
    let command = super::slash("help", "Zeigt die Befehle, nach Bereichen geordnet");
    let areas: Vec<_> = active(bot, true).map(|a| (a.name, a.key)).collect();
    if areas.is_empty() {
        return command;
    }
    let option = kit::text("bereich", "Direkt zu einem Bereich", 20).required(false);
    command.add_option(kit::choices(option, &areas))
}

pub async fn help(ctx: &Context, bot: &Bot, cmd: &CommandInteraction) -> serenity::Result<()> {
    let options = cmd.data.options();
    let team = is_team(cmd.member.as_deref());
    let area = find(bot, super::str_arg(&options, "bereich"), team);
    let message = area.map_or_else(|| help_home(bot, team), |a| help_page(bot, a, team));
    let message = CreateInteractionResponse::Message(message.ephemeral(true));
    cmd.create_response(ctx, message).await
}

const CONTROLS: &[&str] = &[
    "pause",
    "resume",
    "queue",
    "skip",
    "stop",
    "quieter",
    "louder",
    "tone",
    // Stehen noch unter älteren Nachrichten.
    "bass",
    "effect",
    "loop",
    "shuffle",
    "nowplaying",
    "sounds",
    "like",
    "favorites",
    "recent",
];

/// Schaltflächen der Suche und des Soundboards tragen ihren Titel im Namen.
fn is_track(key: &str) -> bool {
    ["local://", "sound:", music::search::WATCH]
        .iter()
        .any(|start| key.starts_with(start))
}

/// Seiten des Menüs ersetzen die offene Seite, statt eine neue Nachricht zu senden.
fn turn(bot: &Bot, key: &str, team: bool) -> Option<kit::Response> {
    match key.split_once(':') {
        None if key == "home" => Some(home(bot, team)),
        None if key == "help" => Some(help_home(bot, team)),
        Some(("area", area)) => {
            Some(find(bot, area, team).map_or_else(|| home(bot, team), |a| area_page(bot, a, team)))
        }
        Some(("help", area)) => Some(
            find(bot, area, team).map_or_else(|| help_home(bot, team), |a| help_page(bot, a, team)),
        ),
        _ => None,
    }
}

pub async fn button_pressed(
    ctx: &Context,
    bot: &Bot,
    c: &ComponentInteraction,
) -> serenity::Result<()> {
    let key = c.data.custom_id.strip_prefix("menu:").unwrap_or_default();
    let mut message = CreateInteractionResponseMessage::new()
        .ephemeral(true)
        .allowed_mentions(no_mentions());
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    if let Some(page) = turn(bot, key, is_team(c.member.as_ref())) {
        return kit::replace(ctx, c, page).await;
    }
    let user = c.user.id;
    match key {
        "server" if bot.has("ping") => {
            let summary = ctx
                .cache
                .guild(guild)
                .map(|g| {
                    say!(
                        "**{}**\n{} Mitglieder · {} Kanäle" | "**{}**\n{} members · {} channels",
                        g.name,
                        g.member_count,
                        g.channels.len()
                    )
                })
                .unwrap_or_else(|| say!("Server-ID {guild}" | "Server ID {guild}"));
            message = message.content(summary);
        }
        "rules" if bot.has("rules") => {
            let config = bot.config();
            let text = if config.rules.is_empty() {
                tr("Noch keine Regeln hinterlegt.")
            } else {
                &config.rules
            };
            message = message.embed(
                CreateEmbed::new()
                    .title(tr("Serverregeln"))
                    .description(text),
            );
        }
        "rank" if bot.has("levels") => {
            message = message.embed(kit::embed(
                tr("⭐ Dein Level"),
                levels::own(bot, guild, user),
            ));
        }
        "top" if bot.has("levels") => message = message.embed(levels::top(bot, guild)),
        "daily" if bot.has("economy") => {
            message = message.content(economy::daily(bot, guild, user));
        }
        "coins" if bot.has("economy") => {
            message = message.embed(economy::balance(bot, guild, user));
        }
        "card" if bot.has("cards") => {
            message = cards::draw(bot, guild, user)
                .unwrap_or_else(|text| kit::response(text, true))
                .ephemeral(true);
        }
        "hero" if bot.has("adventure") => {
            message = adventure::own(bot, guild, user).ephemeral(true);
        }
        "pet" if bot.has("pets") => message = pets::own(bot, guild, user).ephemeral(true),
        "fish" if bot.has("fishing") => {
            message = fishing::own(bot, guild, user).ephemeral(true);
        }
        _ if bot.has("music") && (key == "upload" || key.starts_with("bind:")) => {
            return music::upload::prompt(ctx, c, guild, key).await;
        }
        "play" if bot.has("music") => {
            let field = CreateInputText::new(InputTextStyle::Short, tr("Titel oder Link"), "query")
                .placeholder(tr("Name oder Link (Video, Playlist, Livestream …)"))
                .min_length(1)
                .max_length(1000);
            let modal = CreateModal::new("menu:query", tr("Musik suchen"))
                .components(vec![CreateActionRow::InputText(field)]);
            return c
                .create_response(ctx, CreateInteractionResponse::Modal(modal))
                .await;
        }
        _ if bot.has("music") && (CONTROLS.contains(&key) || is_track(key)) => {
            let req = music::Request::button(bot, c, guild);
            if key == "tone" {
                return req.open_tone(ctx).await;
            }
            if key == "sounds" {
                return music::sounds::list(ctx, &req).await;
            }
            if matches!(key, "favorites" | "recent") {
                return music::playlists::on_button(ctx, &req, key).await;
            }
            if let Some(name) = key.strip_prefix("sound:") {
                return music::sounds::play(ctx, &req, name).await;
            }
            // Nur Titel haben einen Wert, die übrigen Schaltflächen sind der Befehl selbst.
            let (name, value) = match is_track(key) {
                true => ("play", key),
                false => (key, ""),
            };
            return req.run(ctx, name, value, true).await;
        }
        _ => message = message.content(tr("Diese Funktion ist deaktiviert. Öffne /menu erneut.")),
    }
    c.create_response(ctx, CreateInteractionResponse::Message(message))
        .await
}

pub async fn modal(ctx: &Context, bot: &Bot, m: &ModalInteraction) -> serenity::Result<()> {
    let value = m
        .data
        .components
        .iter()
        .flat_map(|row| &row.components)
        .find_map(|part| match part {
            ActionRowComponent::InputText(input) if input.custom_id == "query" => {
                input.value.as_deref()
            }
            _ => None,
        });
    if let (true, Some(guild), Some(query)) = (bot.has("music"), m.guild_id, value) {
        return music::Request::modal(bot, m, guild)
            .run(ctx, "play", query, true)
            .await;
    }
    m.create_response(
        ctx,
        CreateInteractionResponse::Message(
            CreateInteractionResponseMessage::new()
                .ephemeral(true)
                .content(tr("Musik nicht verfügbar. Öffne /menu erneut.")),
        ),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::MODULES;
    use std::collections::HashSet;

    /// Prüft Discords Grenzen und liefert alle Kennungen der Schaltflächen.
    fn ids(message: kit::Response) -> Vec<String> {
        let json = serde_json::to_value(message).unwrap();
        let body = json["embeds"][0]["description"].as_str().unwrap();
        assert!((1..=4096).contains(&body.chars().count()));
        let rows = json["components"].as_array().unwrap();
        assert!(rows.len() <= 5);
        let mut all = vec![];
        for row in rows {
            let buttons = row["components"].as_array().unwrap();
            assert!((1..=5).contains(&buttons.len()));
            for b in buttons {
                assert!(b["label"].as_str().unwrap().chars().count() <= 80);
                all.push(b["custom_id"].as_str().unwrap().to_owned());
            }
        }
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
        all
    }

    #[test]
    fn every_module_has_one_area_shared_with_the_dashboard() {
        let mut all: Vec<_> = AREAS.iter().flat_map(|a| a.modules).copied().collect();
        all.sort_unstable();
        let mut expected = MODULES.to_vec();
        expected.sort_unstable();
        assert_eq!(all, expected);
        let script = include_str!("../../web/app.js");
        let script = script.split_whitespace().collect::<Vec<_>>().join(" ");
        for area in &AREAS {
            let list = area.modules.join(" ");
            let line = format!("\"{}\", \"{}\", \"{list}\"", area.key, area.name);
            assert!(script.contains(&line), "{line}");
        }
    }

    #[test]
    fn every_form_is_offered_in_the_dashboard() {
        let script = include_str!("../../web/app.js");
        let start = script.find("const adjustable =").unwrap();
        let list = script[start..].split('"').nth(1).unwrap();
        let offered: HashSet<_> = list.split(' ').collect();
        let mut expected: HashSet<_> = crate::discord::settings::FORMS.into_iter().collect();
        expected.insert("feeds");
        // Gilt für jeden Server, egal welche Module laufen.
        expected.remove("privacy");
        assert_eq!(offered, expected);
        // Der Baukasten ist so groß, dass er bei der Seite des Bots steht.
        let page = include_str!("../../web/bot.js");
        for module in offered.into_iter().chain(["privacy"]) {
            let form = script.contains(&format!("\n  {module}: {{\n    intro:"))
                || page.contains(&format!("\nsettingForms.{module} = {{\n  intro:"));
            assert!(form, "{module}");
        }
    }

    #[test]
    fn packages_of_the_dashboard_use_known_modules() {
        let script = include_str!("../../web/app.js");
        let start = script.find("const packs = [").unwrap();
        let list = &script[start..start + script[start..].find("].map").unwrap()];
        // Je Paket: Kennung, Name, Module und Text.
        let texts: Vec<_> = list.split('"').skip(1).step_by(2).collect();
        assert_eq!(texts.len(), 4 * 4);
        for pack in texts.chunks(4).take(3) {
            assert!(pack[0].starts_with("pack:"));
            for module in pack[2].split(' ') {
                assert!(MODULES.contains(&module), "{module}");
            }
        }
    }

    #[test]
    fn menu_shows_only_active_areas() {
        for team in [true, false] {
            assert!(ids(home(&Bot::for_test(&[]), team)).is_empty());
            let rules = Bot::for_test(&["rules"]);
            assert_eq!(ids(home(&rules, team)), ["menu:area:safety"]);
            assert_eq!(ids(home(&Bot::for_test(&MODULES), team)).len(), 6);
            assert!(turn(&rules, "area:games", team).is_some());
        }
    }

    #[test]
    fn members_do_not_see_areas_of_the_team() {
        let bot = Bot::for_test(&["logs", "music"]);
        assert_eq!(ids(home(&bot, false)), ["menu:area:audio"]);
        assert_eq!(ids(home(&bot, true)).len(), 2);
        // Alte Schaltflächen führen zur Übersicht statt in den Bereich.
        let page = turn(&bot, "help:safety", false).unwrap();
        let json = serde_json::to_string(&page).unwrap();
        assert!(!json.contains("/logs") && ids(page).contains(&"menu:help:audio".into()));
        let json = |team| serde_json::to_string(&turn(&bot, "help:audio", team)).unwrap();
        assert!(!json(false).contains("/dj") && json(true).contains("/dj"));
    }

    #[test]
    fn pages_lead_everywhere_and_back() {
        let bot = Bot::for_test(&MODULES);
        for area in &AREAS {
            for kind in ["area", "help"] {
                for team in [true, false] {
                    let page = turn(&bot, &format!("{kind}:{}", area.key), team).unwrap();
                    assert!(ids(page).contains(&"menu:home".to_owned()));
                }
            }
        }
        for (area, id, module) in [
            ("audio", "menu:play", "music"),
            ("audio", "menu:upload", "music"),
            ("audio", "menu:favorites", "music"),
            ("audio", "menu:recent", "music"),
            ("safety", "menu:rules", "rules"),
            ("community", "menu:rank", "levels"),
            ("games", "menu:daily", "economy"),
            ("games", "menu:card", "cards"),
            ("games", "menu:hero", "adventure"),
            ("games", "menu:pet", "pets"),
            ("games", "menu:fish", "fishing"),
            ("tools", "ticket:open", "tickets"),
            ("tools", "apply:list", "applications"),
            ("tools", "menu:server", "ping"),
        ] {
            let show = |modules: &[&str]| {
                let page = turn(&Bot::for_test(modules), &format!("area:{area}"), true).unwrap();
                ids(page).contains(&id.to_owned())
            };
            assert!(show(&MODULES), "{id}");
            let others: Vec<_> = MODULES.into_iter().filter(|m| *m != module).collect();
            assert!(!show(&others), "{id}");
        }
    }

    #[test]
    fn help_shows_one_area_at_a_time() {
        let bot = Bot::for_test(&MODULES);
        for area in &AREAS {
            let text = basic::help(&bot, area.modules, true);
            for module in MODULES {
                let own = basic::help(&Bot::for_test(&[module]), &[module], true);
                assert!(!own.is_empty(), "{module}");
                let mut lines = own.lines().filter(|l| l.starts_with('`'));
                assert_eq!(
                    lines.all(|l| text.contains(l)),
                    area.modules.contains(&module),
                    "{module}"
                );
            }
        }
    }
}
