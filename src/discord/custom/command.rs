//! Ein eigener Befehl: was er fragt, wer ihn nutzen darf und was er tut.

use std::{collections::HashMap, sync::Mutex};

use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, CommandInteraction, Context, CreateAllowedMentions, CreateCommand,
    CreateInteractionResponse, EditInteractionResponse, GuildId, Permissions, RoleId, UserId,
};

use super::message::{Built, Draft, Values};
use crate::{
    discord::{
        describe,
        kit::{self, allowed, now, text, user, user_arg},
        reply,
        settings::{length, Places},
        slash, str_arg, tr, Store,
    },
    journal::{self, Level},
    manager::{lock, Bot},
};

/// Laenger als einen Tag wartet niemand auf einen Befehl.
pub const MAX_PAUSE: u32 = 86_400;
pub const MAX_LIST: usize = 25;

/// Ob ein Befehl nach etwas fragt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ask {
    #[default]
    No,
    Optional,
    Required,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    #[default]
    Give,
    Take,
    Toggle,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Command {
    /// Steht in Discord unter dem Namen.
    pub about: String,
    #[serde(flatten)]
    pub draft: Draft,
    /// Nur wer den Befehl eingibt, sieht die Antwort.
    pub private: bool,
    /// Fragt nach einem Text, `hint` sagt welchem.
    pub ask: Ask,
    pub hint: String,
    /// Fragt nach einem Mitglied.
    pub member: Ask,
    /// Leer: für alle.
    pub roles: Vec<RoleId>,
    /// Leer: überall.
    pub channels: Vec<ChannelId>,
    /// Sekunden, bis dasselbe Mitglied ihn wieder nutzen kann.
    pub pause: u32,
    pub role: Option<RoleId>,
    pub action: Action,
    /// Die Antwort geht in diesen Kanal, etwa für Meldungen an das Team.
    pub to: Option<ChannelId>,
    pub off: bool,
}

/// Bis 0.8 war ein Befehl nur sein Text.
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Stored {
    Text(String),
    Full(Box<Command>),
}

impl From<Stored> for Command {
    fn from(stored: Stored) -> Self {
        match stored {
            Stored::Full(command) => *command,
            Stored::Text(text) => Self::simple(text),
        }
    }
}

impl Command {
    pub fn simple(text: String) -> Self {
        Self {
            ask: Ask::Optional,
            draft: Draft {
                text,
                ..Draft::default()
            },
            ..Self::default()
        }
    }

    pub fn checked(mut self, places: &Places) -> Result<Self, String> {
        self.about = self.about.trim().to_owned();
        self.hint = self.hint.trim().to_owned();
        length(&self.about, 100)?;
        length(&self.hint, 100)?;
        self.draft = self.draft.checked()?;
        if self.draft.is_empty() && self.role.is_none() {
            return Err(tr("Es fehlt noch ein Text.").into());
        }
        if self.to.is_some() && self.draft.is_empty() {
            return Err(tr("Es fehlt noch ein Text.").into());
        }
        if self.roles.len() > MAX_LIST || self.channels.len() > MAX_LIST {
            return Err(format!("Höchstens {MAX_LIST} Rollen und Kanäle je Befehl."));
        }
        if self.pause > MAX_PAUSE {
            return Err("Die Pause darf höchstens einen Tag dauern.".into());
        }
        for role in &self.roles {
            places.role(Some(*role))?;
        }
        for channel in &self.channels {
            places.channel(Some(*channel))?;
        }
        places.channel(self.to)?;
        places.assignable(self.role)?;
        Ok(self)
    }

    pub fn definition(&self, name: &str) -> CreateCommand {
        let about = match self.about.is_empty() {
            true => "Eigener Befehl dieses Servers",
            false => &self.about,
        };
        let mut command = slash(name, about);
        let member = |need| user("Um wen es geht").required(need);
        let input = |need| {
            let hint = match self.hint.is_empty() {
                true if need => "Dein Text",
                true => "Optionaler Text",
                false => &self.hint,
            };
            text("text", hint, 500).required(need)
        };
        // Discord verlangt alle Pflichtangaben zuerst.
        for need in [true, false] {
            let wanted = if need { Ask::Required } else { Ask::Optional };
            if self.member == wanted {
                command = command.add_option(member(need));
            }
            if self.ask == wanted {
                command = command.add_option(input(need));
            }
        }
        command
    }

    /// Warum das Mitglied den Befehl hier nicht nutzen darf.
    fn refusal(&self, own: &[RoleId], manages: bool, channel: ChannelId) -> Option<String> {
        if self.off {
            return Some(tr("Dieser Befehl ist ausgeschaltet.").into());
        }
        let has = self.roles.iter().any(|role| own.contains(role));
        if !self.roles.is_empty() && !has && !manages {
            let roles = self.roles.iter().take(5).map(|id| format!("<@&{id}>"));
            let roles = roles.collect::<Vec<_>>().join(", ");
            return Some(say!(
                "Dafür brauchst du eine dieser Rollen: {roles}."
                    | "You need one of these roles for that: {roles}."
            ));
        }
        if !self.channels.is_empty() && !self.channels.contains(&channel) {
            let all = self.channels.iter().take(5).map(|id| format!("<#{id}>"));
            let all = all.collect::<Vec<_>>().join(", ");
            return Some(say!(
                "Diesen Befehl gibt es nur in {all}." | "This command only works in {all}."
            ));
        }
        None
    }
}

/// Server, Mitglied (`None` = alle zusammen) und was ruht.
type Resting = (GuildId, Option<UserId>, String);

/// Wer gerade warten muss. Nur im Arbeitsspeicher.
#[derive(Default)]
pub struct Pauses(Mutex<HashMap<Resting, u64>>);

impl Pauses {
    /// Beginnt eine Pause oder sagt, wie viele Sekunden die laufende noch dauert.
    pub fn wait(
        &self,
        guild: GuildId,
        user: Option<UserId>,
        what: String,
        seconds: u32,
    ) -> Option<u64> {
        if seconds == 0 {
            return None;
        }
        let now = now();
        let mut all = lock(&self.0);
        if all.len() > 5_000 {
            all.retain(|_, until| *until > now);
        }
        let key = (guild, user, what);
        if let Some(until) = all.get(&key).filter(|until| **until > now) {
            return Some(until - now);
        }
        all.insert(key, now + u64::from(seconds));
        None
    }

    /// Läuft die Pause noch? Beginnt keine neue.
    pub fn is_running(&self, guild: GuildId, user: Option<UserId>, what: String) -> bool {
        let all = lock(&self.0);
        all.get(&(guild, user, what))
            .is_some_and(|until| *until > now())
    }

    pub fn forget(&self, user: UserId) {
        lock(&self.0).retain(|(_, own, _), _| *own != Some(user));
    }
}

/// Führt einen eigenen Befehl aus; `None`, wenn es ihn nicht gibt.
pub async fn run(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> Option<serenity::Result<()>> {
    let store = bot.store();
    let name = cmd.data.name.as_str();
    let own = store
        .custom
        .read(guild, |c| c.commands.get(name).cloned())?;
    Some(answer(ctx, &store, cmd, guild, own).await)
}

async fn answer(
    ctx: &Context,
    store: &Store,
    cmd: &CommandInteraction,
    guild: GuildId,
    own: Command,
) -> serenity::Result<()> {
    let name = cmd.data.name.as_str();
    let roles = cmd.member.as_ref().map_or(&[][..], |m| &m.roles);
    let manages = allowed(cmd, Permissions::MANAGE_GUILD);
    if let Some(text) = own.refusal(roles, manages, cmd.channel_id) {
        return reply(ctx, cmd, text, true).await;
    }
    let pause = format!("command:{name}");
    if let Some(left) = store
        .pauses
        .wait(guild, Some(cmd.user.id), pause, own.pause)
    {
        let ready = now() + left;
        let text = say!("Das geht wieder <t:{ready}:R>." | "You can do that again <t:{ready}:R>.");
        return reply(ctx, cmd, text, true).await;
    }
    let count = store.custom.with(guild, |c| {
        let used = c.used.entry(name.to_owned()).or_default();
        *used += 1;
        *used
    });

    let options = cmd.data.options();
    let shown = cmd
        .member
        .as_ref()
        .map_or(cmd.user.name.as_str(), |m| m.display_name());
    let values = Values {
        channel: Some(cmd.channel_id),
        input: str_arg(&options, "text").to_owned(),
        target: user_arg(&options, "mitglied").map(|u| u.id),
        count,
        ..Values::new(ctx, guild, cmd.user.id, shown)
    };
    // Nur wen das Mitglied selbst ausgesucht hat, darf die Antwort anpingen.
    let mentions = CreateAllowedMentions::new().users(values.target);
    let built = own.draft.build(&values);

    if own.role.is_none() && own.to.is_none() {
        let mut message = kit::response(built.content, own.private)
            .allowed_mentions(mentions)
            .components(built.rows);
        if let Some(embed) = built.embed {
            message = message.embed(embed);
        }
        let message = CreateInteractionResponse::Message(message);
        return cmd.create_response(ctx, message).await;
    }

    // Rollen und fremde Kanäle können länger dauern, als Discord wartet.
    match own.private || own.to.is_some() {
        true => cmd.defer_ephemeral(ctx).await?,
        false => cmd.defer(ctx).await?,
    }
    let mut lines = vec![];
    let mut failed = false;
    if let Some(role) = own.role {
        let has = roles.contains(&role);
        match change_role(ctx, guild, cmd.user.id, role, own.action, has).await {
            Ok(text) => lines.push(text),
            Err(e) => {
                journal::note(
                    Level::Warn,
                    "custom",
                    &journal::refused(&format!("/{name}, Rolle ändern"), &e),
                );
                let text = describe(&e);
                lines.push(say!(
                    "Ich kann die Rolle <@&{role}> nicht ändern. {text}"
                        | "I can't change the role <@&{role}>. {text}"
                ));
                failed = true;
            }
        }
    }
    let mut edit = EditInteractionResponse::new().allowed_mentions(mentions.clone());
    if failed || own.draft.is_empty() {
        return cmd
            .edit_response(ctx, edit.content(lines.join("\n")))
            .await
            .map(drop);
    }
    if let Some(channel) = own.to {
        let text = match post(ctx, channel, built, mentions).await {
            Ok(()) => tr("✅ Gesendet.").to_owned(),
            Err(e) => {
                journal::note(
                    Level::Warn,
                    "custom",
                    &journal::refused(&format!("/{name}, Antwort in einem anderen Kanal"), &e),
                );
                describe(&e)
            }
        };
        return cmd.edit_response(ctx, edit.content(text)).await.map(drop);
    }
    edit = edit.content(built.content).components(built.rows);
    if let Some(embed) = built.embed {
        edit = edit.embed(embed);
    }
    cmd.edit_response(ctx, edit).await.map(drop)
}

pub async fn post(
    ctx: &Context,
    channel: ChannelId,
    built: Built,
    mentions: CreateAllowedMentions,
) -> serenity::Result<()> {
    let mut message = kit::message(built.content)
        .allowed_mentions(mentions)
        .components(built.rows);
    if let Some(embed) = built.embed {
        message = message.embed(embed);
    }
    channel.send_message(ctx, message).await.map(drop)
}

/// Was für das Mitglied danach gilt.
async fn change_role(
    ctx: &Context,
    guild: GuildId,
    user: UserId,
    role: RoleId,
    action: Action,
    has: bool,
) -> serenity::Result<String> {
    let give = match action {
        Action::Give => true,
        Action::Take => false,
        Action::Toggle => !has,
    };
    let reason = Some(tr("Eigener Befehl"));
    match give {
        true => ctx.http.add_member_role(guild, user, role, reason).await?,
        false => {
            ctx.http
                .remove_member_role(guild, user, role, reason)
                .await?
        }
    }
    Ok(match give {
        true => say!("✅ Du hast jetzt <@&{role}>." | "✅ You now have <@&{role}>."),
        false => say!("✅ Du hast <@&{role}> nicht mehr." | "✅ You no longer have <@&{role}>."),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;

    fn definition(command: &Command) -> Value {
        serde_json::to_value(command.definition("x")).unwrap()
    }

    #[test]
    fn old_commands_still_work_the_same() {
        let old: Stored = serde_json::from_value(json!("Hallo {user}: {text}")).unwrap();
        let old = Command::from(old);
        assert_eq!(old.draft.text, "Hallo {user}: {text}");
        let shown = definition(&old);
        assert_eq!(shown["options"][0]["name"], "text");
        assert_eq!(shown["options"][0]["required"], false);
        // Und die neue Form übersteht das Speichern.
        let new = Command {
            pause: 30,
            roles: vec![RoleId::new(u64::MAX - 1)],
            role: Some(RoleId::new(10)),
            action: Action::Toggle,
            ..old
        };
        let saved = serde_json::to_value(&new).unwrap();
        let back: Stored = serde_json::from_value(saved).unwrap();
        assert_eq!(Command::from(back), new);
    }

    #[test]
    fn required_questions_come_first() {
        let command = Command {
            about: "Grüßt jemanden".into(),
            ask: Ask::Required,
            hint: "Womit".into(),
            member: Ask::Optional,
            ..Command::default()
        };
        let shown = definition(&command);
        assert_eq!(shown["description"], "Grüßt jemanden");
        let options = shown["options"].as_array().unwrap();
        let names: Vec<_> = options
            .iter()
            .map(|o| o["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["text", "mitglied"]);
        assert_eq!(options[0]["description"], "Womit");
    }

    #[test]
    fn roles_and_channels_limit_a_command() {
        let (role, channel) = (RoleId::new(1), ChannelId::new(2));
        let command = Command {
            roles: vec![role],
            channels: vec![channel],
            ..Command::default()
        };
        let refused = |own: &[RoleId], manages, at| command.refusal(own, manages, at).is_some();
        assert!(!refused(&[role], false, channel));
        assert!(!refused(&[], true, channel));
        assert!(refused(&[RoleId::new(9)], false, channel));
        assert!(refused(&[role], true, ChannelId::new(9)));
        let off = Command {
            off: true,
            ..Command::default()
        };
        assert!(off.refusal(&[], true, channel).is_some());
    }

    #[test]
    fn pauses_count_per_member_and_command() {
        let pauses = Pauses::default();
        let (guild, user) = (GuildId::new(1), Some(UserId::new(1)));
        let wait = |user, what: &str, s| pauses.wait(guild, user, what.into(), s);
        assert_eq!(wait(user, "a", 0), None);
        assert_eq!(wait(user, "a", 60), None);
        assert!(wait(user, "a", 60).is_some_and(|s| (59..=60).contains(&s)));
        assert_eq!(wait(user, "b", 60), None);
        assert_eq!(wait(Some(UserId::new(2)), "a", 60), None);
        assert!(pauses.is_running(guild, user, "a".into()));
        pauses.forget(UserId::new(1));
        assert!(!pauses.is_running(guild, user, "a".into()));
    }

    #[test]
    fn commands_are_checked_against_the_server() {
        let places = Places::for_test();
        let base = || Command::simple("x".into());
        assert!(base().checked(&places).is_ok());
        let role_only = Command {
            role: Some(RoleId::new(10)),
            ..Command::default()
        };
        assert!(role_only.clone().checked(&places).is_ok());
        for bad in [
            Command::default(),
            Command {
                to: Some(ChannelId::new(1)),
                ..role_only
            },
            Command {
                role: Some(RoleId::new(11)),
                ..base()
            },
            Command {
                roles: vec![RoleId::new(12)],
                ..base()
            },
            Command {
                channels: vec![ChannelId::new(4)],
                ..base()
            },
            Command {
                to: Some(ChannelId::new(9)),
                ..base()
            },
            Command {
                pause: MAX_PAUSE + 1,
                ..base()
            },
            Command {
                about: "x".repeat(101),
                ..base()
            },
        ] {
            assert!(bad.clone().checked(&places).is_err(), "{bad:?}");
        }
    }
}
