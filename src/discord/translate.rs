//! Übersetzer über den öffentlichen Dienst MyMemory.

use crate::discord::tr;
use serenity::all::{
    CommandInteraction, CommandType, Context, CreateCommand, CreateEmbedFooter, GuildId,
    InteractionContext, ResolvedTarget,
};

use crate::manager::Bot;

use super::{
    finish,
    kit::{choices, embed, text},
    net,
    privacy::{self, Purpose},
    slash, str_arg,
};

pub const MENU: &str = "Übersetzen";
/// Der Dienst nimmt höchstens 500 Bytes auf einmal.
const PART: usize = 450;
const MAX_TEXT: usize = 1500;
const LANGUAGES: [(&str, &str); 16] = [
    ("Deutsch", "de"),
    ("Englisch", "en"),
    ("Französisch", "fr"),
    ("Spanisch", "es"),
    ("Italienisch", "it"),
    ("Portugiesisch", "pt"),
    ("Niederländisch", "nl"),
    ("Polnisch", "pl"),
    ("Tschechisch", "cs"),
    ("Türkisch", "tr"),
    ("Russisch", "ru"),
    ("Ukrainisch", "uk"),
    ("Arabisch", "ar"),
    ("Japanisch", "ja"),
    ("Koreanisch", "ko"),
    ("Chinesisch", "zh-CN"),
];

pub fn definitions() -> Vec<CreateCommand> {
    vec![
        slash("translate", "Übersetzt einen Text")
            .add_option(text("text", "Was", MAX_TEXT as u16))
            .add_option(
                choices(text("sprache", "Wohin, Standard: Deutsch", 10), &LANGUAGES)
                    .required(false),
            ),
        CreateCommand::new(MENU)
            .kind(CommandType::Message)
            .add_context(InteractionContext::Guild),
    ]
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !privacy::ask(ctx, bot, cmd, guild, Purpose::Translate).await? {
        return Ok(());
    }
    let options = cmd.data.options();
    let (source, target) = match cmd.data.target() {
        // Rechtsklick auf eine Nachricht: in die Sprache der klickenden Person.
        Some(ResolvedTarget::Message(m)) => {
            let own = cmd.locale.split('-').next().unwrap_or("de");
            let known = LANGUAGES.iter().find(|(_, c)| c.starts_with(own));
            (m.content.clone(), known.map_or("de", |(_, c)| c))
        }
        _ => match str_arg(&options, "sprache") {
            "" => (str_arg(&options, "text").to_owned(), "de"),
            l => (str_arg(&options, "text").to_owned(), l),
        },
    };
    let private = cmd.data.name == MENU;
    match private {
        true => cmd.defer_ephemeral(ctx).await?,
        false => cmd.defer(ctx).await?,
    }
    if source.trim().is_empty() {
        return finish(ctx, cmd, tr("Darin steht kein Text.")).await;
    }
    match translate(&source, target).await {
        Ok(done) => {
            let e = embed(tr("🌐 Übersetzung"), done).footer(CreateEmbedFooter::new("MyMemory"));
            let edit = serenity::all::EditInteractionResponse::new().embed(e);
            cmd.edit_response(ctx, edit).await.map(drop)
        }
        Err(e) => finish(ctx, cmd, e).await,
    }
}

/// Teilt an Satzenden oder Leerzeichen, höchstens `PART` Bytes je Stück.
fn parts(text: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let short: String = text.chars().take(MAX_TEXT).collect();
    for word in short.split_inclusive([' ', '\n']) {
        // Auch ein endloses „Wort“ darf das Limit nicht sprengen.
        let mut word = word;
        while !word.is_empty() {
            let mut end = word.len().min(PART);
            while !word.is_char_boundary(end) {
                end -= 1;
            }
            let (now, later) = word.split_at(end);
            if all.last().is_some_and(|l| l.len() + now.len() > PART) {
                all.push(String::new());
            }
            if let Some(last) = all.last_mut() {
                last.push_str(now);
            }
            word = later;
        }
    }
    all.retain(|p| !p.trim().is_empty());
    all
}

async fn translate(text: &str, target: &str) -> Result<String, String> {
    let mut done = String::new();
    for part in parts(text) {
        let pair = format!("Autodetect|{target}");
        let link = net::link(
            "https://api.mymemory.translated.net/get",
            &[("q", part.as_str()), ("langpair", &pair)],
        );
        let answer = net::json(&link).await?;
        let result = answer["responseData"]["translatedText"]
            .as_str()
            .unwrap_or_default();
        // Gleiche Sprache meldet der Dienst als Fehler, dann bleibt der Text.
        match answer["responseStatus"]
            .as_u64()
            .or_else(|| answer["responseStatus"].as_str()?.parse().ok())
        {
            Some(200) if !result.is_empty() => done.push_str(result),
            Some(403) => done.push_str(part.trim()),
            Some(429) => {
                return Err(tr(
                    "Das kostenlose Kontingent des Übersetzers ist für heute aufgebraucht.",
                )
                .into())
            }
            _ => return Err(tr("Der Übersetzer konnte diesen Text nicht übersetzen.").into()),
        }
        done.push(' ');
    }
    Ok(done.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_are_split_without_losing_anything() {
        for text in ["ä".repeat(1200), "Hallo Welt. ".repeat(100), "kurz".into()] {
            let all = parts(&text);
            assert!(all.iter().all(|p| p.len() <= PART));
            assert_eq!(all.concat(), text);
        }
        assert!(parts("  ").is_empty());
    }

    #[tokio::test]
    #[ignore = "braucht Internet"]
    async fn service_translates_and_keeps_same_language() {
        assert_eq!(
            translate("Good morning", "de").await.unwrap(),
            "Guten Morgen"
        );
        assert!(translate("Guten Morgen, wie geht es dir?", "de")
            .await
            .unwrap()
            .contains("Morgen"));
    }
}
