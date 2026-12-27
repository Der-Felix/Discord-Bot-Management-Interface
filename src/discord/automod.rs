//! Filter über Discords eigenes AutoMod. Discord blockiert die Nachrichten selbst, der
//! Bot braucht dafür keinen Zugriff auf Inhalte und die Regeln gelten auch ohne ihn.

use std::time::Duration;

use serenity::all::{
    automod::{Action, EventType, KeywordPresetType, Rule, Trigger},
    CommandInteraction, Context, CreateCommand, EditAutoModRule, GuildId, Permissions,
    ResolvedOption,
};

use super::{
    describe, finish, int_arg,
    kit::{allowed, channel, channel_arg, choices, number, text},
    reply, shorten, slash, str_arg, sub_args, subcommand,
};

const KINDS: [(&str, &str); 6] = [
    ("Wörter", "words"),
    ("Einladungen", "invites"),
    ("Links", "links"),
    ("Erwähnungen", "mentions"),
    ("Spam", "spam"),
    ("Beleidigungen", "insults"),
];

pub fn definition() -> CreateCommand {
    let with_actions = |sub: serenity::all::CreateCommandOption| {
        sub.add_sub_option(
            number(
                "timeout",
                "Zusätzlich so viele Minuten stummschalten",
                1,
                40_320,
            )
            .required(false),
        )
        .add_sub_option(channel("Zusätzlich hier melden").required(false))
    };
    slash("automod", "Filtert Nachrichten automatisch")
        .default_member_permissions(Permissions::MANAGE_GUILD)
        .add_option(with_actions(
            subcommand("words", "Blockiert Wörter").add_sub_option(text(
                "liste",
                "Mit Komma getrennt, * steht für beliebige Zeichen, z. B. *kauf jetzt*",
                2000,
            )),
        ))
        .add_option(with_actions(subcommand(
            "invites",
            "Blockiert Einladungen zu anderen Servern",
        )))
        .add_option(with_actions(
            subcommand("links", "Blockiert Links").add_sub_option(
                text("erlaubt", "Erlaubte Seiten, mit Komma getrennt", 1000).required(false),
            ),
        ))
        .add_option(with_actions(
            subcommand("mentions", "Blockiert Nachrichten mit vielen Erwähnungen")
                .add_sub_option(number("anzahl", "Höchstens erlaubte Erwähnungen", 1, 50)),
        ))
        // Bei Spam erlaubt Discord keinen Timeout.
        .add_option(
            subcommand("spam", "Blockiert, was Discord als Spam erkennt")
                .add_sub_option(channel("Zusätzlich hier melden").required(false)),
        )
        .add_option(
            subcommand(
                "insults",
                "Blockiert Beleidigungen nach Discords Wortlisten",
            )
            .add_sub_option(channel("Zusätzlich hier melden").required(false)),
        )
        .add_option(subcommand("show", "Zeigt die aktiven Filter"))
        .add_option(
            subcommand("off", "Schaltet einen Filter ab")
                .add_sub_option(choices(text("filter", "Welcher Filter", 20), &KINDS)),
        )
}

fn title(kind: &str) -> String {
    let label = KINDS.iter().find(|(_, k)| *k == kind).map_or(kind, |k| k.0);
    format!("Bot-Filter: {label}")
}

/// Bis 0.1 hießen die Regeln „Botdeck: …“. Sie bleiben auf den Servern gültig.
fn is_own(name: &str, kind: &str) -> bool {
    let title = title(kind);
    name == title || name.strip_prefix("Botdeck") == title.strip_prefix("Bot-Filter")
}

fn list(text: &str) -> Vec<String> {
    let mut all: Vec<String> = text
        .split(',')
        .map(|w| shorten(w.trim(), 60))
        .filter(|w| !w.is_empty())
        .collect();
    all.dedup();
    all
}

fn trigger(kind: &str, options: &[ResolvedOption<'_>]) -> Result<Trigger, &'static str> {
    let keyword =
        |strings: Vec<String>, regex_patterns: Vec<String>, allow_list| Trigger::Keyword {
            strings,
            regex_patterns,
            allow_list,
        };
    Ok(match kind {
        "words" => {
            let words = list(str_arg(options, "liste"));
            if words.is_empty() {
                return Err("Gib mindestens ein Wort an.");
            }
            if words.iter().any(|w| w.trim_matches('*').trim().is_empty()) {
                return Err("Ein * allein würde alles blockieren.");
            }
            keyword(words, vec![], vec![])
        }
        "invites" => {
            let pattern = r"(?:discord(?:app)?\.com/invite|discord\.gg)/[a-z0-9-]+";
            keyword(vec![], vec![pattern.into()], vec![])
        }
        "links" => {
            let sites = list(str_arg(options, "erlaubt"));
            let allow = sites.iter().map(|s| format!("*{}*", s.trim_matches('*')));
            let strings = vec!["*http://*".into(), "*https://*".into()];
            keyword(strings, vec![], allow.collect())
        }
        "mentions" => Trigger::MentionSpam {
            mention_total_limit: int_arg(options, "anzahl").unwrap_or(5).clamp(1, 50) as u8,
        },
        "spam" => Trigger::Spam,
        _ => Trigger::KeywordPreset {
            presets: vec![
                KeywordPresetType::Profanity,
                KeywordPresetType::SexualContent,
                KeywordPresetType::Slurs,
            ],
            allow_list: vec![],
        },
    })
}

async fn find(ctx: &Context, guild: GuildId, kind: &str) -> serenity::Result<Option<Rule>> {
    let rules = guild.automod_rules(ctx).await?;
    Ok(rules.into_iter().find(|r| is_own(&r.name, kind)))
}

pub async fn command(
    ctx: &Context,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, "Dafür brauchst du „Server verwalten“.", true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let (sub, options) = sub_args(cmd.data.options());
    let text = match sub {
        "show" => match guild.automod_rules(ctx).await {
            Ok(rules) => {
                let own = rules.iter().filter(|r| r.enabled);
                let lines: Vec<_> = own.map(|r| format!("• {}", r.name)).collect();
                match lines.is_empty() {
                    true => "Kein Filter ist aktiv.".into(),
                    false => shorten(&lines.join("\n"), 2000),
                }
            }
            Err(e) => describe(&e),
        },
        "off" => {
            let kind = str_arg(&options, "filter");
            let removed = async {
                let Some(rule) = find(ctx, guild, kind).await? else {
                    return Ok("Dieser Filter war nicht aktiv.");
                };
                guild.delete_automod_rule(ctx, rule.id).await?;
                Ok("Filter abgeschaltet.")
            };
            removed.await.map_or_else(|e| describe(&e), str::to_owned)
        }
        kind => set(ctx, guild, kind, &options).await.unwrap_or_else(|e| e),
    };
    finish(ctx, cmd, text).await
}

async fn set(
    ctx: &Context,
    guild: GuildId,
    kind: &str,
    options: &[ResolvedOption<'_>],
) -> Result<String, String> {
    let mut actions = vec![Action::BlockMessage {
        custom_message: Some("Diese Nachricht ist auf diesem Server nicht erlaubt.".into()),
    }];
    if let Some(channel) = channel_arg(options, "kanal") {
        actions.push(Action::Alert(channel.id));
    }
    if let Some(minutes) = int_arg(options, "timeout") {
        let time = Duration::from_secs(minutes.clamp(1, 40_320) as u64 * 60);
        actions.push(Action::Timeout(time));
    }
    let rule = EditAutoModRule::new()
        .name(title(kind))
        .event_type(EventType::MessageSend)
        .trigger(trigger(kind, options)?)
        .actions(actions)
        .enabled(true);
    let done = match find(ctx, guild, kind).await {
        Ok(Some(old)) => guild.edit_automod_rule(ctx, old.id, rule).await,
        Ok(None) => guild.create_automod_rule(ctx, rule).await,
        Err(e) => Err(e),
    };
    done.map_err(|e| format!("Ich brauche dafür „Server verwalten“. {}", describe(&e)))?;
    Ok(format!(
        "🛡️ „{}“ ist aktiv. Wer „Server verwalten“ hat, ist ausgenommen.",
        title(kind)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_from_older_versions_are_still_found() {
        for (label, kind) in KINDS {
            assert!(is_own(&format!("Bot-Filter: {label}"), kind));
            assert!(is_own(&format!("Botdeck: {label}"), kind));
            assert!(!is_own(&format!("Eigene: {label}"), kind));
        }
    }

    #[test]
    fn word_lists_are_cleaned() {
        assert_eq!(list(" a, b ,,*c* "), ["a", "b", "*c*"]);
        assert!(trigger("words", &[]).is_err());
    }

    #[test]
    fn every_kind_has_a_trigger() {
        for (_, kind) in KINDS.iter().filter(|(_, k)| *k != "words") {
            assert!(trigger(kind, &[]).is_ok(), "{kind}");
            assert!(title(kind).len() > 10);
        }
    }
}
