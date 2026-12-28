//! `/manage`: alles, was nur das Team einstellt.
//!
//! Discord blendet nur ganze Befehle aus, keine Unterbefehle. Deshalb stehen die
//! Einstellungen gemischter Befehle hier: aus `/shop add` wird `/manage shop add`.

use serenity::all::{
    CommandDataOptionValue, CommandInteraction, CommandOptionType, CreateCommand,
    CreateCommandOption, Permissions,
};

use super::{ai, bump, community, confess, economy, music, rooms, slash, tickets};
use crate::manager::Bot;

type Groups = fn() -> Vec<CreateCommandOption>;

const GROUPS: [(&str, Groups); 8] = [
    ("music", music::manage),
    ("voice", rooms::manage),
    ("community", community::manage),
    ("tickets", tickets::manage),
    ("economy", economy::manage),
    ("ai", ai::manage),
    ("confess", confess::manage),
    ("bump", bump::manage),
];

/// Gruppe mit dem Namen des Befehls, zu dem ihre Unterbefehle gehören.
pub fn group(name: &str, description: &str) -> CreateCommandOption {
    CreateCommandOption::new(CommandOptionType::SubCommandGroup, name, description)
}

/// Fehlt, wenn kein aktives Modul etwas beiträgt.
pub fn definition(bot: &Bot) -> Option<CreateCommand> {
    let active = GROUPS.iter().filter(|(module, _)| bot.has(module));
    let groups: Vec<_> = active.flat_map(|(_, groups)| groups()).collect();
    let command = slash("manage", "Einstellungen für das Team")
        .default_member_permissions(Permissions::MANAGE_GUILD);
    (!groups.is_empty()).then(|| command.set_options(groups))
}

/// Macht aus `/manage shop add` wieder `/shop add`. Die Module prüfen die Rechte selbst.
pub fn unwrap(cmd: &CommandInteraction) -> Option<CommandInteraction> {
    let group = cmd
        .data
        .options
        .first()
        .filter(|_| cmd.data.name == "manage")?;
    let CommandDataOptionValue::SubCommandGroup(inner) = &group.value else {
        return None;
    };
    let mut cmd = cmd.clone();
    cmd.data.name = group.name.clone();
    cmd.data.options = inner.clone();
    Some(cmd)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        discord::{module_of, str_arg, sub_args},
        manager::MODULES,
    };

    #[test]
    fn groups_belong_to_their_module() {
        assert!(definition(&Bot::for_test(&["rules"])).is_none());
        for module in MODULES {
            let Some(command) = definition(&Bot::for_test(&[module])) else {
                continue;
            };
            let command = serde_json::to_value(command).unwrap();
            for group in command["options"].as_array().unwrap() {
                assert_eq!(group["type"], 2);
                assert_eq!(module_of(group["name"].as_str().unwrap()), Some(module));
                assert!(!group["options"].as_array().unwrap().is_empty());
            }
        }
    }

    #[test]
    fn managed_commands_reach_their_module() {
        let call = |name: &str, options: serde_json::Value| -> CommandInteraction {
            serde_json::from_value(json!({
                "id": "1", "application_id": "2", "type": 2, "token": "t", "version": 1,
                "guild_id": "3", "channel_id": "4", "locale": "de", "entitlements": [],
                "authorizing_integration_owners": {}, "attachment_size_limit": 1,
                "app_permissions": "0",
                "user": {"id": "5", "username": "u", "discriminator": "0", "avatar": null},
                "data": {"id": "6", "name": name, "type": 1, "options": options}
            }))
            .unwrap()
        };
        let sub = json!([{"name": "add", "type": 1, "options":
            [{"name": "name", "type": 3, "value": "Kuchen"}]}]);
        let group = json!([{"name": "shop", "type": 2, "options": sub}]);
        let inner = unwrap(&call("manage", group)).unwrap();
        assert_eq!(inner.data.name, "shop");
        let (sub_name, options) = sub_args(inner.data.options());
        assert_eq!((sub_name, str_arg(&options, "name")), ("add", "Kuchen"));
        assert!(unwrap(&call("shop", sub.clone())).is_none());
        assert!(unwrap(&call("manage", sub)).is_none());
    }
}
