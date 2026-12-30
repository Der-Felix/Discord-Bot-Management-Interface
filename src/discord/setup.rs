//! `/setup`: führt durch die Einrichtung und nennt fehlende Rechte.

use crate::discord::{speak, spoken, tr, Language};
use serde_json::{json, Value};
use std::collections::HashMap;

use serenity::all::{
    ButtonStyle, ChannelId, ChannelType, CommandInteraction, ComponentInteraction,
    ComponentInteractionDataKind as Kind, Context, CreateActionRow, CreateButton, CreateCommand,
    CreateEmbed, CreateSelectMenu, CreateSelectMenuKind, CreateSelectMenuOption,
    EditInteractionResponse, GuildId, Member, Permissions, Role, RoleId,
};

use super::{
    kit::{self, allowed, button, may},
    reaction::check_member,
    reply,
    settings::{self, Form, Places},
    slash,
};
use crate::manager::Bot;

/// Module mit eigener Seite, in dieser Reihenfolge.
const STEPS: [(&str, &str); 4] = [
    ("welcome", "Begrüßung"),
    ("logs", "Protokoll"),
    ("tickets", "Tickets"),
    ("levels", "Level"),
];

/// Ohne diese Rechte läuft kein Modul richtig.
const BASE: &[u32] = &[10, 11, 14, 15, 16, 18, 38];

/// Zusätzliche Rechte je Modul als Bitnummern, wie `rights` in `web/app.js`.
const RIGHTS: [(&str, &[u32]); 22] = [
    ("custom", &[6, 13, 28, 35]),
    ("music", &[20, 21]),
    ("reaction", &[6, 28]),
    ("moderation", &[1, 2, 4, 13, 27, 28, 40]),
    ("poll", &[49]),
    ("welcome", &[28]),
    ("automod", &[5, 40]),
    ("logs", &[7]),
    ("protection", &[1, 2, 4, 28, 40]),
    ("tickets", &[4, 28]),
    ("modmail", &[6, 34, 35]),
    ("applications", &[28]),
    ("backup", &[4, 28]),
    ("levels", &[28]),
    ("community", &[6]),
    ("stats", &[4, 5]),
    ("voice", &[4, 20, 21, 24, 28]),
    ("economy", &[28]),
    ("games", &[6]),
    ("channels", &[6, 13, 35]),
    ("temproles", &[28]),
    ("daily", &[35]),
];

/// Bezeichnungen der Rechte, in der Reihenfolge der Anzeige.
const NAMES: [(u32, &str); 23] = [
    (10, "Kanäle ansehen"),
    (11, "Nachrichten senden"),
    (14, "Links einbetten"),
    (15, "Dateien anhängen"),
    (16, "Nachrichtenverlauf anzeigen"),
    (18, "Externe Emojis verwenden"),
    (38, "Nachrichten in Threads senden"),
    (35, "Öffentliche Threads erstellen"),
    (34, "Threads verwalten"),
    (28, "Rollen verwalten"),
    (4, "Kanäle verwalten"),
    (5, "Server verwalten"),
    (7, "Audit-Log einsehen"),
    (1, "Mitglieder kicken"),
    (2, "Mitglieder bannen"),
    (40, "Mitglieder moderieren"),
    (13, "Nachrichten verwalten"),
    (27, "Nicknames verwalten"),
    (6, "Reaktionen hinzufügen"),
    (49, "Umfragen erstellen"),
    (20, "Verbinden"),
    (21, "Sprechen"),
    (24, "Mitglieder verschieben"),
];

/// Was der Bot in einem Kanal braucht, um dort zu schreiben.
const WRITE: &[u32] = &[10, 11, 14, 15];

pub(super) fn needed(bot: &Bot) -> Vec<u32> {
    needed_for(&bot.config().modules)
}

/// Adresse zum Einladen, mit genau den Rechten, die diese Module brauchen.
pub(crate) fn invite(app: &str, modules: &[String]) -> String {
    format!(
        "https://discord.com/oauth2/authorize?client_id={app}\
         &scope=bot%20applications.commands&permissions={}",
        bits(&needed_for(modules))
    )
}

fn needed_for(modules: &[String]) -> Vec<u32> {
    let extra = RIGHTS
        .iter()
        .filter(|(m, _)| modules.iter().any(|own| own == m));
    let mut all = BASE.to_vec();
    all.extend(extra.flat_map(|(_, bits)| bits.iter()));
    all.sort_unstable();
    all.dedup();
    all
}

fn bits(all: &[u32]) -> u64 {
    all.iter().fold(0, |sum, bit| sum | 1 << bit)
}

pub(super) fn lacking(need: Permissions) -> String {
    let names = spelled(need);
    say!(
        "Dafür fehlt dir auf diesem Server: {names}."
            | "You lack this permission on the server: {names}."
    )
}

/// Rechte mit den Namen, unter denen sie in Discord stehen.
pub(super) fn spelled(need: Permissions) -> String {
    let one = |(name, flag): (&str, Permissions)| {
        let known = NAMES.iter().find(|(bit, _)| flag.bits() == 1 << bit);
        known.map_or_else(
            || name.to_lowercase().replace('_', " "),
            |(_, own)| tr(own).into(),
        )
    };
    need.iter_names().map(one).collect::<Vec<_>>().join(", ")
}

/// Namen der Rechte aus `need`, die in `have` fehlen.
fn missing(need: &[u32], have: Permissions) -> Vec<&'static str> {
    if have.administrator() {
        return vec![];
    }
    let gone = |bit: &u32| need.contains(bit) && have.bits() & (1 << bit) == 0;
    let names = NAMES.iter().filter(|(bit, _)| gone(bit));
    names.map(|(_, name)| tr(name)).collect()
}

/// Was der Bot auf dem Server darf und sieht.
#[derive(Default)]
pub(super) struct Look {
    pub missing: Vec<&'static str>,
    /// Rollen auf oder über der höchsten des Bots.
    pub high: Vec<RoleId>,
    /// Gespeicherte Kanäle, in denen dem Bot Rechte fehlen.
    pub closed: Vec<(ChannelId, Vec<&'static str>)>,
    /// Kanäle und Rollen, die es nicht mehr gibt.
    pub gone: Vec<String>,
    pub invite: Option<String>,
    pub warning: Option<String>,
}

fn text_of<'a>(settings: &'a Value, module: &str, field: &str) -> Option<&'a str> {
    settings[module][field].as_str()
}

fn id_of(settings: &Value, module: &str, field: &str) -> Option<u64> {
    let id = text_of(settings, module, field)?.parse().ok()?;
    (id != 0).then_some(id)
}

const CHANNELS: [(&str, &str); 5] = [
    ("welcome", "channel"),
    ("welcome", "bye_channel"),
    ("logs", "channel"),
    ("tickets", "log"),
    ("levels", "channel"),
];

async fn look(ctx: &Context, bot: &Bot, guild: GuildId, settings: &Value) -> Look {
    let me = ctx.cache.current_user().id;
    let mut look = Look {
        warning: bot.view().error,
        ..Look::default()
    };
    if let Some(app) = ctx.http.application_id() {
        look.invite = Some(format!(
            "https://discord.com/oauth2/authorize?client_id={app}&guild_id={guild}\
             &disable_guild_select=true&scope=bot%20applications.commands&permissions={}",
            bits(&needed(bot))
        ));
    }
    // Der eigene Eintrag kann im Cache fehlen oder alt sein.
    let member = ctx.http.get_member(guild, me).await.ok();
    let Some(g) = ctx.cache.guild(guild) else {
        return look;
    };
    let Some(member) = member.as_ref().or_else(|| g.members.get(&me)) else {
        return look;
    };
    let seen = Seen {
        guild,
        roles: &g.roles,
        rights: g.member_permissions(member),
        within: &|id| Some(g.user_permissions_in(g.channels.get(&id)?, member)),
    };
    inspect(&mut look, bot, settings, member, seen);
    look
}

/// Was Discord über den Server sagt, aus dem Cache oder frisch gefragt.
pub(super) struct Seen<'a> {
    pub guild: GuildId,
    pub roles: &'a HashMap<RoleId, Role>,
    /// Rechte des Bots auf dem ganzen Server.
    pub rights: Permissions,
    /// Rechte des Bots in einem Kanal; `None`, wenn es ihn nicht gibt.
    pub within: &'a dyn Fn(ChannelId) -> Option<Permissions>,
}

pub(super) fn inspect(look: &mut Look, bot: &Bot, settings: &Value, member: &Member, seen: Seen) {
    look.missing = missing(&needed(bot), seen.rights);
    let own = member.roles.iter().filter_map(|r| seen.roles.get(r));
    let top = own.map(|r| r.position).max().unwrap_or(0);
    let mut high: Vec<_> = seen
        .roles
        .values()
        .filter(|r| !r.managed && r.id.get() != seen.guild.get() && r.position >= top)
        .filter(|r| !member.roles.contains(&r.id))
        .collect();
    high.sort_by_key(|r| std::cmp::Reverse(r.position));
    look.high = high.into_iter().map(|r| r.id).collect();

    for (module, field) in CHANNELS {
        let Some(id) = id_of(settings, module, field).filter(|_| bot.has(module)) else {
            continue;
        };
        let id = ChannelId::new(id);
        let Some(rights) = (seen.within)(id) else {
            look.gone.push(id.to_string());
            continue;
        };
        let gaps = missing(WRITE, rights);
        if !gaps.is_empty() && !look.closed.iter().any(|(c, _)| *c == id) {
            look.closed.push((id, gaps));
        }
    }
    for (module, field) in [
        ("welcome", "role"),
        ("tickets", "team"),
        ("tickets", "category"),
    ] {
        if let Some(id) = id_of(settings, module, field) {
            let known = match field {
                "category" => (seen.within)(ChannelId::new(id)).is_some(),
                _ => seen.roles.contains_key(&RoleId::new(id)),
            };
            if !known {
                look.gone.push(id.to_string());
            }
        }
    }
}

struct Page {
    embed: CreateEmbed,
    rows: Vec<CreateActionRow>,
}

impl Page {
    fn edit(self) -> EditInteractionResponse {
        EditInteractionResponse::new()
            .embed(self.embed)
            .components(self.rows)
    }
}

fn steps(bot: &Bot) -> Vec<(&'static str, &'static str)> {
    let own = STEPS.into_iter().filter(|(m, _)| bot.has(m));
    own.map(|(m, name)| (m, tr(name))).collect()
}

/// Eine Zeile je Modul: eingerichtet oder nicht.
fn state(bot: &Bot, settings: &Value) -> Vec<String> {
    let channel = |m, f| text_of(settings, m, f).map(|id| format!("<#{id}>"));
    let role = |m, f| text_of(settings, m, f).map(|id| format!("<@&{id}>"));
    let line = |name: &str, done: Option<String>, open: &str| match done {
        Some(text) => format!("✅ **{name}:** {text}"),
        None => format!("⬜ **{name}:** {open}"),
    };
    let mut all = vec![];
    if bot.has("welcome") {
        let parts = [channel("welcome", "channel"), role("welcome", "role")];
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        let done = (!parts.is_empty()).then(|| parts.join(" · "));
        all.push(line(tr("Begrüßung"), done, tr("noch kein Kanal gewählt")));
    }
    if bot.has("logs") {
        let done = channel("logs", "channel");
        all.push(line(tr("Protokoll"), done, tr("noch kein Kanal gewählt")));
    }
    if bot.has("tickets") {
        let done = role("tickets", "team").map(|r| say!("Team {r}" | "team {r}"));
        all.push(line(tr("Tickets"), done, tr("noch kein Team gewählt")));
    }
    if bot.has("levels") {
        let place = match settings["levels"]["silent"].as_bool() {
            Some(true) => tr("läuft ohne Meldungen").into(),
            _ => channel("levels", "channel").map_or_else(
                || tr("läuft, gemeldet wird, wo geschrieben wurde").into(),
                |c| say!("läuft, Meldungen in {c}" | "running, messages in {c}"),
            ),
        };
        all.push(line(tr("Level"), Some(place), ""));
    }
    if bot.has("rules") {
        let done = (!bot.config().rules.is_empty()).then(|| tr("hinterlegt").into());
        all.push(line(tr("Regeln"), done, tr("Text im Dashboard eintragen")));
    }
    if bot.has("feeds") {
        let count = settings["feeds"].as_array().map_or(0, Vec::len);
        let done = (count > 0).then(|| say!("{count} Abos" | "{count} subscriptions"));
        all.push(line(
            tr("Meldungen"),
            done,
            tr("Quelle mit `/feed add` abonnieren"),
        ));
    }
    all
}

/// Rechte und Rollen in Worten, leer = alles in Ordnung.
fn problems(bot: &Bot, look: &Look) -> Vec<String> {
    let mut all = vec![];
    if !look.missing.is_empty() {
        all.push(say!(
            "⚠️ Mir fehlt: {}." | "⚠️ I'm missing: {}.",
            look.missing.join(", ")
        ));
    }
    for (channel, gaps) in &look.closed {
        all.push(say!(
            "⚠️ In <#{channel}> fehlt mir: {}." | "⚠️ In <#{channel}> I'm missing: {}.",
            gaps.join(", ")
        ));
    }
    if !look.gone.is_empty() {
        all.push(tr("⚠️ Ein gewählter Kanal oder eine Rolle wurde gelöscht. Wähle neu.").into());
    }
    let gives_roles = RIGHTS.iter().any(|(m, b)| b.contains(&28) && bot.has(m));
    if gives_roles && !look.high.is_empty() {
        let names = look.high.iter().take(8).map(|r| format!("<@&{r}>"));
        let mut names = names.collect::<Vec<_>>().join(" ");
        if look.high.len() > 8 {
            names.push_str(&say!(
                " und {} weitere" | " and {} more",
                look.high.len() - 8
            ));
        }
        all.push(say!(
            "ℹ️ Diese Rollen kann ich nicht vergeben: {names}. Zieh dafür meine Rolle in den \
             Servereinstellungen unter „Rollen“ darüber." | "ℹ️ I can't give these roles: {names}. Drag my role above them in the server settings under \"Roles\"."
        ));
    }
    all.extend(look.warning.as_ref().map(|w| format!("⚠️ {w}")));
    all
}

fn home(bot: &Bot, settings: &Value, look: &Look) -> Page {
    let mut problems = problems(bot, look);
    if look.missing.is_empty() && look.closed.is_empty() {
        problems.insert(0, tr("✅ Ich habe alle Rechte, die ich brauche.").into());
    }
    let state = match state(bot, settings) {
        all if all.is_empty() => tr("Kein aktives Modul braucht eine Einrichtung.").into(),
        all => all.join("\n"),
    };
    let body = say!(
        "**Rechte**\n{}\n\n**Module**\n{state}" | "**Permissions**\n{}\n\n**Modules**\n{state}",
        problems.join("\n")
    );
    let mut rows = vec![];
    let open: Vec<_> = steps(bot)
        .iter()
        .map(|(m, name)| button(format!("setup:step:{m}"), *name, ButtonStyle::Primary))
        .collect();
    if !open.is_empty() {
        rows.push(CreateActionRow::Buttons(open));
    }
    let mut last = vec![button(
        "setup:home",
        tr("Neu prüfen"),
        ButtonStyle::Secondary,
    )];
    if let Some(url) = look.invite.as_ref().filter(|_| !look.missing.is_empty()) {
        last.push(CreateButton::new_link(url).label(tr("Rechte ergänzen")));
    }
    rows.push(CreateActionRow::Buttons(last));
    let languages = Language::ALL.into_iter().enumerate().map(|(at, language)| {
        CreateSelectMenuOption::new(format!("🌐 {}", language.label()), at.to_string())
            .default_selection(language == spoken())
    });
    let kind = CreateSelectMenuKind::String {
        options: languages.collect(),
    };
    rows.push(CreateActionRow::SelectMenu(CreateSelectMenu::new(
        "setup:language",
        kind,
    )));
    Page {
        embed: kit::embed(tr("⚙️ Einrichtung"), body),
        rows,
    }
}

/// Auswahl eines Kanals, einer Kategorie oder einer Rolle. Abwählen schaltet ab.
fn pick(settings: &Value, look: &Look, module: &str, field: &str, label: &str) -> CreateActionRow {
    let current = id_of(settings, module, field)
        // Gelöschtes als Vorauswahl lehnt Discord ab.
        .filter(|id| !look.gone.contains(&id.to_string()));
    let kind = match field {
        "role" | "team" => CreateSelectMenuKind::Role {
            default_roles: current.map(|id| vec![RoleId::new(id)]),
        },
        _ => CreateSelectMenuKind::Channel {
            channel_types: Some(match field {
                "category" => vec![ChannelType::Category],
                _ => vec![ChannelType::Text, ChannelType::News],
            }),
            default_channels: current.map(|id| vec![ChannelId::new(id)]),
        },
    };
    let menu = CreateSelectMenu::new(format!("setup:set:{module}:{field}"), kind)
        .placeholder(label)
        .min_values(u8::from(field == "panel"))
        .max_values(1);
    CreateActionRow::SelectMenu(menu)
}

fn step(bot: &Bot, settings: &Value, look: &Look, module: &str, notice: Option<&str>) -> Page {
    let steps = steps(bot);
    let Some(at) = steps.iter().position(|(m, _)| *m == module) else {
        return home(bot, settings, look);
    };
    let pick = |field, label| pick(settings, look, module, field, label);
    let (text, mut rows) = match module {
        "welcome" => (
            tr("Wo soll ich neue Mitglieder begrüßen, und welche Rolle bekommen sie? Text, Bild und \
             Abschied stellst du im Dashboard oder mit `/welcome` ein."),
            vec![
                pick("channel", tr("Kanal für die Begrüßung")),
                pick("role", tr("Rolle für neue Mitglieder")),
            ],
        ),
        "logs" => (
            tr("Wohin soll ich schreiben, was auf dem Server passiert? Nimm einen Kanal, den nur \
             dein Team sieht."),
            vec![pick("channel", tr("Protokollkanal"))],
        ),
        "tickets" => (
            tr("Wähle zuerst dein Team. Danach wählst du einen Kanal für die Schaltfläche, ich sende \
             sie sofort dorthin."),
            vec![
                pick("team", tr("Rolle deines Teams")),
                pick("category", tr("Kategorie für neue Tickets (optional)")),
                pick("log", tr("Verlauf geschlossener Tickets (optional)")),
                pick("panel", tr("Schaltfläche jetzt senden in …")),
            ],
        ),
        _ => (
            tr("Mitglieder sammeln schon Punkte. Hier legst du fest, wo ich Aufstiege melde. Ohne \
             Kanal melde ich sie dort, wo geschrieben wurde. Rollen als Belohnung gibt es mit \
             `/level reward`."),
            vec![pick("channel", tr("Kanal für Aufstiege"))],
        ),
    };
    let mut nav = vec![button(
        "setup:home",
        tr("← Übersicht"),
        ButtonStyle::Secondary,
    )];
    if module == "levels" {
        let label = match settings["levels"]["silent"].as_bool() {
            Some(true) => tr("Meldungen einschalten"),
            _ => tr("Meldungen ausschalten"),
        };
        nav.push(button("setup:silent", label, ButtonStyle::Secondary));
    }
    if let Some((next, name)) = steps.get(at + 1) {
        let label = say!("Weiter: {name}" | "Next: {name}");
        nav.push(button(
            format!("setup:step:{next}"),
            label,
            ButtonStyle::Primary,
        ));
    }
    rows.push(CreateActionRow::Buttons(nav));

    let mut body = format!("{text}\n\n{}", state(bot, settings)[at]);
    let here = |id: &ChannelId| {
        let mut fields = CHANNELS.iter().filter(|(m, _)| *m == module);
        fields.any(|(m, f)| id_of(settings, m, f) == Some(id.get()))
    };
    for (channel, gaps) in look.closed.iter().filter(|(id, _)| here(id)) {
        body.push_str(&say!(
            "\n⚠️ In <#{channel}> fehlt mir: {}." | "\n⚠️ In <#{channel}> I'm missing: {}.",
            gaps.join(", ")
        ));
    }
    if let Some(notice) = notice {
        body.push_str(&format!("\n\n{notice}"));
    }
    let title = say!(
        "⚙️ {} ({} von {})" | "⚙️ {} ({} of {})",
        steps[at].1,
        at + 1,
        steps.len()
    );
    Page {
        embed: kit::embed(title, body),
        rows,
    }
}

pub fn definition() -> CreateCommand {
    slash("setup", "Richtet den Bot ein und prüft seine Rechte")
        .default_member_permissions(Permissions::MANAGE_GUILD)
}

const DENIED: &str = "Dafür brauchst du „Server verwalten“.";

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, tr(DENIED), true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let settings = settings::view(&bot.store(), guild);
    let look = look(ctx, bot, guild, &settings).await;
    let page = home(bot, &settings, &look);
    cmd.edit_response(ctx, page.edit()).await.map(drop)
}

/// Ändert ein Feld über dieselbe Prüfung wie das Formular im Dashboard.
async fn change(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    module: &str,
    field: &str,
    value: Value,
) -> Result<(), String> {
    let me = ctx.cache.current_user().id;
    let places = Places::fetch(&ctx.http, me, guild).await?;
    let store = bot.store();
    let mut data = settings::view(&store, guild)[module].take();
    places.forget_deleted(&mut data);
    data[field] = value;
    let form = Form::parse(module, data).ok_or(tr("Diese Auswahl ist ungültig."))?;
    form.apply(&store, &ctx.http, guild, &places).await
}

/// Neue Rollen darf nur vergeben lassen, wer sie selbst vergeben dürfte.
async fn may_give(
    ctx: &Context,
    member: Option<&Member>,
    guild: GuildId,
    role: RoleId,
) -> Result<(), String> {
    let role = ctx
        .cache
        .guild(guild)
        .and_then(|g| g.roles.get(&role).cloned())
        .ok_or(tr("Diese Rolle gibt es nicht mehr."))?;
    check_member(ctx, member, guild, &role).await
}

pub async fn on_component(
    ctx: &Context,
    bot: &Bot,
    c: &ComponentInteraction,
) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    if !may(c.member.as_ref(), Permissions::MANAGE_GUILD) {
        return kit::whisper(ctx, c, tr(DENIED)).await;
    }
    c.defer(ctx).await?;
    let parts: Vec<_> = c.data.custom_id.split(':').skip(1).collect();
    let (module, done) = match parts[..] {
        ["step", module] => (module, None),
        ["language"] => {
            let chosen = match &c.data.kind {
                Kind::StringSelect { values } => values.first(),
                _ => None,
            };
            let chosen = chosen.and_then(|at| Language::ALL.get(at.parse::<usize>().ok()?));
            if let Some(chosen) = chosen {
                bot.store().language.with(guild, |own| *own = *chosen);
            }
            ("", None)
        }
        ["silent"] => {
            let now = settings::view(&bot.store(), guild)["levels"]["silent"] == json!(true);
            let result = change(ctx, bot, guild, "levels", "silent", json!(!now)).await;
            ("levels", Some(result.map(|()| tr("✅ Gespeichert."))))
        }
        ["set", module, field] if bot.has(module) => {
            let (id, role) = match &c.data.kind {
                Kind::RoleSelect { values } => {
                    (values.first().map(|r| r.get()), values.first().copied())
                }
                Kind::ChannelSelect { values } => (values.first().map(|c| c.get()), None),
                _ => (None, None),
            };
            let checked = match role.filter(|_| field == "role") {
                Some(role) => may_give(ctx, c.member.as_ref(), guild, role).await,
                None => Ok(()),
            };
            let value = json!(id.map(|id| id.to_string()));
            let result = match checked {
                Ok(()) => change(ctx, bot, guild, module, field, value).await,
                Err(text) => Err(text),
            };
            let text = match field {
                "panel" => tr("✅ Die Schaltfläche ist gesendet."),
                _ => tr("✅ Gespeichert."),
            };
            (module, Some(result.map(|()| text)))
        }
        _ => ("", None),
    };
    let notice = done.map(|r| r.map_or_else(|e| format!("❌ {e}"), str::to_owned));
    // Nach einem Wechsel gilt die neue Sprache schon für diese Antwort.
    let page = async {
        let settings = settings::view(&bot.store(), guild);
        let look = look(ctx, bot, guild, &settings).await;
        step(bot, &settings, &look, module, notice.as_deref())
    };
    let page = speak(&bot.store(), Some(guild), page).await;
    c.edit_response(ctx, page.edit()).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{discord::Store, manager::MODULES};

    const GUILD: GuildId = GuildId::new(5);

    fn check(page: Page) -> (String, Vec<String>) {
        let json = serde_json::to_value(page.edit()).unwrap();
        let body = json["embeds"][0]["description"].as_str().unwrap();
        assert!((1..=4096).contains(&body.chars().count()));
        let rows = json["components"].as_array().unwrap();
        assert!((1..=5).contains(&rows.len()));
        let parts: Vec<_> = rows
            .iter()
            .flat_map(|r| {
                let parts = r["components"].as_array().unwrap();
                assert!((1..=5).contains(&parts.len()));
                parts
            })
            .collect();
        for p in &parts {
            assert!(p["placeholder"].as_str().unwrap_or("").chars().count() <= 150);
            assert!(p["url"].as_str().unwrap_or("").len() <= 512);
        }
        let ids = parts.iter().filter_map(|p| p["custom_id"].as_str());
        (body.to_owned(), ids.map(str::to_owned).collect())
    }

    fn settings() -> Value {
        settings::view(&Store::default(), GUILD)
    }

    #[test]
    fn rights_match_the_invite_link_of_the_dashboard() {
        let script = include_str!("../../web/app.js");
        let list = |bits: &[u32]| {
            let all: Vec<_> = bits.iter().map(u32::to_string).collect();
            all.join(", ")
        };
        assert!(script.contains(&format!("const baseRights = [{}];", list(BASE))));
        let start = script.find("const rights = {").unwrap();
        let table = &script[start..start + script[start..].find("};").unwrap()];
        assert_eq!(table.matches('[').count(), RIGHTS.len());
        for (module, bits) in RIGHTS {
            assert!(MODULES.contains(&module));
            assert!(
                table.contains(&format!("{module}: [{}]", list(bits))),
                "{module}"
            );
        }
    }

    #[test]
    fn guide_of_the_dashboard_knows_all_rights_and_intents() {
        let script = include_str!("../../web/setup.js");
        for (bit, name) in NAMES {
            assert!(script.contains(&format!("[{bit}, \"{name}\"]")), "{name}");
        }
        for (list, modules) in [
            ("memberModules", &crate::discord::NEED_MEMBERS[..]),
            ("contentModules", &crate::discord::NEED_CONTENT[..]),
        ] {
            let line = format!("const {list} = [\"{}\"];", modules.join("\", \""));
            assert!(script.contains(&line), "{line}");
        }
    }

    #[test]
    fn every_missing_right_has_a_name() {
        let bot = Bot::for_test(&MODULES);
        let all = needed(&bot);
        assert_eq!(missing(&all, Permissions::empty()).len(), all.len());
        assert!(missing(&all, Permissions::ADMINISTRATOR).is_empty());
        let have = Permissions::from_bits_truncate(bits(&all));
        assert!(missing(&all, have).is_empty());
        let have = have - Permissions::MANAGE_ROLES;
        assert_eq!(missing(&all, have), ["Rollen verwalten"]);
    }

    #[test]
    fn home_names_problems_and_open_steps() {
        let look = Look {
            missing: vec!["Rollen verwalten"],
            high: (1..=20).map(RoleId::new).collect(),
            closed: vec![(ChannelId::new(7), vec!["Links einbetten"])],
            invite: Some("https://discord.com/x".into()),
            ..Look::default()
        };
        let bot = Bot::for_test(&MODULES);
        let (body, ids) = check(home(&bot, &settings(), &look));
        assert!(body.contains("Mir fehlt: Rollen verwalten"));
        assert!(body.contains("und 12 weitere"));
        assert!(body.contains("In <#7> fehlt mir: Links einbetten"));
        assert!(!body.contains("alle Rechte"));
        assert_eq!(ids.len(), STEPS.len() + 2);

        let (body, ids) = check(home(&Bot::for_test(&[]), &settings(), &Look::default()));
        assert!(body.contains("alle Rechte"));
        assert_eq!(ids, ["setup:home", "setup:language"]);
    }

    #[test]
    fn steps_lead_through_active_modules_only() {
        let look = Look::default();
        let bot = Bot::for_test(&MODULES);
        for (module, _) in STEPS {
            let (_, ids) = check(step(&bot, &settings(), &look, module, Some("❌ Fehler")));
            assert!(ids.contains(&"setup:home".to_owned()));
            assert!(ids.iter().any(|id| id.starts_with("setup:set:")));
        }
        let bot = Bot::for_test(&["welcome", "tickets"]);
        let (_, ids) = check(step(&bot, &settings(), &look, "welcome", None));
        assert!(ids.contains(&"setup:step:tickets".to_owned()));
        // Ein abgeschaltetes Modul führt zur Übersicht.
        let (_, ids) = check(step(&bot, &settings(), &look, "logs", None));
        assert!(ids.contains(&"setup:step:welcome".to_owned()));
    }

    #[test]
    fn deleted_choices_are_not_preselected() {
        let mut settings = settings();
        settings["logs"]["channel"] = json!("9");
        let bot = Bot::for_test(&["logs"]);
        let shown = |look: &Look| {
            let page = step(&bot, &settings, look, "logs", None);
            let json = serde_json::to_value(page.edit()).unwrap();
            json["components"][0]["components"][0]["default_values"].to_string()
        };
        assert!(shown(&Look::default()).contains('9'));
        let look = Look {
            gone: vec!["9".into()],
            ..Look::default()
        };
        assert!(!shown(&look).contains('9'));
    }
}
