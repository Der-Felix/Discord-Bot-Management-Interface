//! Umfragen als native Discord-Umfragen. Stimmen und Ablauf verwaltet Discord, sie
//! ueberstehen daher auch Stopp, Modulwechsel und Neustart.

use crate::discord::tr;
use std::time::Duration;

use serenity::all::{
    create_poll::Ready, CommandInteraction, CommandOptionType, Context, CreateCommand,
    CreateInteractionResponse, CreateInteractionResponseMessage, CreatePoll, CreatePollAnswer,
    Permissions, ResolvedOption, ResolvedValue,
};

use super::{describe, int_arg, option, reply, slash, str_arg};

// Grenzen von Discord.
pub const MAX_QUESTION: u16 = 300;
pub const MAX_ANSWER: u16 = 55;
pub const MAX_ANSWERS: usize = 10;
pub const MAX_HOURS: i64 = 32 * 24;

pub fn definition() -> CreateCommand {
    let mut command = slash("poll", "Startet eine Umfrage in diesem Kanal")
        .default_member_permissions(Permissions::SEND_POLLS)
        .add_option(
            option(
                CommandOptionType::String,
                "frage",
                "Worüber wird abgestimmt?",
            )
            .max_length(MAX_QUESTION),
        );
    for i in 1..=MAX_ANSWERS {
        let (name, description) = (format!("antwort{i}"), say!("Antwort {i}" | "Answer {i}"));
        command = command.add_option(
            option(CommandOptionType::String, &name, &description)
                .required(i <= 2)
                .max_length(MAX_ANSWER),
        );
    }
    command
        .add_option(
            option(
                CommandOptionType::Integer,
                "stunden",
                "Laufzeit in Stunden (Standard: 24, höchstens 768 = 32 Tage)",
            )
            .required(false)
            .min_int_value(1)
            .max_int_value(MAX_HOURS as u64),
        )
        .add_option(
            option(
                CommandOptionType::Boolean,
                "mehrfach",
                "Mehrere Antworten erlauben (Standard: nein)",
            )
            .required(false),
        )
}

pub async fn command(ctx: &Context, cmd: &CommandInteraction) -> serenity::Result<()> {
    let permissions = cmd.member.as_ref().and_then(|m| m.permissions);
    if !permissions.is_some_and(|p| p.administrator() || p.send_polls()) {
        return reply(
            ctx,
            cmd,
            tr("Du darfst hier keine Umfragen erstellen."),
            true,
        )
        .await;
    }
    let message = match build(&cmd.data.options()) {
        Ok(m) => m,
        Err(text) => return reply(ctx, cmd, text, true).await,
    };
    let response = CreateInteractionResponse::Message(message);
    match cmd.create_response(ctx, response).await {
        Ok(()) => Ok(()),
        Err(e) => {
            let text = say!(
                "Umfrage nicht erstellt. {}" | "Poll not created. {}",
                describe(&e)
            );
            reply(ctx, cmd, text, true).await
        }
    }
}

fn build(options: &[ResolvedOption<'_>]) -> Result<CreateInteractionResponseMessage, &'static str> {
    let names = (1..=MAX_ANSWERS).map(|i| format!("antwort{i}"));
    let answers: Vec<_> = names.map(|name| str_arg(options, &name)).collect();
    let multiple = options
        .iter()
        .any(|o| o.name == "mehrfach" && matches!(o.value, ResolvedValue::Boolean(true)));
    let hours = int_arg(options, "stunden").unwrap_or(24);
    let poll = poll(str_arg(options, "frage"), &answers, hours, multiple)?;
    Ok(CreateInteractionResponseMessage::new().poll(poll))
}

/// Leere Antworten zählen nicht. Die Längen prüft, wer fragt.
pub fn poll(
    question: &str,
    given: &[&str],
    hours: i64,
    multiple: bool,
) -> Result<CreatePoll<Ready>, &'static str> {
    let question = question.trim();
    if question.is_empty() {
        return Err(tr("Bitte eine Frage angeben."));
    }
    let mut answers: Vec<&str> = Vec::new();
    for answer in given.iter().map(|a| a.trim()).filter(|a| !a.is_empty()) {
        let key = answer.to_lowercase();
        if answers.iter().any(|a| a.to_lowercase() == key) {
            return Err(tr("Jede Antwort darf nur einmal vorkommen."));
        }
        answers.push(answer);
    }
    if answers.len() < 2 {
        return Err(tr("Bitte mindestens zwei Antworten angeben."));
    }
    let answers = answers.iter().map(|a| CreatePollAnswer::new().text(*a));
    let hours = hours.clamp(1, MAX_HOURS) as u64;
    let poll = CreatePoll::new()
        .question(question)
        .answers(answers.collect())
        .duration(Duration::from_secs(hours * 3600));
    Ok(match multiple {
        true => poll.allow_multiselect(),
        false => poll,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;

    /// Geht ueber echte Interaktionsdaten, wie Discord sie schickt.
    fn poll(options: Vec<Value>) -> Result<Value, &'static str> {
        let data: serenity::all::CommandData = serde_json::from_value(json!({
            "id": "1", "name": "poll", "type": 1, "options": options
        }))
        .unwrap();
        build(&data.options()).map(|m| serde_json::to_value(m).unwrap()["poll"].clone())
    }

    fn text(name: &str, value: &str) -> Value {
        json!({"name": name, "type": 3, "value": value})
    }

    #[test]
    fn builds_native_poll() {
        let p = poll(vec![
            text("frage", " Pizza? "),
            text("antwort1", "Ja"),
            text("antwort2", " Nein "),
            text("antwort7", "Vielleicht"),
            json!({"name": "stunden", "type": 4, "value": 48}),
            json!({"name": "mehrfach", "type": 5, "value": true}),
        ])
        .unwrap();
        assert_eq!(p["question"]["text"], "Pizza?");
        let answers: Vec<_> = p["answers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["poll_media"]["text"].as_str().unwrap())
            .collect();
        assert_eq!(answers, ["Ja", "Nein", "Vielleicht"]);
        assert_eq!(p["duration"], 48);
        assert_eq!(p["allow_multiselect"], true);
    }

    #[test]
    fn defaults_and_limits() {
        let mut options = vec![
            text("frage", "F"),
            text("antwort1", "a"),
            text("antwort2", "b"),
        ];
        let p = poll(options.clone()).unwrap();
        assert_eq!(p["duration"], 24);
        assert_eq!(p["allow_multiselect"], false);
        options.push(json!({"name": "stunden", "type": 4, "value": 99_999}));
        assert_eq!(poll(options).unwrap()["duration"], 768);
    }

    #[test]
    fn rejects_blank_and_duplicate_input() {
        for (question, a, b) in [(" ", "a", "b"), ("F", "a", "  "), ("F", "Ja", "ja ")] {
            let options = vec![
                text("frage", question),
                text("antwort1", a),
                text("antwort2", b),
            ];
            assert!(poll(options).is_err(), "{question:?} {a:?} {b:?}");
        }
    }
}
