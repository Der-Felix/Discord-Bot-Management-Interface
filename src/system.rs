//! Wie ausgelastet der Server ist: Prozessor, Arbeitsspeicher, Festplatte und was davon
//! dieses Programm braucht.
//!
//! Ein eigener Faden misst alle paar Sekunden und merkt sich die letzten Minuten. Wer das
//! Dashboard oeffnet, liest nur, was schon da ist.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use serde::Serialize;

use crate::manager::lock;

/// So oft wird gemessen.
const EVERY: Duration = Duration::from_secs(5);
/// 30 Minuten.
const KEPT: usize = 360;
/// Der Platz auf der Festplatte aendert sich langsam.
const DISK: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Space {
    pub used: u64,
    pub total: u64,
}

/// Was dieses Programm selbst braucht. Arbeiter zaehlen nicht mit.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Own {
    /// Prozent des ganzen Prozessors.
    pub cpu: Option<f32>,
    pub memory: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Load {
    /// Prozent ueber alle Kerne.
    pub cpu: Option<f32>,
    cores: usize,
    pub memory: Option<Space>,
    /// Das Laufwerk mit der Datenbank.
    pub disk: Option<Space>,
    pub program: Own,
    /// Sekunden, seit das Geraet laeuft.
    pub up: Option<u64>,
    /// Sekunden, seit das Programm laeuft.
    pub running: u64,
    history: History,
}

/// Prozentwerte, der neueste zuletzt.
#[derive(Clone, Debug, Default, Serialize)]
struct History {
    /// Sekunden zwischen zwei Werten.
    every: u64,
    cpu: VecDeque<f32>,
    memory: VecDeque<f32>,
}

/// Zaehler, deren Zuwachs die Auslastung ergibt.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ticks {
    busy: u64,
    total: u64,
}

/// Misst, was seit dem letzten Mal zusammenkam.
pub struct Meter {
    ticks: Option<Ticks>,
    own: Option<(Duration, u64)>,
    at: Instant,
    cores: usize,
}

pub struct Reading {
    /// Prozent ueber alle Kerne.
    pub cpu: Option<f32>,
    pub memory: Option<Space>,
    pub program: Own,
}

impl Default for Meter {
    fn default() -> Self {
        Self::new()
    }
}

impl Meter {
    pub fn new() -> Self {
        Self {
            ticks: os::ticks(),
            own: os::own(),
            at: Instant::now(),
            cores: std::thread::available_parallelism().map_or(1, usize::from),
        }
    }

    pub fn read(&mut self) -> Reading {
        let (ticks, own, now) = (os::ticks(), os::own(), Instant::now());
        let passed = now.duration_since(self.at).as_secs_f32() * self.cores as f32;
        let program = Own {
            cpu: self.own.zip(own).map(|(old, new)| {
                let worked = new.0.saturating_sub(old.0).as_secs_f32();
                percent(worked / passed.max(0.001))
            }),
            memory: own.map(|(_, memory)| memory),
        };
        let cpu = self.ticks.zip(ticks).and_then(|(old, new)| share(old, new));
        (self.ticks, self.own, self.at) = (ticks, own, now);
        Reading {
            cpu,
            memory: os::memory(),
            program,
        }
    }
}

static LOAD: OnceLock<Mutex<Load>> = OnceLock::new();

/// Beginnt zu messen. `file` liegt auf dem Laufwerk, um das es geht.
pub fn start(file: PathBuf) {
    if LOAD.set(Mutex::default()).is_err() {
        return;
    }
    let folder = match file.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder.to_owned(),
        _ => PathBuf::from("."),
    };
    // Eine haengende Festplatte haelt so nur diesen Faden auf, nie die Bots.
    let thread = std::thread::Builder::new().name("auslastung".into());
    if let Err(e) = thread.spawn(move || watch(&folder)) {
        tracing::warn!("Die Auslastung lässt sich nicht messen: {e}");
    }
}

/// `None`: Es misst niemand.
pub fn load() -> Option<Load> {
    LOAD.get().map(|load| lock(load).clone())
}

/// Ob ein Einbrecher ueber dieses Programm gleich den ganzen Server haette.
pub fn is_root() -> bool {
    #[cfg(unix)]
    // SAFETY: Der Aufruf hat keine Voraussetzungen und kann nicht scheitern.
    return unsafe { libc::geteuid() } == 0;
    #[cfg(not(unix))]
    false
}

fn watch(folder: &Path) {
    let Some(load) = LOAD.get() else { return };
    let began = Instant::now();
    let mut meter = Meter::new();
    let mut disk = os::disk(folder);
    // Der erste Wert soll nicht auf sich warten lassen.
    let mut wait = Duration::from_secs(1);
    let mut round = 0;
    loop {
        std::thread::sleep(wait);
        wait = EVERY;
        round = (round + 1) % DISK;
        if round == 0 {
            disk = os::disk(folder);
        }
        let Reading {
            cpu,
            memory,
            program,
        } = meter.read();
        let mut load = lock(load);
        keep(&mut load.history.cpu, cpu);
        keep(
            &mut load.history.memory,
            memory.map(|m| percent(m.used as f32 / m.total.max(1) as f32)),
        );
        load.history.every = EVERY.as_secs();
        *load = Load {
            cpu,
            cores: meter.cores,
            memory,
            disk,
            program,
            up: os::up(),
            running: began.elapsed().as_secs(),
            history: std::mem::take(&mut load.history),
        };
    }
}

fn keep(all: &mut VecDeque<f32>, value: Option<f32>) {
    if let Some(value) = value {
        if all.len() >= KEPT {
            all.pop_front();
        }
        all.push_back(value);
    }
}

/// Eine Stelle nach dem Komma reicht.
fn percent(share: f32) -> f32 {
    (share.clamp(0.0, 1.0) * 1000.0).round() / 10.0
}

fn share(old: Ticks, new: Ticks) -> Option<f32> {
    let total = new.total.checked_sub(old.total).filter(|t| *t > 0)?;
    let busy = new.busy.saturating_sub(old.busy);
    Some(percent(busy as f32 / total as f32))
}

/// Die erste Zeile von `/proc/stat`. Warten auf die Festplatte zaehlt nicht als Arbeit.
#[cfg(any(target_os = "linux", test))]
fn parse_stat(text: &str) -> Option<Ticks> {
    let line = text.lines().next()?.strip_prefix("cpu ")?;
    let all: Vec<u64> = line
        .split_whitespace()
        .map_while(|n| n.parse().ok())
        .collect();
    // user nice system idle iowait irq softirq steal. Zeit fuer Gaeste steckt schon in user.
    let all = all.get(..all.len().min(8)).filter(|all| all.len() >= 4)?;
    let total = all.iter().sum();
    let idle = all[3] + all.get(4).copied().unwrap_or(0);
    Some(Ticks {
        busy: u64::saturating_sub(total, idle),
        total,
    })
}

#[cfg(any(target_os = "linux", test))]
fn parse_memory(text: &str) -> Option<Space> {
    let find = |name: &str| -> Option<u64> {
        let line = text.lines().find_map(|line| line.strip_prefix(name))?;
        let number = line.trim_start_matches(':').split_whitespace().next()?;
        Some(number.parse::<u64>().ok()? * 1024)
    };
    let total = find("MemTotal")?;
    let used = total.saturating_sub(find("MemAvailable")?);
    Some(Space { used, total })
}

#[cfg(windows)]
mod os {
    use std::{
        mem::size_of, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut, time::Duration,
    };

    use windows_sys::Win32::{
        Foundation::FILETIME,
        Storage::FileSystem::GetDiskFreeSpaceExW,
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes},
        },
    };

    use super::{Space, Ticks};

    /// In Schritten von 100 Nanosekunden.
    fn number(time: FILETIME) -> u64 {
        u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
    }

    pub fn ticks() -> Option<Ticks> {
        let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
        // SAFETY: Alle drei Zeiger zeigen auf eigene Werte passender Groesse.
        let done = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        // Der Leerlauf steckt schon im Kern.
        let total = number(kernel) + number(user);
        (done != 0).then(|| Ticks {
            busy: total.saturating_sub(number(idle)),
            total,
        })
    }

    pub fn memory() -> Option<Space> {
        let mut found = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: `dwLength` nennt die Groesse, wie Windows sie erwartet.
        let done = unsafe { GlobalMemoryStatusEx(&mut found) };
        (done != 0).then(|| Space {
            used: found.ullTotalPhys.saturating_sub(found.ullAvailPhys),
            total: found.ullTotalPhys,
        })
    }

    pub fn disk(folder: &Path) -> Option<Space> {
        let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        let (mut total, mut free) = (0, 0);
        // SAFETY: `name` endet mit 0, die Zeiger zeigen auf eigene Zahlen, einer darf fehlen.
        let done = unsafe { GetDiskFreeSpaceExW(name.as_ptr(), null_mut(), &mut total, &mut free) };
        (done != 0).then(|| Space {
            used: total.saturating_sub(free),
            total,
        })
    }

    pub fn own() -> Option<(Duration, u64)> {
        let [mut created, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mut memory = PROCESS_MEMORY_COUNTERS {
            cb: size,
            ..Default::default()
        };
        // SAFETY: Das Handle des eigenen Prozesses gilt immer, alle Zeiger zeigen auf eigene
        // Werte, und `cb` nennt deren Groesse.
        let done = unsafe {
            let own = GetCurrentProcess();
            GetProcessTimes(own, &mut created, &mut ended, &mut kernel, &mut user) != 0
                && K32GetProcessMemoryInfo(own, &mut memory, size) != 0
        };
        let worked = Duration::from_nanos((number(kernel) + number(user)) * 100);
        done.then_some((worked, memory.WorkingSetSize as u64))
    }

    pub fn up() -> Option<u64> {
        // SAFETY: Ohne Bedingungen.
        Some(unsafe { GetTickCount64() } / 1000)
    }
}

#[cfg(unix)]
fn space(folder: &Path) -> Option<Space> {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut found = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: `name` endet mit 0, `found` ist gross genug und mit Nullen ein gueltiger Wert.
    let found = unsafe {
        if libc::statvfs(name.as_ptr(), found.as_mut_ptr()) != 0 {
            return None;
        }
        found.assume_init()
    };
    // Die Groesse der Felder haengt vom System ab.
    #[allow(clippy::unnecessary_cast)]
    let (size, blocks, free) = (
        found.f_frsize as u64,
        found.f_blocks as u64,
        found.f_bfree as u64,
    );
    Some(Space {
        used: blocks.saturating_sub(free).saturating_mul(size),
        total: blocks.saturating_mul(size),
    })
}

#[cfg(target_os = "linux")]
mod os {
    use std::{fs::read_to_string, path::Path, time::Duration};

    use super::{parse_memory, parse_stat, Space, Ticks};

    pub fn ticks() -> Option<Ticks> {
        parse_stat(&read_to_string("/proc/stat").ok()?)
    }

    pub fn memory() -> Option<Space> {
        parse_memory(&read_to_string("/proc/meminfo").ok()?)
    }

    pub fn disk(folder: &Path) -> Option<Space> {
        super::space(folder)
    }

    pub fn own() -> Option<(Duration, u64)> {
        // SAFETY: `sysconf` liest nur feste Werte des Systems.
        let (second, page) = unsafe {
            (
                libc::sysconf(libc::_SC_CLK_TCK),
                libc::sysconf(libc::_SC_PAGESIZE),
            )
        };
        let (second, page) = (u64::try_from(second).ok()?, u64::try_from(page).ok()?);
        let stat = read_to_string("/proc/self/stat").ok()?;
        // Der Name in Klammern darf selbst Leerzeichen enthalten.
        let mut rest = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
        let user: u64 = rest.next()?.parse().ok()?;
        let system: u64 = rest.next()?.parse().ok()?;
        let worked = Duration::from_millis((user + system) * 1000 / second.max(1));
        let memory = read_to_string("/proc/self/statm").ok()?;
        let memory: u64 = memory.split_whitespace().nth(1)?.parse().ok()?;
        Some((worked, memory * page))
    }

    pub fn up() -> Option<u64> {
        let text = read_to_string("/proc/uptime").ok()?;
        text.split('.').next()?.trim().parse().ok()
    }
}

#[cfg(target_os = "macos")]
mod os {
    use std::{mem::size_of, path::Path, time::Duration};

    use super::{Space, Ticks};

    /// Fragt den Kern nach einer Struktur aus lauter Zahlen.
    fn ask<T>(flavor: i32) -> Option<T> {
        let mut found = std::mem::MaybeUninit::<T>::zeroed();
        let mut count = (size_of::<T>() / size_of::<libc::integer_t>()) as u32;
        // SAFETY: `count` nennt die Groesse von `found`, mehr schreibt der Kern nicht. Mit
        // Nullen ist jede dieser Strukturen gueltig.
        #[allow(deprecated)]
        unsafe {
            let done = libc::host_statistics64(
                libc::mach_host_self(),
                flavor,
                found.as_mut_ptr().cast(),
                &mut count,
            );
            (done == 0).then(|| found.assume_init())
        }
    }

    pub fn ticks() -> Option<Ticks> {
        let found: libc::host_cpu_load_info = ask(libc::HOST_CPU_LOAD_INFO)?;
        let all = found.cpu_ticks.map(u64::from);
        let total = all.iter().sum();
        Some(Ticks {
            busy: u64::saturating_sub(total, all[libc::CPU_STATE_IDLE as usize]),
            total,
        })
    }

    pub fn memory() -> Option<Space> {
        let mut total = 0u64;
        let mut size = size_of::<u64>();
        // SAFETY: Der Name endet mit 0, `size` nennt die Groesse von `total`.
        let (done, page) = unsafe {
            let done = libc::sysctlbyname(
                c"hw.memsize".as_ptr(),
                (&raw mut total).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            );
            (done, libc::sysconf(libc::_SC_PAGESIZE))
        };
        let found: libc::vm_statistics64 = ask(libc::HOST_VM_INFO64)?;
        let free = u64::from(found.free_count) + u64::from(found.inactive_count);
        let free = free * u64::try_from(page).ok()?;
        (done == 0).then(|| Space {
            used: total.saturating_sub(free),
            total,
        })
    }

    pub fn disk(folder: &Path) -> Option<Space> {
        super::space(folder)
    }

    pub fn own() -> Option<(Duration, u64)> {
        let mut found = std::mem::MaybeUninit::<libc::rusage>::zeroed();
        let mut task = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
        let size = size_of::<libc::proc_taskinfo>() as i32;
        // SAFETY: Beide Zeiger zeigen auf eigene Werte, `size` nennt die Groesse des zweiten.
        let (found, task) = unsafe {
            let own = std::process::id() as i32;
            let kind = libc::PROC_PIDTASKINFO;
            if libc::getrusage(libc::RUSAGE_SELF, found.as_mut_ptr()) != 0
                || libc::proc_pidinfo(own, kind, 0, task.as_mut_ptr().cast(), size) != size
            {
                return None;
            }
            (found.assume_init(), task.assume_init())
        };
        let time = |t: libc::timeval| {
            Duration::from_secs(t.tv_sec.max(0) as u64)
                + Duration::from_micros(t.tv_usec.max(0) as u64)
        };
        let worked = time(found.ru_utime) + time(found.ru_stime);
        Some((worked, task.pti_resident_size))
    }

    pub fn up() -> Option<u64> {
        let mut began = std::mem::MaybeUninit::<libc::timeval>::zeroed();
        let mut size = size_of::<libc::timeval>();
        // SAFETY: Der Name endet mit 0, `size` nennt die Groesse von `began`. Mit Nullen ist
        // der Wert gueltig.
        let began = unsafe {
            let done = libc::sysctlbyname(
                c"kern.boottime".as_ptr(),
                began.as_mut_ptr().cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            );
            (done == 0).then(|| began.assume_init())
        }?;
        let began = u64::try_from(began.tv_sec).ok().filter(|at| *at > 0)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        Some(now.as_secs().saturating_sub(began))
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod os {
    use std::{path::Path, time::Duration};

    use super::{Space, Ticks};

    pub fn ticks() -> Option<Ticks> {
        None
    }

    pub fn memory() -> Option<Space> {
        None
    }

    #[cfg(unix)]
    pub fn disk(folder: &Path) -> Option<Space> {
        super::space(folder)
    }

    #[cfg(not(unix))]
    pub fn disk(_: &Path) -> Option<Space> {
        None
    }

    pub fn own() -> Option<(Duration, u64)> {
        None
    }

    pub fn up() -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_counters_are_read() {
        let old = parse_stat("cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3").unwrap();
        assert_eq!(
            old,
            Ticks {
                busy: 150,
                total: 1000
            }
        );
        let new = parse_stat("cpu  150 0 50 850 50 0 0 0 7 7").unwrap();
        assert_eq!(share(old, new), Some(50.0));
        assert_eq!(share(new, new), None, "ohne Zeit keine Auslastung");
        assert_eq!(parse_stat("intr 5"), None);
        let text = "MemTotal:       1000 kB\nMemFree:  10 kB\nMemAvailable:    400 kB\n";
        let wanted = Space {
            used: 600 * 1024,
            total: 1000 * 1024,
        };
        assert_eq!(parse_memory(text), Some(wanted));
        assert_eq!(parse_memory("MemTotal: x"), None);
    }

    /// Auf dem Geraet, auf dem die Tests laufen.
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn this_machine_has_plausible_values() {
        let old = os::ticks().unwrap();
        let began = os::own().unwrap();
        let mut sum = 0u64;
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(300) {
            sum = std::hint::black_box(sum.wrapping_add(1));
        }
        let used = share(old, os::ticks().unwrap()).unwrap();
        assert!((0.0..=100.0).contains(&used), "{used}");
        let (worked, memory) = os::own().unwrap();
        assert!(worked > began.0, "der Test hat gerechnet");
        assert!(memory > 1 << 20, "{memory}");
        let up = os::up().unwrap();
        assert!((1..20 * 365 * 86_400).contains(&up), "{up}");
        for space in [os::memory().unwrap(), os::disk(Path::new(".")).unwrap()] {
            assert!(
                space.used <= space.total && space.total > 1 << 28,
                "{space:?}"
            );
        }
    }
}
