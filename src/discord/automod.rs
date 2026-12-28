//! Filter über Discords eigenes AutoMod. Discord blockiert die Nachrichten selbst, der
//! Bot braucht dafür keinen Zugriff auf Inhalte und die Regeln gelten auch ohne ihn.

use crate::discord::tr;
use std::{collections::BTreeMap, time::Duration};

use serde::{Deserialize, Serialize};
use serenity::all::{
    automod::{Action, EventType, KeywordPresetType, Rule, Trigger},
    ChannelId, CommandInteraction, Context, CreateCommand, EditAutoModRule, GuildId, Http,
    Permissions, ResolvedOption,
};

use super::{
    describe, finish, int_arg,
    kit::{allowed, channel, channel_arg, choices, number, text},
    reply,
    settings::Places,
    setup::lacking,
    shorten, slash, str_arg, sub_args, subcommand,
};

/// So viele Wörter nimmt Discord je Regel an.
const MAX_WORDS: usize = 1000;
const MAX_SITES: usize = 100;
const MAX_TIMEOUT: u32 = 40_320;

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

/// Einstellungen eines Filters, für Befehl und Weboberfläche gleich.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    /// Blockierte Wörter oder erlaubte Seiten, mit Komma getrennt.
    list: String,
    /// Höchstens erlaubte Erwähnungen.
    limit: u8,
    /// Zusätzlich hier melden.
    channel: Option<ChannelId>,
    /// Zusätzlich so viele Minuten stummschalten, 0 = gar nicht.
    timeout: u32,
}

/// Aktive Filter nach ihrer Art.
pub type Form = BTreeMap<String, Filter>;

impl Filter {
    fn from_options(options: &[ResolvedOption<'_>]) -> Self {
        let sites = str_arg(options, "erlaubt");
        let number = |name| int_arg(options, name).unwrap_or(0).max(0);
        Self {
            list: format!("{}{sites}", str_arg(options, "liste")),
            limit: number("anzahl").min(50) as u8,
            channel: channel_arg(options, "kanal").map(|c| c.id),
            timeout: number("timeout") as u32,
        }
    }

    /// Lässt weg, was diese Art nicht kennt. So sind zwei Filter vergleichbar.
    fn clean(self, kind: &str) -> Self {
        let has_list = matches!(kind, "words" | "links");
        Self {
            list: match has_list {
                true => list(&self.list).join(", "),
                false => String::new(),
            },
            limit: match kind {
                "mentions" if self.limit == 0 => 5,
                "mentions" => self.limit.min(50),
                _ => 0,
            },
            // Bei diesen beiden erlaubt Discord keinen Timeout.
            timeout: match kind {
                "spam" | "insults" => 0,
                _ => self.timeout.min(MAX_TIMEOUT),
            },
            channel: self.channel,
        }
    }

    fn read(rule: &Rule, kind: &str) -> Self {
        let mut filter = Self::default();
        match &rule.trigger {
            Trigger::Keyword {
                strings,
                allow_list,
                ..
            } => {
                let sites = allow_list.iter().map(|s| s.trim_matches('*').to_owned());
                filter.list = match kind {
                    "links" => sites.collect::<Vec<_>>().join(", "),
                    _ => strings.join(", "),
                };
            }
            Trigger::MentionSpam {
                mention_total_limit,
            } => filter.limit = *mention_total_limit,
            _ => {}
        }
        for action in &rule.actions {
            match action {
                Action::Alert(channel) => filter.channel = Some(*channel),
                Action::Timeout(time) => filter.timeout = (time.as_secs() / 60) as u32,
                _ => {}
            }
        }
        filter.clean(kind)
    }
}

fn failed(e: &serenity::Error) -> String {
    say!(
        "Ich brauche dafür „Server verwalten“. {}" | "I need \"Manage Server\" for this. {}",
        describe(e)
    )
}

/// Fragt Discord, denn dort stehen die Regeln.
pub async fn form(http: &Http, guild: GuildId) -> Result<Form, String> {
    let rules = guild.automod_rules(http).await.map_err(|e| failed(&e))?;
    let active = KINDS.iter().filter_map(|(_, kind)| {
        let rule = rules.iter().find(|r| r.enabled && is_own(&r.name, kind))?;
        Some(((*kind).to_owned(), Filter::read(rule, kind)))
    });
    Ok(active.collect())
}

fn check(form: Form, places: &Places) -> Result<Form, String> {
    let checked = form.into_iter().map(|(kind, filter)| {
        if !KINDS.iter().any(|(_, k)| *k == kind) {
            return Err(tr("Diesen Filter gibt es nicht.").into());
        }
        places.channel(filter.channel)?;
        let filter = filter.clean(&kind);
        trigger(&kind, &filter)?;
        Ok((kind, filter))
    });
    checked.collect()
}

/// Ändert nur, was anders ist: Discord begrenzt, wie oft Regeln geändert werden.
pub async fn apply(http: &Http, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    let form = check(form, places)?;
    let rules = guild.automod_rules(http).await.map_err(|e| failed(&e))?;
    let is_known = |kind: &str, filter: &Filter| {
        let mut own = rules.iter().filter(|r| r.enabled && is_own(&r.name, kind));
        own.any(|r| Filter::read(r, kind) == *filter)
    };
    if form
        .iter()
        .any(|(kind, f)| f.timeout > 0 && !is_known(kind, f))
    {
        places.may(Permissions::MODERATE_MEMBERS)?;
    }
    for (_, kind) in KINDS {
        let old = rules.iter().find(|r| is_own(&r.name, kind));
        let done = match (form.get(kind), old) {
            (Some(new), Some(old)) if old.enabled && Filter::read(old, kind) == *new => continue,
            (Some(new), old) => put(http, guild, kind, new, old).await?,
            (None, Some(old)) => guild.delete_automod_rule(http, old.id).await,
            (None, None) => continue,
        };
        done.map_err(|e| failed(&e))?;
    }
    Ok(())
}

async fn put(
    http: &Http,
    guild: GuildId,
    kind: &str,
    filter: &Filter,
    old: Option<&Rule>,
) -> Result<serenity::Result<()>, String> {
    let mut actions = vec![Action::BlockMessage {
        custom_message: Some(tr("Diese Nachricht ist auf diesem Server nicht erlaubt.").into()),
    }];
    actions.extend(filter.channel.map(Action::Alert));
    if filter.timeout > 0 {
        let time = Duration::from_secs(u64::from(filter.timeout) * 60);
        actions.push(Action::Timeout(time));
    }
    let rule = EditAutoModRule::new()
        .name(title(kind))
        .event_type(EventType::MessageSend)
        .trigger(trigger(kind, filter)?)
        .actions(actions)
        .enabled(true);
    let done = match old {
        Some(old) => guild.edit_automod_rule(http, old.id, rule).await,
        None => guild.create_automod_rule(http, rule).await,
    };
    Ok(done.map(drop))
}

fn trigger(kind: &str, filter: &Filter) -> Result<Trigger, &'static str> {
    let keyword =
        |strings: Vec<String>, regex_patterns: Vec<String>, allow_list| Trigger::Keyword {
            strings,
            regex_patterns,
            allow_list,
        };
    Ok(match kind {
        "words" => {
            let words = list(&filter.list);
            if words.is_empty() {
                return Err(tr("Gib mindestens ein Wort an."));
            }
            if words.len() > MAX_WORDS {
                return Err(tr("Höchstens 1000 Wörter je Server."));
            }
            if words.iter().any(|w| w.trim_matches('*').trim().is_empty()) {
                return Err(tr("Ein * allein würde alles blockieren."));
            }
            keyword(words, vec![], vec![])
        }
        "invites" => {
            let pattern = r"(?:discord(?:app)?\.com/invite|discord\.gg)/[a-z0-9-]+";
            keyword(vec![], vec![pattern.into()], vec![])
        }
        "links" => {
            let sites = list(&filter.list);
            if sites.len() > MAX_SITES {
                return Err(tr("Höchstens 100 erlaubte Seiten je Server."));
            }
            if sites.iter().any(|s| s.trim_matches('*').trim().is_empty()) {
                return Err(tr("Ein * allein würde alle Links erlauben."));
            }
            let allow = sites.iter().map(|s| format!("*{}*", s.trim_matches('*')));
            let strings = vec!["*http://*".into(), "*https://*".into()];
            keyword(strings, vec![], allow.collect())
        }
        "mentions" => Trigger::MentionSpam {
            mention_total_limit: filter.limit.clamp(1, 50),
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

async fn find(http: &Http, guild: GuildId, kind: &str) -> serenity::Result<Option<Rule>> {
    let rules = guild.automod_rules(http).await?;
    Ok(rules.into_iter().find(|r| is_own(&r.name, kind)))
}

pub async fn command(
    ctx: &Context,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MANAGE_GUILD) {
        return reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await;
    }
    cmd.defer_ephemeral(ctx).await?;
    let (sub, options) = sub_args(cmd.data.options());
    let text = match sub {
        "show" => match guild.automod_rules(ctx).await {
            Ok(rules) => {
                let own = rules.iter().filter(|r| r.enabled);
                let lines: Vec<_> = own.map(|r| format!("• {}", r.name)).collect();
                match lines.is_empty() {
                    true => tr("Kein Filter ist aktiv.").into(),
                    false => shorten(&lines.join("\n"), 2000),
                }
            }
            Err(e) => describe(&e),
        },
        "off" => {
            let kind = str_arg(&options, "filter");
            let removed = async {
                let Some(rule) = find(&ctx.http, guild, kind).await? else {
                    return Ok(tr("Dieser Filter war nicht aktiv."));
                };
                guild.delete_automod_rule(ctx, rule.id).await?;
                Ok(tr("Filter abgeschaltet."))
            };
            removed.await.map_or_else(|e| describe(&e), str::to_owned)
        }
        kind => {
            let filter = Filter::from_options(&options).clean(kind);
            match filter.timeout > 0 && !allowed(cmd, Permissions::MODERATE_MEMBERS) {
                true => lacking(Permissions::MODERATE_MEMBERS),
                false => {
                    let done = set(&ctx.http, guild, kind, &filter).await;
                    done.unwrap_or_else(|e| e)
                }
            }
        }
    };
    finish(ctx, cmd, text).await
}

async fn set(http: &Http, guild: GuildId, kind: &str, filter: &Filter) -> Result<String, String> {
    let old = find(http, guild, kind).await.map_err(|e| failed(&e))?;
    let done = put(http, guild, kind, filter, old.as_ref()).await?;
    done.map_err(|e| failed(&e))?;
    Ok(say!(
        "🛡️ „{}“ ist aktiv. Wer „Server verwalten“ hat, ist ausgenommen."
            | "🛡️ \"{}\" is active. Anyone with \"Manage Server\" is exempt.",
        title(kind)
    ))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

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
        let filter = |list: &str| Filter {
            list: list.into(),
            ..Filter::default()
        };
        assert!(trigger("words", &filter(" , ")).is_err());
        assert!(trigger("words", &filter("a, **")).is_err());
        assert!(trigger("words", &filter(&"a,b,".repeat(501))).is_err());
        assert!(trigger("links", &filter("*")).is_err());
        assert!(trigger("links", &filter("example.org")).is_ok());
    }

    #[test]
    fn rules_from_discord_come_back_as_saved() {
        for (kind, wanted) in [
            (
                "words",
                json!({"list": "a, *b*", "limit": 0, "channel": "1", "timeout": 5}),
            ),
            (
                "links",
                json!({"list": "example.org", "limit": 0, "channel": null, "timeout": 0}),
            ),
            (
                "mentions",
                json!({"list": "", "limit": 7, "channel": null, "timeout": 1}),
            ),
        ] {
            let filter: Filter = serde_json::from_value(wanted.clone()).unwrap();
            let mut actions = vec![];
            actions.extend(filter.channel.map(Action::Alert));
            let time = Duration::from_secs(u64::from(filter.timeout) * 60);
            actions.extend((filter.timeout > 0).then_some(Action::Timeout(time)));
            let mut rule = json!({
                "id": "1", "guild_id": "5", "name": title(kind), "creator_id": "2",
                "event_type": 1, "enabled": true, "exempt_roles": [], "exempt_channels": [],
                "actions": actions,
            });
            let trigger = serde_json::to_value(trigger(kind, &filter).unwrap()).unwrap();
            let rule_fields = rule.as_object_mut().unwrap();
            rule_fields.extend(trigger.as_object().unwrap().clone());
            let rule: Rule = serde_json::from_value(rule).unwrap();
            let read = serde_json::to_value(Filter::read(&rule, kind)).unwrap();
            assert_eq!(read, wanted, "{kind}");
        }
    }

    #[test]
    fn unknown_filters_and_channels_are_refused() {
        let places = Places::for_test();
        let form = |data| check(serde_json::from_value(data).unwrap(), &places);
        assert!(form(json!({"spam": {}, "invites": {"channel": "1"}})).is_ok());
        assert!(form(json!({"alles": {}})).is_err());
        assert!(form(json!({"spam": {"channel": "9"}})).is_err());
        assert!(form(json!({"words": {}})).is_err());
        let cleaned = form(json!({"spam": {"timeout": 5, "list": "x"}})).unwrap();
        assert_eq!(cleaned["spam"], Filter::default());
    }

    #[test]
    fn every_kind_has_a_trigger() {
        for (_, kind) in KINDS.iter().filter(|(_, k)| *k != "words") {
            assert!(trigger(kind, &Filter::default()).is_ok(), "{kind}");
            assert!(title(kind).len() > 10);
        }
    }
}
