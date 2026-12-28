//! Rollen per Schaltfläche oder Auswahlmenü.

use crate::discord::tr;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, CommandOptionType, ComponentInteraction,
    ComponentInteractionDataKind, Context, CreateActionRow, CreateCommand, CreateSelectMenu,
    CreateSelectMenuKind, CreateSelectMenuOption, GuildId, Http, MessageId, Permissions, RoleId,
};

use super::{
    describe, finish,
    kit::{self, allowed, bool_arg, button, choices, embed, role_arg, rows, text, Guilds},
    option,
    reaction::check_role,
    reply,
    settings::{length, Places},
    slash, str_arg, Store,
};
use crate::manager::Bot;

const MAX_ROLES: usize = 10;
const MAX_PANELS: usize = 100;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Panel {
    roles: Vec<RoleId>,
    /// Höchstens eine der Rollen zur selben Zeit.
    single: bool,
}

pub type Data = Guilds<HashMap<MessageId, Panel>>;

/// Eine neue Nachricht mit Rollen zum Anklicken.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    title: String,
    channel: Option<ChannelId>,
    roles: Vec<RoleId>,
    menu: bool,
    single: bool,
}

pub async fn apply(
    store: &Store,
    http: &Http,
    guild: GuildId,
    form: Form,
    places: &Places,
) -> Result<(), String> {
    let channel = form.channel.ok_or("Wähle einen Kanal.")?;
    places.channel(Some(channel))?;
    let title = form.title.trim();
    if title.is_empty() {
        return Err("Die Überschrift fehlt.".into());
    }
    length(title, 200)?;
    if !(1..=MAX_ROLES).contains(&form.roles.len()) {
        return Err(format!("Wähle 1 bis {MAX_ROLES} Rollen."));
    }
    if form.roles.iter().collect::<HashSet<_>>().len() != form.roles.len() {
        return Err("Eine Rolle steht zweimal in der Liste.".into());
    }
    let mut roles = vec![];
    for role in form.roles {
        places.assignable(Some(role))?;
        roles.push((role, places.role_name(role).to_owned()));
    }
    let look = (form.menu, form.single);
    let sent = send(store, http, guild, channel, title, roles, look).await;
    sent.map_err(|e| describe(&e))
}

/// `look`: Auswahlmenü statt Schaltflächen und nur eine Rolle zur selben Zeit.
async fn send(
    store: &Store,
    http: &Http,
    guild: GuildId,
    channel: ChannelId,
    title: &str,
    roles: Vec<(RoleId, String)>,
    (menu, single): (bool, bool),
) -> serenity::Result<()> {
    let components = match menu {
        true => {
            let all = roles.iter();
            let all = all.map(|(id, name)| CreateSelectMenuOption::new(name, id.to_string()));
            let kind = CreateSelectMenuKind::String {
                options: all.collect(),
            };
            let max = if single { 1 } else { roles.len() as u8 };
            let menu = CreateSelectMenu::new("roles:menu", kind)
                .placeholder(tr("Rollen wählen"))
                .min_values(0)
                .max_values(max);
            vec![CreateActionRow::SelectMenu(menu)]
        }
        false => {
            let all = roles.iter();
            let all = all.map(|(id, n)| button(format!("roles:{id}"), n, ButtonStyle::Secondary));
            rows(all.collect())
        }
    };
    let list = roles.iter().map(|(id, _)| format!("<@&{id}>"));
    let body = list.collect::<Vec<_>>().join("\n");
    let message = kit::message("")
        .embed(embed(title, body))
        .components(components);
    let sent = channel.send_message(http, message).await?.id;
    let panel = Panel {
        roles: roles.into_iter().map(|(id, _)| id).collect(),
        single,
    };
    store.panels.with(guild, |all| {
        if all.len() >= MAX_PANELS {
            if let Some(oldest) = all.keys().min().copied() {
                all.remove(&oldest);
            }
        }
        all.insert(sent, panel);
    });
    Ok(())
}

impl Panel {
    /// Rollen, die dazukommen und wegfallen. `picked` sind die gewählten Rollen; bei
    /// Schaltflächen (`toggle`) schaltet ein Klick um.
    fn change(
        &self,
        has: &[RoleId],
        picked: &[RoleId],
        toggle: bool,
    ) -> (Vec<RoleId>, Vec<RoleId>) {
        let own = |r: &&RoleId| self.roles.contains(r);
        let add: Vec<_> = picked
            .iter()
            .filter(own)
            .filter(|r| !has.contains(r))
            .copied()
            .collect();
        let drop = has.iter().filter(own).filter(|r| match toggle {
            true => picked.contains(r) || self.single && !add.is_empty(),
            false => !picked.contains(r),
        });
        (add.clone(), drop.copied().collect())
    }
}

pub fn definition() -> CreateCommand {
    let mut command = slash("rolepanel", "Sendet Rollen zum Anklicken in diesen Kanal")
        .default_member_permissions(Permissions::MANAGE_ROLES)
        .add_option(text("titel", "Überschrift", 200))
        .add_option(option(CommandOptionType::Role, "rolle1", "Erste Rolle"));
    for i in 2..=MAX_ROLES {
        let name = format!("rolle{i}");
        command = command
            .add_option(option(CommandOptionType::Role, &name, "Weitere Rolle").required(false));
    }
    let kinds = [("Schaltflächen", "buttons"), ("Auswahlmenü", "menu")];
    command
        .add_option(choices(text("art", "Standard: Schaltflächen", 10), &kinds).required(false))
        .add_option(
            option(
                CommandOptionType::Boolean,
                "einzeln",
                "Nur eine Rolle zur selben Zeit",
            )
            .required(false),
        )
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MANAGE_ROLES) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Rollen verwalten“."), true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let options = cmd.data.options();
    let mut roles = vec![];
    for i in 1..=MAX_ROLES {
        let Some(role) = role_arg(&options, &format!("rolle{i}")) else {
            continue;
        };
        if roles.iter().any(|(id, _)| *id == role.id) {
            continue;
        }
        if let Err(text) = check_role(ctx, cmd, guild, role).await {
            return finish(ctx, cmd, format!("<@&{}>: {text}", role.id)).await;
        }
        roles.push((role.id, role.name.clone()));
    }
    let single = bool_arg(&options, "einzeln").unwrap_or(false);
    let title = str_arg(&options, "titel");
    let look = (str_arg(&options, "art") == "menu", single);
    let (store, channel) = (bot.store(), cmd.channel_id);
    match send(&store, &ctx.http, guild, channel, title, roles, look).await {
        Ok(()) => finish(ctx, cmd, tr("✅ Rollen stehen bereit.")).await,
        Err(e) => finish(ctx, cmd, describe(&e)).await,
    }
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let (Some(guild), Some(member)) = (c.guild_id, &c.member) else {
        return Ok(());
    };
    let panel = bot
        .store()
        .panels
        .with(guild, |all| all.get(&c.message.id).cloned());
    let Some(panel) = panel else {
        return kit::whisper(ctx, c, tr("Diese Auswahl gilt nicht mehr.")).await;
    };
    let parse = |s: &str| s.parse().ok().filter(|r: &u64| *r != 0).map(RoleId::new);
    let (picked, toggle): (Vec<_>, _) = match &c.data.kind {
        ComponentInteractionDataKind::StringSelect { values } => {
            (values.iter().filter_map(|v| parse(v)).collect(), false)
        }
        _ => {
            let id = c.data.custom_id.strip_prefix("roles:").and_then(parse);
            (id.into_iter().collect(), true)
        }
    };
    let (add, remove) = panel.change(&member.roles, &picked, toggle);
    c.defer_ephemeral(ctx).await?;
    let reason = Some(tr("Rollenauswahl"));
    let mut done = vec![];
    for (roles, plus) in [(&add, true), (&remove, false)] {
        for role in roles {
            let result = match plus {
                true => {
                    ctx.http
                        .add_member_role(guild, c.user.id, *role, reason)
                        .await
                }
                false => {
                    ctx.http
                        .remove_member_role(guild, c.user.id, *role, reason)
                        .await
                }
            };
            let sign = if plus { "➕" } else { "➖" };
            done.push(match result {
                Ok(()) => format!("{sign} <@&{role}>"),
                Err(e) => format!("⚠️ <@&{role}>: {}", describe(&e)),
            });
        }
    }
    let text = match done.is_empty() {
        true => tr("Nichts geändert.").into(),
        false => done.join("\n"),
    };
    let edit = serenity::all::EditInteractionResponse::new().content(text);
    c.edit_response(ctx, edit).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_toggle_and_exclude_each_other() {
        let r = RoleId::new;
        let mut p = Panel {
            roles: vec![r(1), r(2), r(3)],
            single: false,
        };
        assert_eq!(p.change(&[r(1), r(9)], &[r(2)], true), (vec![r(2)], vec![]));
        assert_eq!(p.change(&[r(1), r(9)], &[r(1)], true), (vec![], vec![r(1)]));
        // Fremde Rollen vergibt oder nimmt die Auswahl nie.
        assert_eq!(p.change(&[r(9)], &[r(9), r(8)], true), (vec![], vec![]));
        assert_eq!(
            p.change(&[r(1), r(9)], &[r(3)], false),
            (vec![r(3)], vec![r(1)])
        );
        p.single = true;
        assert_eq!(
            p.change(&[r(1), r(9)], &[r(2)], true),
            (vec![r(2)], vec![r(1)])
        );
    }
}
