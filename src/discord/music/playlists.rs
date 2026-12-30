//! Playlists des Servers, eigene Listen und Favoriten sowie „Zuletzt gespielt“.
use super::{
    player::label,
    rights::Task,
    shelves::{own_label, pick, star_label, Pick},
    sources::Entry,
    Request,
};
use crate::discord::tr;
use crate::{
    discord::{
        int_arg, kit::bool_arg, option, shorten, slash, str_arg, sub_args, subcommand, Store,
    },
    manager::lock,
};
use serenity::all::{
    CommandInteraction, CommandOptionType, Context, CreateCommand, CreateCommandOption, GuildId,
    Permissions, UserId,
};

/// So viele Titel passen in eine Antwort.
const SHOWN: usize = 25;

pub(super) fn definition() -> CreateCommand {
    let name = |text, max| {
        option(CommandOptionType::String, "name", text)
            .min_length(1)
            .max_length(max)
    };
    // Das Zeichen vor eigenen Listen zählt mit.
    let known = |text| name(text, 60).set_autocomplete(true);
    let number = |id, text| {
        option(CommandOptionType::Integer, id, text)
            .required(false)
            .min_int_value(1)
    };
    let private = option(
        CommandOptionType::Boolean,
        "privat",
        "Nur du siehst und spielst sie",
    );
    let all: Vec<CreateCommandOption> = vec![
        subcommand("save", "Speichert die Warteschlange als Playlist")
            .add_sub_option(name("Name der Playlist", 50))
            .add_sub_option(private.required(false)),
        subcommand("play", "Hängt eine Playlist an die Warteschlange an")
            .add_sub_option(known("Name der Playlist")),
        subcommand("show", "Zeigt die Titel einer Playlist")
            .add_sub_option(known("Name der Playlist")),
        subcommand(
            "list",
            "Zeigt die Playlists dieses Servers und deine eigenen",
        ),
        subcommand("delete", "Löscht eine Playlist").add_sub_option(known("Name der Playlist")),
        subcommand("like", "Merkt den laufenden Titel in deinen Favoriten"),
        subcommand(
            "favorites",
            "Spielt deine Favoriten oder entfernt einen davon",
        )
        .add_sub_option(number("nummer", "Nur diesen Titel spielen"))
        .add_sub_option(number("entfernen", "Nummer, die aus der Liste soll")),
        subcommand(
            "recent",
            "Zeigt, was zuletzt lief, oder spielt es noch einmal",
        )
        .add_sub_option(number("nummer", "Diesen Titel spielen")),
    ];
    slash(
        "playlist",
        "Playlists, Favoriten und zuletzt gespielte Titel",
    )
    .set_options(all)
}

/// Vorschläge für `name`: erst die Listen des Servers, dann die eigenen.
pub(super) fn names_for(store: &Store, guild: GuildId, user: UserId) -> Vec<String> {
    let player = store.music.get(guild);
    let mut all: Vec<String> = lock(&player.settings).playlists.keys().cloned().collect();
    store.shelves.read(guild, |own| {
        if !own.favourites(user).is_empty() {
            all.push(star_label());
        }
        all.extend(own.names(user).iter().map(|name| own_label(name)));
    });
    all
}

/// Titel mit Nummern, höchstens so viele, wie in eine Antwort passen.
fn numbered<'a>(head: String, all: impl ExactSizeIterator<Item = &'a Entry>) -> String {
    let count = all.len();
    let mut lines = vec![head];
    lines.extend(
        all.take(SHOWN)
            .zip(1..)
            .map(|(e, i)| format!("{i}. {}", label(e))),
    );
    if count > SHOWN {
        lines.push(say!("… und {} weitere" | "… and {} more", count - SHOWN));
    }
    shorten(&lines.join("\n"), 2000)
}

/// Die Titel einer Liste, wenn es sie gibt und das Mitglied sie sehen darf.
fn find(req: &Request<'_>, list: &Pick) -> Option<Vec<Entry>> {
    let store = req.bot.store();
    let own = |f: &dyn Fn(&super::shelves::Shelves) -> Option<Vec<Entry>>| {
        store.shelves.read(req.guild, |all| f(all))
    };
    match list {
        Pick::Favourites => {
            own(&|all| Some(all.favourites(req.user).to_vec()).filter(|list| !list.is_empty()))
        }
        Pick::Own(name) => own(&|all| all.list(req.user, name).cloned()),
        // Ohne Zeichen getippt: Fehlt die Liste beim Server, zählt die eigene.
        Pick::Server(name) => {
            let player = req.player();
            let shared = lock(&player.settings).playlists.get(name).cloned();
            shared
                .map(|list| list.tracks)
                .or_else(|| own(&|all| all.list(req.user, name).cloned()))
        }
    }
}

fn shown_name(list: &Pick) -> String {
    match list {
        Pick::Favourites => star_label(),
        Pick::Own(name) => own_label(name),
        Pick::Server(name) => name.clone(),
    }
}

pub(super) async fn command(
    ctx: &Context,
    cmd: &CommandInteraction,
    req: &Request<'_>,
) -> serenity::Result<()> {
    let (sub, options) = sub_args(cmd.data.options());
    let number = int_arg(&options, "nummer").and_then(|n| usize::try_from(n).ok());
    match sub {
        "like" => return req.run(ctx, "like", "", true).await,
        "favorites" => {
            let gone = int_arg(&options, "entfernen").and_then(|n| usize::try_from(n).ok());
            return favorites(ctx, req, number, gone).await;
        }
        "recent" => return recent(ctx, req, number).await,
        _ => {}
    }
    // Auch ein Name ohne Schloss kann auf eine persönliche Liste verweisen.
    // Nur der laufende Titel gehört in den gemeinsamen Kanal.
    req.defer(ctx, true).await?;
    if sub == "list" {
        return list(ctx, req).await;
    }
    let mut list = pick(str_arg(&options, "name"));
    if matches!(&list, Pick::Own(name) | Pick::Server(name) if name.is_empty()) {
        return req.say(ctx, tr("Gib einen Namen an.")).await;
    }
    if let (Pick::Server(name), Some(true)) = (&list, bool_arg(&options, "privat")) {
        list = Pick::Own(name.clone());
    }
    match sub {
        "save" => save(ctx, req, list).await,
        "delete" => delete(ctx, req, list).await,
        _ => {
            let Some(tracks) = find(req, &list) else {
                return req.say(ctx, tr("Diese Playlist gibt es nicht.")).await;
            };
            let name = shown_name(&list);
            if sub == "show" {
                let head = say!(
                    "**{name}** · {} Titel" | "**{name}** · {} titles",
                    tracks.len()
                );
                return req.say(ctx, numbered(head, tracks.iter())).await;
            }
            let count = tracks.len();
            let text = say!(
                "▶️ `{name}` mit {count} Titeln folgt."
                    | "▶️ `{name}` with {count} titles is up next."
            );
            play(ctx, req, tracks, text).await
        }
    }
}

/// Seiten hinter den Schaltflächen im Menü.
pub(in crate::discord) async fn on_button(
    ctx: &Context,
    req: &Request<'_>,
    key: &str,
) -> serenity::Result<()> {
    if key == "recent" {
        return recent(ctx, req, None).await;
    }
    req.defer(ctx, true).await?;
    let text = match find(req, &Pick::Favourites) {
        None => tr(NO_FAVOURITES).into(),
        Some(all) => {
            let head = tr("**⭐ Deine Favoriten** · Abspielen mit `/playlist favorites`");
            numbered(head.into(), all.iter())
        }
    };
    req.say(ctx, text).await
}

const NO_FAVOURITES: &str =
    "Noch keine Favoriten. Merke dir den laufenden Titel mit `/playlist like`.";

/// Reiht Titel ein. Der Player lädt sie danach der Reihe nach.
async fn play(
    ctx: &Context,
    req: &Request<'_>,
    tracks: Vec<Entry>,
    text: String,
) -> serenity::Result<()> {
    if let Err(text) = req.check(Task::Add, &[]) {
        return req.say(ctx, text).await;
    }
    let call = match req.join(ctx).await {
        Ok(call) => call,
        Err(e) => return req.say(ctx, e).await,
    };
    let idle = call.lock().await.queue().is_empty();
    let player = req.player();
    player.announce_in(req.channel_id, idle);
    player.wish(tracks);
    req.say(ctx, text).await
}

async fn list(ctx: &Context, req: &Request<'_>) -> serenity::Result<()> {
    let player = req.player();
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
    req.bot.store().shelves.read(req.guild, |own| {
        let line = |name: String, count: usize| {
            say!(
                "`{name}` – {count} Titel, nur für dich"
                    | "`{name}` – {count} titles, only for you"
            )
        };
        let stars = own.favourites(req.user).len();
        if stars > 0 {
            lines.push(line(star_label(), stars));
        }
        for name in own.names(req.user) {
            let count = own.list(req.user, &name).map_or(0, Vec::len);
            lines.push(line(own_label(&name), count));
        }
    });
    if lines.is_empty() {
        lines.push(
            tr("Noch keine Playlists. Speichere die Warteschlange mit `/playlist save`.").into(),
        );
    }
    req.say(ctx, shorten(&lines.join("\n"), 2000)).await
}

async fn save(ctx: &Context, req: &Request<'_>, list: Pick) -> serenity::Result<()> {
    let player = req.player();
    if matches!(list, Pick::Server(_)) {
        if let Err(text) = req.check(Task::Lists, &[]) {
            return req.say(ctx, text).await;
        }
    }
    let call = songbird::get(ctx).await.and_then(|v| v.get(req.guild));
    let tracks = player.whole_queue(call.as_ref()).await;
    if tracks.is_empty() {
        let text = tr("Die Warteschlange ist leer. Starte zuerst etwas mit `/play`.");
        return req.say(ctx, text).await;
    }
    let done = match &list {
        Pick::Favourites => Err(tr("Einzelne Titel merkst du dir mit `/playlist like`.").into()),
        Pick::Own(name) => {
            let store = req.bot.store();
            store
                .shelves
                .with(req.guild, |own| own.save(req.user, name, tracks))
        }
        Pick::Server(name) => {
            let manager = req.may(Permissions::MANAGE_GUILD);
            player.save_playlist(name, Some(req.user), manager, tracks)
        }
    };
    let name = shown_name(&list);
    let text = match done {
        Ok(n) => {
            say!("💾 `{name}` mit {n} Titeln gespeichert." | "💾 Saved `{name}` with {n} titles.")
        }
        Err(e) => e,
    };
    req.say(ctx, text).await
}

async fn delete(ctx: &Context, req: &Request<'_>, list: Pick) -> serenity::Result<()> {
    let store = req.bot.store();
    let missing = tr("Diese Playlist gibt es nicht.");
    let gone = match &list {
        Pick::Favourites => {
            let text = tr("Einzelne Favoriten entfernst du mit `/playlist favorites`.");
            return req.say(ctx, text).await;
        }
        Pick::Own(name) => store
            .shelves
            .with(req.guild, |own| own.delete(req.user, name)),
        Pick::Server(name) => match delete_shared(req, name) {
            Ok(gone) => gone,
            Err(text) => return req.say(ctx, text).await,
        },
    };
    let name = shown_name(&list);
    let text = match gone {
        true => say!("🗑️ `{name}` gelöscht." | "🗑️ `{name}` deleted."),
        false => missing.into(),
    };
    req.say(ctx, text).await
}

/// `false`: Die Liste gibt es nicht.
fn delete_shared(req: &Request<'_>, name: &str) -> Result<bool, &'static str> {
    let player = req.player();
    let mut settings = lock(&player.settings);
    let Some(list) = settings.playlists.get(name) else {
        return Ok(false);
    };
    if list.owner != Some(req.user) && !req.may(Permissions::MANAGE_GUILD) {
        return Err(tr(
            "Löschen darf nur, wer die Playlist angelegt hat, oder die Serververwaltung.",
        ));
    }
    settings.playlists.remove(name);
    Ok(true)
}

async fn favorites(
    ctx: &Context,
    req: &Request<'_>,
    number: Option<usize>,
    gone: Option<usize>,
) -> serenity::Result<()> {
    req.defer(ctx, true).await?;
    let store = req.bot.store();
    if let Some(gone) = gone {
        let gone = store
            .shelves
            .with(req.guild, |own| own.unlike(req.user, gone));
        let text = match gone {
            Some(entry) => {
                let title = label(&entry);
                say!("🗑️ {title} entfernt." | "🗑️ {title} removed.")
            }
            None => tr(NO_NUMBER).into(),
        };
        return req.say(ctx, text).await;
    }
    let Some(all) = find(req, &Pick::Favourites) else {
        return req.say(ctx, tr(NO_FAVOURITES)).await;
    };
    again(ctx, req, all, number).await
}

const NO_NUMBER: &str = "Diese Nummer gibt es in der Liste nicht.";

async fn recent(ctx: &Context, req: &Request<'_>, number: Option<usize>) -> serenity::Result<()> {
    req.defer(ctx, true).await?;
    let store = req.bot.store();
    let all: Vec<_> = store
        .shelves
        .read(req.guild, |own| own.recent().iter().cloned().collect());
    if all.is_empty() {
        let text = tr("Hier lief noch nichts.");
        return req.say(ctx, text).await;
    }
    if number.is_some() {
        return again(ctx, req, all, number).await;
    }
    let head = tr("**Zuletzt gespielt** · Noch einmal mit `/playlist recent` und der Nummer");
    req.say(ctx, numbered(head.into(), all.iter())).await
}

/// Spielt einen Titel der Liste oder ohne Nummer alle.
async fn again(
    ctx: &Context,
    req: &Request<'_>,
    all: Vec<Entry>,
    number: Option<usize>,
) -> serenity::Result<()> {
    let Some(number) = number else {
        let count = all.len();
        let name = star_label();
        let text = say!(
            "▶️ `{name}` mit {count} Titeln folgt." | "▶️ `{name}` with {count} titles is up next."
        );
        return play(ctx, req, all, text).await;
    };
    let Some(entry) = number.checked_sub(1).and_then(|i| all.into_iter().nth(i)) else {
        return req.say(ctx, tr(NO_NUMBER)).await;
    };
    let title = label(&entry);
    let text = say!("➕ {title} folgt." | "➕ {title} is up next.");
    play(ctx, req, vec![entry], text).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::Bot;

    #[test]
    fn suggestions_show_only_the_own_private_lists() {
        let bot = Bot::for_test(&["music"]);
        let store = bot.store();
        let guild = GuildId::new(5);
        let (me, other) = (UserId::new(1), UserId::new(2));
        let tracks = || vec![Entry::new("https://a.example/1")];
        let player = store.music.get(guild);
        player
            .save_playlist("party", Some(other), false, tracks())
            .unwrap();
        store.shelves.with(guild, |own| {
            own.save(me, "schlafen", tracks()).unwrap();
            own.save(other, "geheim", tracks()).unwrap();
            own.like(me, tracks().remove(0)).unwrap();
        });
        assert_eq!(
            names_for(&store, guild, me),
            ["party", "⭐ Favoriten", "🔒 schlafen"]
        );
        assert_eq!(names_for(&store, guild, other), ["party", "🔒 geheim"]);
        assert!(names_for(&store, GuildId::new(6), me).is_empty());
    }

    #[test]
    fn long_lists_fit_into_one_message() {
        let mut entry = Entry::new("https://a.example/1");
        entry.title = "x".repeat(500);
        let all = vec![entry; 200];
        let text = numbered("**x**".into(), all.iter());
        assert!(text.chars().count() <= 2000);
        assert!(text.starts_with("**x**\n1. `x"));
    }
}
