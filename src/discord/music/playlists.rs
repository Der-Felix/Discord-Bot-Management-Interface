//! Eigene Playlists: die Warteschlange speichern und später wieder starten.
use super::{
    player::{label, Item},
    Request,
};
use crate::discord::tr;
use crate::{
    discord::{option, shorten, slash, str_arg, sub_args, subcommand},
    manager::lock,
};
use serenity::all::{CommandInteraction, CommandOptionType, Context, CreateCommand, Permissions};

pub(super) fn definition() -> CreateCommand {
    let name = |text| {
        option(CommandOptionType::String, "name", text)
            .min_length(1)
            .max_length(50)
    };
    let known = |text| name(text).set_autocomplete(true);
    slash("playlist", "Eigene Playlists speichern und abspielen")
        .add_option(
            subcommand("save", "Speichert die Warteschlange als Playlist")
                .add_sub_option(name("Name der Playlist")),
        )
        .add_option(
            subcommand("play", "Hängt eine Playlist an die Warteschlange an")
                .add_sub_option(known("Name der Playlist")),
        )
        .add_option(
            subcommand("show", "Zeigt die Titel einer Playlist")
                .add_sub_option(known("Name der Playlist")),
        )
        .add_option(subcommand("list", "Zeigt alle Playlists dieses Servers"))
        .add_option(
            subcommand("delete", "Löscht eine Playlist").add_sub_option(known("Name der Playlist")),
        )
}

pub(super) async fn command(
    ctx: &Context,
    cmd: &CommandInteraction,
    req: &Request<'_>,
) -> serenity::Result<()> {
    let (sub, options) = sub_args(cmd.data.options());
    let name = str_arg(&options, "name").trim().to_lowercase();
    let name = name.replace(['`', '\n', '\r'], "");
    let player = req.player();
    req.defer(ctx, sub != "play").await?;
    let manager = req.may(Permissions::MANAGE_GUILD);
    if sub == "list" {
        let mut lines: Vec<String> = lock(&player.settings)
            .playlists
            .iter()
            .map(|(name, p)| {
                say!(
                    "`{name}` – {} Titel, von {}" | "`{name}` – {} titles, by {}",
                    p.tracks.len(),
                    p.owner.map_or("–".into(), |by| format!("<@{by}>"))
                )
            })
            .collect();
        if lines.is_empty() {
            lines.push(
                tr("Noch keine Playlists. Speichere die Warteschlange mit `/playlist save`.")
                    .into(),
            );
        }
        return req.say(ctx, shorten(&lines.join("\n"), 2000)).await;
    }
    if name.is_empty() {
        return req.say(ctx, tr("Gib einen Namen an.")).await;
    }
    if sub == "save" {
        let mut tracks = vec![];
        if let Some(call) = songbird::get(ctx).await.and_then(|v| v.get(req.guild)) {
            let queue = call.lock().await.queue().current_queue();
            tracks.extend(queue.iter().map(|t| t.data::<Item>().entry.clone()));
        }
        tracks.extend(player.pending());
        if tracks.is_empty() {
            let text = tr("Die Warteschlange ist leer. Starte zuerst etwas mit `/play`.");
            return req.say(ctx, text).await;
        }
        let text = match player.save_playlist(&name, req.user, manager, tracks) {
            Ok(n) => say!(
                "💾 `{name}` mit {n} Titeln gespeichert." | "💾 Saved `{name}` with {n} titles."
            ),
            Err(e) => e,
        };
        return req.say(ctx, text).await;
    }
    let Some(list) = lock(&player.settings).playlists.get(&name).cloned() else {
        return req.say(ctx, tr("Diese Playlist gibt es nicht.")).await;
    };
    match sub {
        "delete" => {
            if list.owner != Some(req.user) && !manager {
                let text = tr(
                    "Löschen darf nur, wer die Playlist angelegt hat, oder die Serververwaltung.",
                );
                return req.say(ctx, text).await;
            }
            lock(&player.settings).playlists.remove(&name);
            req.say(ctx, say!("🗑️ `{name}` gelöscht." | "🗑️ `{name}` deleted."))
                .await
        }
        "show" => {
            let mut lines = vec![say!(
                "**{name}** · {} Titel" | "**{name}** · {} titles",
                list.tracks.len()
            )];
            let shown = list.tracks.iter().take(25).enumerate();
            lines.extend(shown.map(|(i, e)| format!("{}. {}", i + 1, label(e))));
            if list.tracks.len() > 25 {
                lines.push(say!(
                    "… und {} weitere" | "… and {} more",
                    list.tracks.len() - 25
                ));
            }
            req.say(ctx, shorten(&lines.join("\n"), 2000)).await
        }
        _ => {
            let call = match req.join(ctx).await {
                Ok(call) => call,
                Err(e) => return req.say(ctx, e).await,
            };
            let idle = call.lock().await.queue().is_empty();
            player.announce_in(req.channel_id, idle);
            let count = list.tracks.len();
            player.queue_later(list.tracks);
            req.say(
                ctx,
                say!(
                    "▶️ `{name}` mit {count} Titeln folgt."
                        | "▶️ `{name}` with {count} titles is up next."
                ),
            )
            .await
        }
    }
}
