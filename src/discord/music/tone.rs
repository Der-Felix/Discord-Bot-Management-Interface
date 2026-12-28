//! `/volume`: Lautstärke, Bass, Höhen und Effekte auf einer Seite mit Schaltflächen.

use crate::discord::tr;
use serenity::all::{
    Builder, ButtonStyle, CommandInteraction, ComponentInteraction, Context, CreateActionRow,
    CreateButton, EditInteractionResponse, GuildId,
};

use super::{
    audio::{Effects, EFFECTS, LEVELS},
    listeners, Request, NOT_DJ,
};
use crate::{
    discord::{int_arg, kit, str_arg},
    manager::Bot,
};

/// Zurück zum Original.
const RESET: [(&str, &str); 4] = [
    ("volume", "100"),
    ("bass", "aus"),
    ("treble", "aus"),
    ("effect", "aus"),
];

fn page(sound: &Effects, notice: Option<&str>) -> EditInteractionResponse {
    let own = sound.names();
    let [bass, treble, effect] = own.map(tr);
    let mut body = say!(
        "**Lautstärke:** {} %\n**Bass:** {bass}\n**Höhen:** {treble}\n**Effekt:** {effect}\n\n\
         Gilt sofort für alle im Kanal und bleibt gespeichert." | "**Volume:** {} %\n**Bass:** {bass}\n**Treble:** {treble}\n**Effect:** {effect}\n\nApplies right away to everyone in the channel and is saved.",
        sound.percent()
    );
    if let Some(notice) = notice {
        body.push_str(&format!("\n\n❌ {notice}"));
    }
    let button =
        |id: &str, label: &str| kit::button(format!("tone:{id}"), label, ButtonStyle::Secondary);
    // Die gewählte Stufe ist farbig.
    let choices = |key: &str, title: &str, names: Vec<&'static str>, current: &str| {
        let all = names.into_iter().map(|name| -> CreateButton {
            let style = match name == current {
                true => ButtonStyle::Primary,
                false => ButtonStyle::Secondary,
            };
            kit::button(
                format!("tone:{key}:{name}"),
                format!("{title} {}", tr(name)),
                style,
            )
        });
        CreateActionRow::Buttons(all.collect())
    };
    let levels = || LEVELS.iter().map(|(name, _)| *name).collect();
    let effects = EFFECTS.iter().map(|(name, _)| *name).collect();
    EditInteractionResponse::new()
        .embed(kit::embed(tr("🎚️ Klang"), body))
        .components(vec![
            CreateActionRow::Buttons(vec![
                button("quieter", tr("Leiser")),
                button("louder", tr("Lauter")),
                button("reset", tr("Zurücksetzen")),
            ]),
            choices("bass", tr("Bass"), levels(), own[0]),
            choices("treble", tr("Höhen"), levels(), own[1]),
            choices("effect", tr("Effekt"), effects, own[2]),
        ])
}

/// Was eine Schaltfläche ändert. Unbekanntes ändert nichts.
fn changes(id: &str) -> Vec<(&str, &str)> {
    let mut parts = id.split(':').skip(1);
    match (parts.next(), parts.next()) {
        (Some("reset"), None) => RESET.to_vec(),
        (Some(step @ ("louder" | "quieter")), None) => vec![(step, "")],
        (Some(key @ ("bass" | "treble")), Some(name)) if LEVELS.iter().any(|(n, _)| *n == name) => {
            vec![(key, name)]
        }
        (Some("effect"), Some(name)) if EFFECTS.iter().any(|(n, _)| *n == name) => {
            vec![("effect", name)]
        }
        _ => vec![],
    }
}

impl Request<'_> {
    /// Ändert den Klang, wenn das Mitglied im selben Kanal ist und steuern darf.
    pub(super) async fn tune(
        &self,
        ctx: &Context,
        changes: &[(&str, &str)],
    ) -> Result<(), &'static str> {
        let voice = songbird::get(ctx)
            .await
            .ok_or(tr("Musik ist nicht verfügbar."))?;
        let channel = self
            .user_channel(ctx)
            .ok_or(tr("Du musst in einem Sprachkanal sein."))?;
        let call = voice.get(self.guild);
        if let Some(call) = &call {
            let own = call.lock().await.current_channel();
            if own.is_some_and(|c| c.0.get() != channel.get()) {
                return Err(tr("Ich spiele gerade in einem anderen Sprachkanal."));
            }
        }
        if !self.is_dj(&listeners(&ctx.cache, self.guild, channel)) {
            return Err(tr(NOT_DJ));
        }
        let player = self.player();
        for (name, value) in changes {
            player.effects.adjust(name, value);
        }
        if let Some(call) = call {
            for track in call.lock().await.queue().current_queue() {
                let _ = track.set_volume(player.effects.gain());
            }
        }
        player.refresh();
        Ok(())
    }

    async fn show_tone(&self, ctx: &Context, notice: Option<&str>) -> serenity::Result<()> {
        page(&self.player().effects, notice)
            .execute(ctx, self.token)
            .await
            .map(drop)
    }

    /// Öffnet die Seite als eigene Nachricht, die nur das Mitglied sieht.
    pub(in crate::discord) async fn open_tone(&self, ctx: &Context) -> serenity::Result<()> {
        self.defer(ctx, true).await?;
        self.show_tone(ctx, None).await
    }
}

pub(super) async fn command(
    ctx: &Context,
    cmd: &CommandInteraction,
    req: &Request<'_>,
) -> serenity::Result<()> {
    let options = cmd.data.options();
    let percent = int_arg(&options, "prozent").map(|n| n.to_string());
    let changes: Vec<_> = [
        ("volume", percent.as_deref().unwrap_or_default()),
        ("bass", str_arg(&options, "bass")),
        ("treble", str_arg(&options, "hoehen")),
        ("effect", str_arg(&options, "effekt")),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .collect();
    if changes.is_empty() {
        return req.open_tone(ctx).await;
    }
    req.defer(ctx, true).await?;
    let done = req.tune(ctx, &changes).await;
    req.show_tone(ctx, done.err()).await
}

pub(in crate::discord) async fn on_button(
    ctx: &Context,
    bot: &Bot,
    c: &ComponentInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    c.defer(ctx).await?;
    let req = Request::button(bot, c, guild);
    let done = match changes(&c.data.custom_id) {
        all if all.is_empty() => Ok(()),
        all => req.tune(ctx, &all).await,
    };
    req.show_tone(ctx, done.err()).await
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_button_changes_the_sound_and_marks_the_choice() {
        let sound = Effects::default();
        let shown = |sound: &Effects| serde_json::to_value(page(sound, Some("Fehler"))).unwrap();
        let mut ids = HashSet::new();
        let first = shown(&sound);
        let rows = first["components"].as_array().unwrap();
        assert!(rows.len() <= 5);
        for row in rows {
            let buttons = row["components"].as_array().unwrap();
            assert!((1..=5).contains(&buttons.len()));
            for b in buttons {
                let id = b["custom_id"].as_str().unwrap().to_owned();
                assert!(!changes(&id).is_empty(), "{id}");
                assert!(ids.insert(id));
            }
        }
        for id in ["tone:bass:stark", "tone:treble:leicht", "tone:effect:8d"] {
            for (name, value) in changes(id) {
                sound.adjust(name, value);
            }
            let json = shown(&sound);
            let all = json["components"].as_array().unwrap().iter();
            let mut all = all.flat_map(|r| r["components"].as_array().unwrap());
            assert!(all.any(|b| b["custom_id"] == id && b["style"] == 1), "{id}");
        }
        for (name, value) in changes("tone:reset") {
            sound.adjust(name, value);
        }
        assert_eq!(sound.gain(), 1.0);
        for bad in [
            "tone",
            "tone:bass",
            "tone:bass:laut",
            "tone:volume:9",
            "tone:x",
        ] {
            assert!(changes(bad).is_empty(), "{bad}");
        }
    }
}
