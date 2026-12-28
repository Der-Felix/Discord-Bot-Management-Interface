//! Sichert Rollen und Kanäle eines Servers und stellt Fehlendes wieder her.

use crate::discord::tr;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serenity::all::{
    ButtonStyle, ChannelId, ChannelType, CommandInteraction, CommandOptionType,
    ComponentInteraction, Context, CreateAttachment, CreateChannel, CreateCommand,
    EditInteractionResponse, EditRole, GuildId, Http, PermissionOverwrite, PermissionOverwriteType,
    Permissions, ResolvedValue, RoleId,
};

use super::{
    describe, finish, int_arg,
    kit::{self, allowed, button, now, number, rows, Guilds},
    option, reply, shorten, slash, sub_args, subcommand, Store,
};
use crate::manager::Bot;

const MAX_BACKUPS: usize = 5;
const MAX_FILE: u32 = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct RoleCopy {
    id: u64,
    name: String,
    colour: u32,
    hoist: bool,
    mentionable: bool,
    permissions: u64,
    position: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ChannelCopy {
    id: u64,
    name: String,
    kind: u8,
    parent: Option<u64>,
    topic: Option<String>,
    nsfw: bool,
    slowmode: Option<u16>,
    user_limit: Option<u32>,
    position: u16,
    /// Rolle, erlaubt, verboten. Ausnahmen für einzelne Mitglieder bleiben außen vor.
    access: Vec<(u64, u64, u64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Backup {
    /// Kennung des gesicherten Servers und damit seiner Rolle @everyone.
    server: u64,
    name: String,
    at: u64,
    roles: Vec<RoleCopy>,
    channels: Vec<ChannelCopy>,
}

pub type Data = Guilds<Vec<Backup>>;

pub fn definition() -> CreateCommand {
    let which = || number("nummer", "Nummer aus der Liste", 1, MAX_BACKUPS as u64);
    slash("backup", "Sichert Rollen und Kanäle des Servers")
        .default_member_permissions(Permissions::ADMINISTRATOR)
        .add_option(subcommand("create", "Erstellt eine Sicherung"))
        .add_option(subcommand("list", "Zeigt die Sicherungen"))
        .add_option(
            subcommand("restore", "Legt fehlende Rollen und Kanäle wieder an")
                .add_sub_option(which()),
        )
        .add_option(
            subcommand("export", "Gibt eine Sicherung als Datei aus").add_sub_option(which()),
        )
        .add_option(
            subcommand(
                "import",
                "Übernimmt eine Datei, auch von einem anderen Server",
            )
            .add_sub_option(option(
                CommandOptionType::Attachment,
                "datei",
                "Datei aus /backup export",
            )),
        )
        .add_option(subcommand("delete", "Löscht eine Sicherung").add_sub_option(which()))
}

async fn copy(http: &Http, guild: GuildId) -> serenity::Result<Backup> {
    let info = guild.to_partial_guild(http).await?;
    let mut roles: Vec<_> = info
        .roles
        .values()
        .filter(|r| !r.managed && r.id.get() != guild.get())
        .map(|r| RoleCopy {
            id: r.id.get(),
            name: r.name.clone(),
            colour: r.colour.0,
            hoist: r.hoist,
            mentionable: r.mentionable,
            permissions: r.permissions.bits(),
            position: r.position,
        })
        .collect();
    roles.sort_by_key(|r| std::cmp::Reverse(r.position));
    let channels = guild.channels(http).await?;
    let mut channels: Vec<_> = channels
        .values()
        .map(|c| ChannelCopy {
            id: c.id.get(),
            name: c.name.clone(),
            kind: c.kind.into(),
            parent: c.parent_id.map(|p| p.get()),
            topic: c.topic.clone(),
            nsfw: c.nsfw,
            slowmode: c.rate_limit_per_user,
            user_limit: c.user_limit,
            position: c.position,
            access: c
                .permission_overwrites
                .iter()
                .filter_map(|o| match o.kind {
                    PermissionOverwriteType::Role(r) => {
                        Some((r.get(), o.allow.bits(), o.deny.bits()))
                    }
                    _ => None,
                })
                .collect(),
        })
        .collect();
    channels.sort_by_key(|c| (c.kind != u8::from(ChannelType::Category), c.position));
    Ok(Backup {
        server: guild.get(),
        name: info.name,
        at: now(),
        roles,
        channels,
    })
}

fn push(all: &mut Vec<Backup>, new: Backup) -> usize {
    if all.len() >= MAX_BACKUPS {
        all.remove(0);
    }
    all.push(new);
    all.len()
}

pub async fn create(http: &Http, store: &Store, guild: GuildId) -> Result<String, String> {
    let backup = copy(http, guild).await.map_err(|e| describe(&e))?;
    let (r, c) = (backup.roles.len(), backup.channels.len());
    let n = store.backups.with(guild, |all| push(all, backup));
    Ok(say!(
        "💾 Sicherung {n}: {r} Rollen und {c} Kanäle. Nachrichten sind nicht enthalten."
            | "💾 Backup {n}: {r} roles and {c} channels. Messages are not included."
    ))
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::ADMINISTRATOR) {
        return reply(ctx, cmd, tr("Das dürfen nur Administratoren."), true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    let index = int_arg(&options, "nummer").unwrap_or(1).max(1) as usize - 1;
    let chosen = || store.backups.get(guild).get(index).cloned();
    let missing = tr("Diese Sicherung gibt es nicht.");
    let edit = match sub {
        "create" => {
            let done = create(&ctx.http, &store, guild).await;
            return finish(ctx, cmd, done.unwrap_or_else(|text| text)).await;
        }
        "import" => {
            let file = options.iter().find_map(|o| match o.value {
                ResolvedValue::Attachment(a) if a.size <= MAX_FILE => Some(a),
                _ => None,
            });
            let data = match file {
                Some(a) => a.download().await.ok(),
                None => None,
            };
            let parsed = data.and_then(|d| serde_json::from_slice::<Backup>(&d).ok());
            let text = match parsed.filter(|b| b.roles.len() <= 250 && b.channels.len() <= 500) {
                Some(b) => {
                    let n = store.backups.with(guild, |all| push(all, b));
                    say!(
                        "Übernommen als Sicherung {n}. Mit `/backup restore` legst du alles an."
                            | "Imported as backup {n}. Use `/backup restore` to create everything."
                    )
                }
                None => tr("Diese Datei ist keine gültige Sicherung.").into(),
            };
            return finish(ctx, cmd, text).await;
        }
        "delete" => {
            let gone = store.backups.with(guild, |all| {
                (index < all.len()).then(|| all.remove(index)).is_some()
            });
            return finish(ctx, cmd, if gone { tr("Gelöscht.") } else { missing }).await;
        }
        "export" => match chosen() {
            Some(b) => {
                let json = serde_json::to_vec_pretty(&b).unwrap_or_default();
                let file = CreateAttachment::bytes(json, "backup.json");
                EditInteractionResponse::new().new_attachment(file)
            }
            None => return finish(ctx, cmd, missing).await,
        },
        "restore" => match chosen() {
            Some(b) => {
                let text = say!(
                    "Sicherung von „{}“ vom <t:{}:f>: Ich lege alle Rollen und Kanäle an, deren Namen hier fehlen. Vorhandenes bleibt unverändert, gelöscht wird nichts." | "Backup of \"{}\" from <t:{}:f>: I'll create every role and channel whose name is missing here. Existing ones stay as they are, nothing is deleted.",
                    b.name, b.at
                );
                let yes = button(
                    format!("backup:{index}:{}", b.at),
                    tr("Wiederherstellen"),
                    ButtonStyle::Danger,
                );
                EditInteractionResponse::new()
                    .content(text)
                    .components(rows(vec![yes]))
            }
            None => return finish(ctx, cmd, missing).await,
        },
        _ => {
            let all = store.backups.get(guild);
            let lines = all.iter().enumerate().map(|(i, b)| {
                say!(
                    "{}. „{}“ <t:{}:f> · {} Rollen, {} Kanäle"
                        | "{}. \"{}\" <t:{}:f> · {} roles, {} channels",
                    i + 1,
                    b.name,
                    b.at,
                    b.roles.len(),
                    b.channels.len()
                )
            });
            let text = match lines.collect::<Vec<_>>().join("\n") {
                t if t.is_empty() => tr("Noch keine Sicherung.").into(),
                t => t,
            };
            return finish(ctx, cmd, text).await;
        }
    };
    cmd.edit_response(ctx, edit).await.map(drop)
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let Some(guild) = c.guild_id else {
        return Ok(());
    };
    if !kit::may(c.member.as_ref(), Permissions::ADMINISTRATOR) {
        return kit::whisper(ctx, c, tr("Das dürfen nur Administratoren.")).await;
    }
    let mut parts = c.data.custom_id.split(':').skip(1);
    let index = parts.next().and_then(|p| p.parse::<usize>().ok());
    let at = parts.next().and_then(|p| p.parse::<u64>().ok());
    let all = bot.store().backups.get(guild);
    let found = index.and_then(|i| all.get(i)).filter(|b| Some(b.at) == at);
    let Some(backup) = found else {
        return kit::whisper(ctx, c, tr("Diese Sicherung gibt es nicht mehr.")).await;
    };
    let wait = kit::response(tr("⏳ Wird wiederhergestellt …"), true).components(vec![]);
    kit::replace(ctx, c, wait).await?;
    let text = match restore(ctx, guild, backup).await {
        Ok((roles, channels, failed)) => {
            let mut text = say!(
                "✅ {roles} Rollen und {channels} Kanäle angelegt."
                    | "✅ Created {roles} roles and {channels} channels."
            );
            if let Some(e) = failed {
                text.push_str(&say!(
                    " Einiges ging nicht: {e}" | " Some things failed: {e}"
                ));
            }
            text
        }
        Err(e) => describe(&e),
    };
    let edit = EditInteractionResponse::new().content(shorten(&text, 2000));
    c.edit_response(ctx, edit).await.map(drop)
}

async fn restore(
    ctx: &Context,
    guild: GuildId,
    backup: &Backup,
) -> serenity::Result<(usize, usize, Option<String>)> {
    let info = guild.to_partial_guild(ctx).await?;
    let present = guild.channels(ctx).await?;
    let mut failed = None;
    // Alte Kennung → Rolle oder Kanal auf diesem Server. @everyone trägt die Server-ID.
    let mut roles: HashMap<u64, RoleId> = HashMap::new();
    let (mut new_roles, mut new_channels) = (0, 0);
    for r in &backup.roles {
        if let Some(old) = info.roles.values().find(|x| x.name == r.name && !x.managed) {
            roles.insert(r.id, old.id);
            continue;
        }
        let role = EditRole::new()
            .name(&r.name)
            .colour(r.colour)
            .hoist(r.hoist)
            .mentionable(r.mentionable)
            .permissions(Permissions::from_bits_truncate(r.permissions));
        match guild.create_role(ctx, role).await {
            Ok(created) => {
                roles.insert(r.id, created.id);
                new_roles += 1;
            }
            Err(e) => failed = Some(describe(&e)),
        }
    }
    let mut parents: HashMap<u64, ChannelId> = HashMap::new();
    for c in &backup.channels {
        let parent = c.parent.and_then(|p| parents.get(&p)).copied();
        let same = present
            .values()
            .find(|x| x.name == c.name && u8::from(x.kind) == c.kind && x.parent_id == parent);
        if let Some(old) = same {
            parents.insert(c.id, old.id);
            continue;
        }
        let access = c.access.iter().filter_map(|(role, allow, deny)| {
            let role = match roles.get(role) {
                Some(r) => *r,
                None if *role == backup.server => RoleId::new(guild.get()),
                None => return None,
            };
            Some(PermissionOverwrite {
                allow: Permissions::from_bits_truncate(*allow),
                deny: Permissions::from_bits_truncate(*deny),
                kind: PermissionOverwriteType::Role(role),
            })
        });
        let mut new = CreateChannel::new(&c.name)
            .kind(ChannelType::from(c.kind))
            .permissions(access);
        if let Some(parent) = parent {
            new = new.category(parent);
        }
        if let Some(topic) = &c.topic {
            new = new.topic(topic);
        }
        if c.nsfw {
            new = new.nsfw(true);
        }
        if let Some(s) = c.slowmode.filter(|s| *s > 0) {
            new = new.rate_limit_per_user(s);
        }
        if let Some(limit) = c.user_limit.filter(|l| *l > 0) {
            new = new.user_limit(limit);
        }
        match guild.create_channel(ctx, new).await {
            Ok(created) => {
                parents.insert(c.id, created.id);
                new_channels += 1;
            }
            Err(e) => failed = Some(describe(&e)),
        }
    }
    Ok((new_roles, new_channels, failed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oldest_backup_makes_room_and_files_round_trip() {
        let mut all = vec![];
        for at in 0..7 {
            let backup = Backup {
                at,
                ..Backup::default()
            };
            assert_eq!(push(&mut all, backup), (at as usize + 1).min(MAX_BACKUPS));
        }
        assert_eq!(all[0].at, 2);
        let json = serde_json::to_vec(&all[0]).unwrap();
        assert_eq!(serde_json::from_slice::<Backup>(&json).unwrap(), all[0]);
    }
}
