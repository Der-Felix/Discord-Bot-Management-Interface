//! Wer auf einem Server was mit der Musik darf.

use serde::{Deserialize, Serialize};
use serenity::all::{Permissions, RoleId, UserId};

use super::{Request, NOT_DJ};
use crate::{discord::tr, manager::lock};

pub(super) const MAX_DJS: usize = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Who {
    Everyone,
    /// Ohne DJ-Rolle sind das alle.
    #[default]
    Dj,
    /// Nur die Serververwaltung.
    Team,
}

/// Die Aufgaben, die sich einzeln vergeben lassen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Task {
    /// Titel und ganze Listen einreihen.
    Add,
    /// Sofort überspringen. Alle anderen stimmen ab.
    Skip,
    /// Pause, Weiter und Spulen.
    Steer,
    /// Mischen, Entfernen, Wiederholen und Autoplay.
    Queue,
    Stop,
    /// Lautstärke, Bass, Höhen und Effekte.
    Sound,
    /// Playlists für den ganzen Server speichern.
    Lists,
    Soundboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Rights {
    pub add: Who,
    pub skip: Who,
    pub steer: Who,
    pub queue: Who,
    pub stop: Who,
    pub sound: Who,
    pub lists: Who,
    pub soundboard: Who,
}

impl Default for Rights {
    fn default() -> Self {
        Self {
            add: Who::Everyone,
            skip: Who::Dj,
            steer: Who::Dj,
            queue: Who::Dj,
            stop: Who::Dj,
            sound: Who::Dj,
            lists: Who::Everyone,
            soundboard: Who::Everyone,
        }
    }
}

impl Rights {
    fn of(&self, task: Task) -> Who {
        match task {
            Task::Add => self.add,
            Task::Skip => self.skip,
            Task::Steer => self.steer,
            Task::Queue => self.queue,
            Task::Stop => self.stop,
            Task::Sound => self.sound,
            Task::Lists => self.lists,
            Task::Soundboard => self.soundboard,
        }
    }
}

/// Was jemand auf dem Server ist.
#[derive(Clone, Copy, Default)]
struct Rank {
    team: bool,
    dj: bool,
    /// Hört allein zu und stört mit der Steuerung niemanden.
    alone: bool,
}

/// `Err`: der Grund für das Mitglied.
fn check(rights: &Rights, task: Task, rank: Rank) -> Result<(), &'static str> {
    let controls = !matches!(task, Task::Add | Task::Lists | Task::Soundboard);
    let need = rights.of(task);
    let fine = match need {
        Who::Everyone => true,
        Who::Dj => rank.team || rank.dj || (controls && rank.alone),
        Who::Team => rank.team,
    };
    match need {
        _ if fine => Ok(()),
        Who::Team => Err(tr("Das darf hier nur die Serververwaltung.")),
        _ if controls => Err(tr(NOT_DJ)),
        _ => Err(tr("Das darf nur die DJ-Rolle.")),
    }
}

/// Die Aufgabe hinter einem Befehl. `None`: Das dürfen immer alle.
pub(super) fn task(name: &str) -> Option<Task> {
    Some(match name {
        "play" => Task::Add,
        "pause" | "resume" | "seek" => Task::Steer,
        "loop" | "shuffle" | "remove" => Task::Queue,
        "stop" => Task::Stop,
        _ => return None,
    })
}

impl Request<'_> {
    /// `listeners`: wer gerade im Kanal des Mitglieds ist.
    pub(super) fn check(&self, task: Task, listeners: &[UserId]) -> Result<(), &'static str> {
        let player = self.player();
        let settings = lock(&player.settings);
        let roles = self.member.map_or(&[][..], |m| &m.roles[..]);
        let rank = Rank {
            team: self.may(Permissions::MANAGE_GUILD),
            dj: is_dj(&settings.djs, roles),
            alone: listeners == [self.user],
        };
        check(&settings.rights, task, rank)
    }
}

fn is_dj(djs: &[RoleId], own: &[RoleId]) -> bool {
    djs.is_empty() || own.iter().any(|role| djs.contains(role))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Task; 8] = [
        Task::Add,
        Task::Skip,
        Task::Steer,
        Task::Queue,
        Task::Stop,
        Task::Sound,
        Task::Lists,
        Task::Soundboard,
    ];

    fn may(rights: &Rights, rank: Rank) -> Vec<Task> {
        let mut all = ALL.to_vec();
        all.retain(|task| check(rights, *task, rank).is_ok());
        all
    }

    #[test]
    fn everybody_may_look_add_and_vote() {
        for name in ["queue", "nowplaying", "skip"] {
            assert_eq!(task(name), None, "{name}");
        }
        assert_eq!(task("play"), Some(Task::Add));
        assert_eq!(task("stop"), Some(Task::Stop));
        assert_eq!(task("remove"), Some(Task::Queue));
        let open = [Task::Add, Task::Lists, Task::Soundboard];
        assert_eq!(may(&Rights::default(), Rank::default()), open);
    }

    #[test]
    fn djs_managers_and_lonely_listeners_control_the_music() {
        let rights = Rights::default();
        let dj = Rank {
            dj: true,
            ..Rank::default()
        };
        let team = Rank {
            team: true,
            ..Rank::default()
        };
        let alone = Rank {
            alone: true,
            ..Rank::default()
        };
        for rank in [dj, team, alone] {
            assert_eq!(may(&rights, rank), ALL);
        }
        // Allein im Kanal bleibt trotzdem zu, was nur der Verwaltung gehört.
        let strict = Rights {
            stop: Who::Team,
            add: Who::Dj,
            ..rights
        };
        assert!(check(&strict, Task::Stop, dj).is_err());
        assert!(check(&strict, Task::Stop, alone).is_err());
        assert!(check(&strict, Task::Stop, team).is_ok());
        // Wer allein ist, darf steuern, aber nichts einreihen, was DJs vorbehalten ist.
        assert!(check(&strict, Task::Add, alone).is_err());
        assert!(check(&strict, Task::Add, dj).is_ok());
    }

    #[test]
    fn one_of_several_roles_is_enough() {
        let role = RoleId::new;
        assert!(is_dj(&[], &[]));
        assert!(is_dj(&[role(1), role(2)], &[role(5), role(2)]));
        assert!(!is_dj(&[role(1), role(2)], &[role(5)]));
    }

    #[test]
    fn unknown_rights_are_refused_and_missing_ones_keep_the_default() {
        let read = |text: &str| serde_json::from_str::<Rights>(text);
        let own = read(r#"{"stop":"team"}"#).unwrap();
        assert_eq!((own.stop, own.add), (Who::Team, Who::Everyone));
        assert!(read(r#"{"stop":"alle"}"#).is_err());
        assert!(read(r#"{"leave":"team"}"#).is_err());
    }
}
