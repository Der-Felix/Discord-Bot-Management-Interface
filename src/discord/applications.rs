//! Bewerbungen: Formulare mit eigenen Fragen, über die das Team per Schaltfläche entscheidet.

use crate::discord::{tr, within};
use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context, CreateActionRow,
    CreateAllowedMentions, CreateCommand, CreateEmbed, CreateInputText, CreateInteractionResponse,
    CreateMessage, CreateModal, EditInteractionResponse, EditMessage, GuildId, Http,
    InputTextStyle, Member, MessageId, ModalInteraction, Permissions, RoleId, UserId,
};

use super::{
    describe,
    kit::{
        self, button, embed, inputs, may, now, plain, response, rows, whisper, whisper_modal,
        Guilds, GREEN, RED,
    },
    privacy::{day, Personal},
    settings::{length, Places},
    shorten, slash, Store,
};
use crate::manager::Bot;

const MAX_SHEETS: usize = 10;
/// Mehr Eingabefelder erlaubt Discord in einem Fenster nicht.
const MAX_QUESTIONS: usize = 5;
const MAX_SENT: usize = 500;
/// Nach einer Absage geht es erst dann wieder.
const PAUSE: u64 = 7 * 86_400;
const DAY: u64 = 86_400;

/// Ein Formular.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Sheet {
    id: u32,
    name: String,
    questions: Vec<String>,
    /// Hier entscheidet das Team.
    channel: Option<ChannelId>,
    /// Wer entscheiden darf, zusätzlich zur Serververwaltung.
    team: Option<RoleId>,
    /// Gibt es bei einer Zusage.
    role: Option<RoleId>,
    open: bool,
}

/// Eine abgeschickte Bewerbung.
#[derive(Clone, Serialize, Deserialize)]
struct Sent {
    sheet: u32,
    user: UserId,
    at: u64,
    accepted: Option<bool>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Applications {
    sheets: Vec<Sheet>,
    next: u32,
    sent: BTreeMap<MessageId, Sent>,
}

pub type Data = Guilds<Applications>;

impl Personal for Applications {
    fn about(&self, user: UserId) -> Vec<String> {
        let own = self.sent.values().filter(|s| s.user == user);
        own.map(|s| {
            let name = self.sheet(s.sheet).map_or("–", |sheet| &sheet.name);
            let state = match s.accepted {
                None => say!("offen" | "open"),
                Some(true) => say!("angenommen" | "accepted"),
                Some(false) => say!("abgelehnt" | "declined"),
            };
            say!(
                "Bewerbung „{name}“ vom {}: {state}" | "Application \"{name}\" from {}: {state}",
                day(s.at)
            )
        })
        .collect()
    }

    fn forget(&mut self, user: UserId, _: bool) {
        self.sent.retain(|_, s| s.user != user);
    }

    fn people(&self) -> Vec<UserId> {
        self.sent.values().map(|s| s.user).collect()
    }
}

impl Applications {
    fn sheet(&self, id: u32) -> Option<&Sheet> {
        self.sheets.iter().find(|s| s.id == id)
    }

    /// Das Formular, wenn sich dieses Mitglied gerade damit bewerben darf.
    fn may_apply(&self, id: u32, user: UserId, now: u64) -> Result<&Sheet, String> {
        let sheet = self.sheet(id).filter(|s| s.open && s.channel.is_some());
        let sheet = sheet.ok_or(tr("Hier werden gerade keine Bewerbungen angenommen."))?;
        let own = self
            .sent
            .values()
            .filter(|s| s.sheet == id && s.user == user);
        for sent in own {
            let until = sent.at + PAUSE;
            match sent.accepted {
                None => return Err(tr("Deine Bewerbung liegt schon beim Team.").into()),
                Some(false) if now < until => {
                    return Err(say!(
                        "Du kannst dich <t:{until}:R> wieder bewerben."
                            | "You can apply again <t:{until}:R>."
                    ));
                }
                _ => {}
            }
        }
        Ok(sheet)
    }

    /// Macht Platz für eine neue Bewerbung. Offene bleiben immer.
    fn make_room(&mut self, now: u64) -> bool {
        self.sent
            .retain(|_, s| s.accepted.is_none() || now < s.at + 30 * DAY);
        if self.sent.len() >= MAX_SENT {
            let done = self.sent.iter().find(|(_, s)| s.accepted.is_some());
            if let Some(oldest) = done.map(|(id, _)| *id) {
                self.sent.remove(&oldest);
            }
        }
        self.sent.len() < MAX_SENT
    }
}

#[derive(Serialize, Deserialize)]
struct SheetLine {
    /// Fehlt bei einem neuen Formular.
    id: Option<u32>,
    name: String,
    questions: Vec<String>,
    channel: Option<ChannelId>,
    team: Option<RoleId>,
    role: Option<RoleId>,
    open: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Form {
    sheets: Vec<SheetLine>,
    /// Hierhin kommt beim Speichern eine Nachricht mit einer Schaltfläche je Formular.
    panel: Option<ChannelId>,
    text: String,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let sheets = store.applications.with(guild, |a| a.sheets.clone());
    let sheets = sheets.into_iter().map(|s| SheetLine {
        id: Some(s.id),
        name: s.name,
        questions: s.questions,
        channel: s.channel,
        team: s.team,
        role: s.role,
        open: s.open,
    });
    Form {
        sheets: sheets.collect(),
        panel: None,
        text: String::new(),
    }
}

fn check(sheet: &SheetLine, places: &Places) -> Result<(), String> {
    let name = sheet.name.trim();
    if name.is_empty() {
        return Err("Jedes Formular braucht einen Namen.".into());
    }
    length(name, 40)?;
    if !(1..=MAX_QUESTIONS).contains(&sheet.questions.len()) {
        return Err(format!(
            "„{name}“ braucht 1 bis {MAX_QUESTIONS} Fragen, mehr erlaubt Discord nicht."
        ));
    }
    for question in &sheet.questions {
        if question.trim().is_empty() {
            return Err("Eine Frage ist leer.".into());
        }
        length(question.trim(), 100)?;
    }
    if sheet.open && sheet.channel.is_none() {
        return Err(format!(
            "Wähle für „{name}“ den Kanal, in dem dein Team entscheidet."
        ));
    }
    places.channel(sheet.channel)?;
    places.role(sheet.team)?;
    places.assignable(sheet.role)
}

pub async fn apply(
    store: &Store,
    http: &Http,
    guild: GuildId,
    form: Form,
    places: &Places,
) -> Result<(), String> {
    if form.sheets.len() > MAX_SHEETS {
        return Err(format!("Höchstens {MAX_SHEETS} Formulare je Server."));
    }
    for sheet in &form.sheets {
        check(sheet, places)?;
    }
    places.channel(form.panel)?;
    length(form.text.trim(), 1000)?;
    if form.panel.is_some() && !form.sheets.iter().any(|s| s.open) {
        return Err("Öffne zuerst ein Formular für Bewerbungen.".into());
    }
    let sheets = store.applications.with(guild, |a| {
        let mut known: HashSet<u32> = a.sheets.iter().map(|s| s.id).collect();
        let sheets = form.sheets.into_iter().map(|line| {
            let id = line.id.filter(|id| known.remove(id));
            let id = id.unwrap_or_else(|| {
                a.next += 1;
                a.next
            });
            let questions = line.questions.iter().map(|q| q.trim().to_owned());
            Sheet {
                id,
                name: plain(line.name.trim(), 40),
                questions: questions.collect(),
                channel: line.channel,
                team: line.team,
                role: line.role,
                open: line.open,
            }
        });
        let sheets = sheets.collect();
        a.sheets = sheets;
        a.sheets.clone()
    });
    if let Some(channel) = form.panel {
        let message = within(store, guild, || panel(&form.text, &sheets));
        let sent = channel.send_message(http, message).await;
        sent.map_err(|e| describe(&e))?;
    }
    Ok(())
}

fn buttons(sheets: &[Sheet]) -> Vec<CreateActionRow> {
    let open = sheets.iter().filter(|s| s.open);
    let all = open.map(|s| {
        let id = format!("apply:open:{}", s.id);
        button(id, &s.name, ButtonStyle::Primary)
    });
    rows(all.collect())
}

fn panel(text: &str, sheets: &[Sheet]) -> CreateMessage {
    let body = match text.trim() {
        "" => tr("Wähle, wofür du dich bewerben möchtest. Danach beantwortest du ein paar Fragen."),
        text => text,
    };
    kit::message("")
        .embed(embed(tr("📝 Bewerbungen"), body))
        .components(buttons(sheets))
}

pub fn definition() -> CreateCommand {
    slash("apply", "Zeigt, wofür du dich bewerben kannst")
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let message = CreateInteractionResponse::Message(offer(&bot.store(), guild));
    cmd.create_response(ctx, message).await
}

/// Die offenen Formulare als Schaltflächen, nur für dieses Mitglied sichtbar.
fn offer(store: &Store, guild: GuildId) -> kit::Response {
    let buttons = buttons(&store.applications.with(guild, |a| a.sheets.clone()));
    let text = match buttons.is_empty() {
        true => tr("Hier werden gerade keine Bewerbungen angenommen."),
        false => tr("Wofür möchtest du dich bewerben?"),
    };
    response(text, true).components(buttons)
}

fn questions(sheet: &Sheet) -> CreateModal {
    let fields = sheet.questions.iter().enumerate().map(|(i, question)| {
        // Die Beschriftung fasst nur 45 Zeichen, die ganze Frage steht dann im Feld.
        let label = shorten(question, 45);
        let input = CreateInputText::new(InputTextStyle::Paragraph, label, format!("answer{i}"));
        CreateActionRow::InputText(input.placeholder(question).max_length(1000).required(true))
    });
    let title = shorten(&say!("Bewerbung: {}" | "Application: {}", sheet.name), 45);
    CreateModal::new(format!("apply:send:{}", sheet.id), title).components(fields.collect())
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    let store = bot.store();
    let id = c.data.custom_id.as_str();
    if id == "apply:list" {
        let message = CreateInteractionResponse::Message(offer(&store, guild));
        return c.create_response(ctx, message).await;
    }
    if let Some(sheet) = id.strip_prefix("apply:open:") {
        let sheet = sheet.parse().unwrap_or(0);
        let found = store
            .applications
            .with(guild, |a| a.may_apply(sheet, c.user.id, now()).cloned());
        let sheet = match found {
            Ok(sheet) => sheet,
            Err(text) => return whisper(ctx, c, text).await,
        };
        let roles = c.member.as_ref().map(|m| &m.roles);
        if roles.is_some_and(|all| sheet.role.is_some_and(|r| all.contains(&r))) {
            return whisper(ctx, c, tr("Du hast diese Rolle schon.")).await;
        }
        let modal = CreateInteractionResponse::Modal(questions(&sheet));
        return c.create_response(ctx, modal).await;
    }
    let message = c.message.id;
    if let Err(text) = may_decide(&store, guild, message, c.member.as_ref()) {
        return whisper(ctx, c, text).await;
    }
    if id == "apply:no" {
        let input = CreateInputText::new(InputTextStyle::Paragraph, tr("Grund"), "reason")
            .placeholder(tr(
                "Steht in der Nachricht an das Mitglied. Darf leer bleiben.",
            ))
            .max_length(500)
            .required(false);
        let modal = CreateModal::new(format!("apply:reason:{message}"), tr("Bewerbung ablehnen"))
            .components(vec![CreateActionRow::InputText(input)]);
        return c
            .create_response(ctx, CreateInteractionResponse::Modal(modal))
            .await;
    }
    c.defer_ephemeral(ctx).await?;
    let text = decide(
        ctx,
        bot,
        guild,
        (c.channel_id, message),
        c.user.id,
        true,
        "",
    )
    .await;
    let edit = EditInteractionResponse::new().content(text);
    c.edit_response(ctx, edit).await.map(drop)
}

/// Ob die Bewerbung noch offen ist und dieses Mitglied entscheiden darf.
fn may_decide(
    store: &Store,
    guild: GuildId,
    message: MessageId,
    member: Option<&Member>,
) -> Result<(), &'static str> {
    store.applications.with(guild, |a| {
        let sent = a.sent.get(&message);
        let sent = sent.ok_or(tr("Diese Bewerbung gibt es nicht mehr."))?;
        let team = a.sheet(sent.sheet).and_then(|s| s.team);
        let in_team = member.is_some_and(|m| team.is_some_and(|t| m.roles.contains(&t)));
        if !in_team && !may(member, Permissions::MANAGE_GUILD) {
            return Err(tr("Darüber entscheidet das Team."));
        }
        match sent.accepted {
            None => Ok(()),
            Some(_) => Err(tr("Darüber wurde schon entschieden.")),
        }
    })
}

/// Trägt die Entscheidung ein, vergibt die Rolle und sagt dem Mitglied Bescheid.
async fn decide(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    (channel, message): (ChannelId, MessageId),
    by: UserId,
    accepted: bool,
    reason: &str,
) -> String {
    let store = bot.store();
    // Vor dem ersten `await`, damit zwei Klicks nicht beide entscheiden.
    let found = store.applications.with(guild, |a| {
        let sent = a.sent.get_mut(&message).filter(|s| s.accepted.is_none())?;
        sent.accepted = Some(accepted);
        sent.at = now();
        let sent = sent.clone();
        Some((sent.user, a.sheet(sent.sheet).cloned().unwrap_or_default()))
    });
    let Some((user, sheet)) = found else {
        return tr("Darüber wurde schon entschieden.").into();
    };
    if let Some(role) = sheet.role.filter(|_| accepted) {
        let why = Some(tr("Bewerbung angenommen"));
        if let Err(e) = ctx.http.add_member_role(guild, user, role, why).await {
            store.applications.with(guild, |a| {
                if let Some(sent) = a.sent.get_mut(&message) {
                    sent.accepted = None;
                }
            });
            return say!(
                "Die Rolle ließ sich nicht vergeben. {}" | "The role could not be assigned. {}",
                describe(&e)
            );
        }
    }
    let server = ctx.cache.guild(guild).map(|g| g.name.clone());
    let server = plain(&server.unwrap_or_default(), 100);
    let (mut text, colour, line) = match accepted {
        true => (
            say!(
                "🎉 Deine Bewerbung „{}“ auf **{server}** wurde angenommen."
                    | "🎉 Your application \"{}\" on **{server}** was accepted.",
                sheet.name
            ),
            GREEN,
            say!("✅ Angenommen von <@{by}>" | "✅ Accepted by <@{by}>"),
        ),
        false => (
            say!(
                "Deine Bewerbung „{}“ auf **{server}** wurde leider abgelehnt."
                    | "Your application \"{}\" on **{server}** was declined.",
                sheet.name
            ),
            RED,
            say!("❌ Abgelehnt von <@{by}>" | "❌ Declined by <@{by}>"),
        ),
    };
    let mut note = line;
    if !reason.is_empty() {
        text.push_str(&format!("\n> {}", plain(reason, 500)));
        note.push_str(&format!("\n> {}", plain(reason, 500)));
    }
    // Die Antworten stehen in der Nachricht, sie bekommt nur die Entscheidung dazu.
    if let Ok(old) = channel.message(ctx, message).await {
        if let Some(old) = old.embeds.into_iter().next() {
            let new = CreateEmbed::from(old)
                .colour(colour)
                .field(tr("Entscheidung"), note, false);
            let edit = EditMessage::new().embed(new).components(vec![]);
            crate::journal::tell(
                "applications",
                "Entscheidung eintragen",
                channel.edit_message(ctx, message, edit).await,
            );
        }
    }
    let told = user.direct_message(ctx, kit::message(text)).await.is_ok();
    match told {
        true => tr("Erledigt, das Mitglied weiß Bescheid.").into(),
        false => tr("Erledigt. Eine Direktnachricht nimmt das Mitglied nicht an.").into(),
    }
}

pub async fn on_modal(ctx: &Context, bot: &Bot, m: &ModalInteraction) -> serenity::Result<()> {
    let Some(guild) = m.guild_id else {
        return Ok(());
    };
    let store = bot.store();
    let id = m.data.custom_id.as_str();
    let answers = inputs(m);
    if let Some(message) = id.strip_prefix("apply:reason:") {
        let message = MessageId::new(message.parse().unwrap_or(1).max(1));
        if let Err(text) = may_decide(&store, guild, message, m.member.as_ref()) {
            return whisper_modal(ctx, m, text).await;
        }
        m.defer_ephemeral(ctx).await?;
        let reason = answers.first().map_or("", |s| s.trim());
        let place = (m.channel_id, message);
        let text = decide(ctx, bot, guild, place, m.user.id, false, reason).await;
        let edit = EditInteractionResponse::new().content(text);
        return m.edit_response(ctx, edit).await.map(drop);
    }
    let sheet = id.strip_prefix("apply:send:").and_then(|s| s.parse().ok());
    let found = store.applications.with(guild, |a| {
        let sheet = a.may_apply(sheet.unwrap_or(0), m.user.id, now())?.clone();
        match a.make_room(now()) {
            true => Ok(sheet),
            false => Err(tr("Das Team hat gerade zu viele offene Bewerbungen.").to_owned()),
        }
    });
    let sheet = match found {
        Ok(sheet) => sheet,
        Err(text) => return whisper_modal(ctx, m, text).await,
    };
    m.defer_ephemeral(ctx).await?;
    let text = match send(ctx, bot, guild, m, &sheet, &answers).await {
        Ok(()) => tr("✅ Deine Bewerbung ist beim Team. Du bekommst eine Nachricht, sobald es entschieden hat.").into(),
        Err(e) => say!("Die Bewerbung ließ sich nicht senden. {}" | "The application could not be sent. {}", describe(&e)),
    };
    let edit = EditInteractionResponse::new().content(text);
    m.edit_response(ctx, edit).await.map(drop)
}

async fn send(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    m: &ModalInteraction,
    sheet: &Sheet,
    answers: &[String],
) -> serenity::Result<()> {
    let user = &m.user;
    let Some(channel) = sheet.channel else {
        return Ok(());
    };
    let who = say!(
        "<@{0}> · {1}\nKonto seit <t:{2}:D>" | "<@{0}> · {1}\nAccount since <t:{2}:D>",
        user.id,
        plain(&user.tag(), 50),
        user.created_at().unix_timestamp()
    );
    let mut card = embed(format!("📝 {}", sheet.name), who).thumbnail(user.face());
    for (question, answer) in sheet.questions.iter().zip(answers) {
        let answer = match answer.trim() {
            "" => "–",
            answer => answer,
        };
        card = card.field(question, shorten(answer, 1000), false);
    }
    let ping = sheet.team.map_or(String::new(), |r| format!("<@&{r}>"));
    let message = CreateMessage::new()
        .content(ping)
        .allowed_mentions(CreateAllowedMentions::new().roles(sheet.team))
        .embed(card)
        .components(rows(vec![
            button("apply:yes", tr("Annehmen"), ButtonStyle::Success),
            button("apply:no", tr("Ablehnen"), ButtonStyle::Danger),
        ]));
    let sent = channel.send_message(ctx, message).await?.id;
    let entry = Sent {
        sheet: sheet.id,
        user: user.id,
        at: now(),
        accepted: None,
    };
    bot.store()
        .applications
        .with(guild, |a| a.sent.insert(sent, entry));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Applications {
        let sheet = |id, open| Sheet {
            id,
            name: format!("Team {id}"),
            questions: vec!["Warum?".into(), "f".repeat(100)],
            channel: Some(ChannelId::new(1)),
            open,
            ..Sheet::default()
        };
        Applications {
            sheets: vec![sheet(1, true), sheet(2, false)],
            next: 2,
            ..Applications::default()
        }
    }

    fn sent(sheet: u32, user: u64, at: u64, accepted: Option<bool>) -> Sent {
        Sent {
            sheet,
            user: UserId::new(user),
            at,
            accepted,
        }
    }

    #[test]
    fn one_application_at_a_time() {
        let mut a = data();
        let user = UserId::new(7);
        assert!(a.may_apply(1, user, 0).is_ok());
        assert!(a.may_apply(2, user, 0).is_err(), "geschlossen");
        assert!(a.may_apply(3, user, 0).is_err(), "unbekannt");
        a.sent.insert(MessageId::new(1), sent(1, 7, 100, None));
        assert!(a.may_apply(1, user, 200).is_err());
        assert!(a.may_apply(1, UserId::new(8), 200).is_ok());
        a.sent
            .insert(MessageId::new(1), sent(1, 7, 100, Some(false)));
        assert!(a.may_apply(1, user, 200).is_err());
        assert!(a.may_apply(1, user, 100 + PAUSE).is_ok());
    }

    #[test]
    fn open_applications_are_never_dropped() {
        let mut a = data();
        for i in 1..=MAX_SENT as u64 {
            a.sent.insert(MessageId::new(i), sent(1, i, 0, None));
        }
        assert!(!a.make_room(1));
        assert_eq!(a.sent.len(), MAX_SENT);
        a.sent.insert(MessageId::new(9), sent(1, 9, 0, Some(true)));
        assert!(a.make_room(1));
        assert_eq!(a.sent.len(), MAX_SENT - 1);
    }

    #[test]
    fn only_the_team_decides_and_only_once() {
        let store = Store::default();
        let guild = GuildId::new(5);
        let message = MessageId::new(3);
        let team = RoleId::new(11);
        store.applications.with(guild, |a| {
            *a = data();
            a.sheets[0].team = Some(team);
            a.sent.insert(message, sent(1, 7, 0, None));
        });
        let member = |roles: Vec<RoleId>, permissions| {
            let mut member = Member::default();
            member.roles = roles;
            member.permissions = Some(permissions);
            member
        };
        let decide = |m: &Member| may_decide(&store, guild, message, Some(m));
        let nobody = member(vec![], Permissions::SEND_MESSAGES);
        let own = member(vec![team], Permissions::empty());
        let admin = member(vec![], Permissions::ADMINISTRATOR);
        assert!(decide(&nobody).is_err());
        assert!(may_decide(&store, guild, message, None).is_err());
        assert!(decide(&own).is_ok());
        assert!(decide(&admin).is_ok());
        assert!(may_decide(&store, GuildId::new(6), message, Some(&admin)).is_err());
        store.applications.with(guild, |a| {
            a.sent.get_mut(&message).unwrap().accepted = Some(true);
        });
        assert!(decide(&own).is_err());
    }

    #[test]
    fn windows_respect_discords_limits() {
        let modal = serde_json::to_value(questions(&data().sheets[0])).unwrap();
        assert!(modal["title"].as_str().unwrap().chars().count() <= 45);
        for row in modal["components"].as_array().unwrap() {
            let input = &row["components"][0];
            assert!(input["label"].as_str().unwrap().chars().count() <= 45);
            assert!(input["placeholder"].as_str().unwrap().chars().count() <= 100);
        }
        assert_eq!(buttons(&data().sheets).len(), 1);
    }
}
