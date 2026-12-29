//! Cuánto gasta Mirai Shin (fase 4.7), con aviso `stats`.
//!
//! Medir también gasta: solo se hace mientras alguien está mirando (`stats.watch`). Sin nadie,
//! el hilo duerme sin despertarse y no queda nada abierto. Las cuentas están en
//! `miraishin_core::usage`.

use miraishin_core::usage::{between, Reading, Usage};
use miraishin_ipc::{events, DesktopUsage, Event, StatsInfo, UsageInfo};
use serde_json::json;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

/// Una lectura de todo lo que se muestra.
#[derive(Debug, Clone, Default)]
pub struct Sample {
    pub service: Reading,
    /// Lo mismo del programa del escritorio que dibuja el video, o el código de por qué no se
    /// puede. `None` donde lo dibuja el daemon.
    pub desktop: Option<Result<Reading, &'static str>>,
}

/// De dónde salen las lecturas. Se crea al empezar a mirar y se suelta al dejar de hacerlo.
pub trait Probe {
    fn read(&mut self) -> Sample;
}

pub type ProbeFactory = Box<dyn Fn() -> Box<dyn Probe> + Send>;

/// Cada cuánto se avisa. La primera vez, antes: hay alguien esperando la cifra.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    pub first: Duration,
    pub next: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            first: Duration::from_secs(1),
            next: Duration::from_secs(2),
        }
    }
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    watching: usize,
    closed: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn change(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.lock());
        self.wake.notify_all();
    }
}

pub struct Stats(Arc<Shared>);

/// Alguien mirando; al soltarlo, deja de mirar.
pub struct Watch(Weak<Shared>);

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(s) = self.0.upgrade() {
            s.change(|s| s.watching -= 1);
        }
    }
}

impl Drop for Stats {
    fn drop(&mut self) {
        self.0.change(|s| s.closed = true);
    }
}

impl Stats {
    pub fn start(probe: ProbeFactory, pace: Pace, events: broadcast::Sender<Event>) -> Self {
        let shared = Arc::new(Shared::default());
        let mine = shared.clone();
        let started = std::thread::Builder::new()
            .name("stats".into())
            .spawn(move || run(&mine, &probe, pace, &events));
        if let Err(e) = started {
            tracing::warn!(error = %e, "could not start measuring usage");
        }
        Self(shared)
    }

    pub fn watch(&self) -> Watch {
        self.0.change(|s| s.watching += 1);
        Watch(Arc::downgrade(&self.0))
    }
}

fn run(shared: &Shared, probe: &ProbeFactory, pace: Pace, events: &broadcast::Sender<Event>) {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    loop {
        let idle = shared
            .wake
            .wait_while(shared.lock(), |s| s.watching == 0 && !s.closed);
        if idle.unwrap_or_else(|p| p.into_inner()).closed {
            return;
        }
        tracing::debug!("measuring usage");
        let mut probe = probe();
        let (mut before, mut at) = (probe.read(), Instant::now());
        let mut wait = pace.first;
        loop {
            let watched = shared
                .wake
                .wait_timeout_while(shared.lock(), wait, |s| s.watching > 0 && !s.closed);
            let (state, _) = watched.unwrap_or_else(|p| p.into_inner());
            if state.watching == 0 || state.closed {
                break;
            }
            drop(state);
            let (now, now_at) = (probe.read(), Instant::now());
            let info = info(&before, &now, now_at - at, cores);
            let _ = events.send(Event::new(events::STATS, json!(info)));
            (before, at, wait) = (now, now_at, pace.next);
        }
        tracing::debug!("nobody is looking: usage is not measured");
    }
}

fn info(before: &Sample, now: &Sample, elapsed: Duration, cores: usize) -> StatsInfo {
    let usage = |b: &Reading, n: &Reading| told(between(b, n, elapsed, cores));
    StatsInfo {
        service: usage(&before.service, &now.service),
        desktop: now.desktop.as_ref().map(|now| match now {
            Err(code) => DesktopUsage {
                problem: Some((*code).into()),
                ..Default::default()
            },
            Ok(now) => DesktopUsage {
                usage: match &before.desktop {
                    Some(Ok(before)) => usage(before, now),
                    // Recién aparece: todavía no hay con qué comparar.
                    _ => usage(&Reading::default(), now),
                },
                problem: None,
            },
        }),
    }
}

fn told(u: Usage) -> UsageInfo {
    UsageInfo {
        cpu: u.cpu,
        gpu: u.gpu,
        memory: u.memory,
    }
}

/// Las de este equipo. `by_desktop`: si ahora el video lo dibuja el escritorio (KDE).
pub fn system(by_desktop: impl Fn() -> bool + Send + Sync + 'static) -> ProbeFactory {
    let by_desktop = Arc::new(by_desktop);
    Box::new(move || Box::new(os::Probe::new(by_desktop.clone())))
}

type ByDesktop = Arc<dyn Fn() -> bool + Send + Sync>;

/// Los programas que el daemon abre para trabajar. Un administrador de archivos abierto desde
/// «Abrir la carpeta» también es su hijo, pero no es consumo suyo.
#[cfg(any(windows, target_os = "linux"))]
fn helpers() -> Vec<String> {
    let me = std::env::current_exe().ok();
    let me = me.as_ref().and_then(|p| p.file_name()?.to_str());
    let ffmpeg = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    me.into_iter().chain([ffmpeg]).map(Into::into).collect()
}

#[cfg(windows)]
mod os {
    use super::{ByDesktop, Sample};
    use miraishin_surface_windows::usage;
    use std::sync::atomic::Ordering;

    pub struct Probe {
        probe: usage::Probe,
        opened: usize,
        /// Lecturas en las que todavía se buscan: el programa puede tardar en aparecer.
        look: u8,
    }

    impl Probe {
        pub fn new(_: ByDesktop) -> Self {
            Self {
                probe: usage::Probe::new(super::helpers()),
                opened: 0,
                look: 2,
            }
        }
    }

    impl super::Probe for Probe {
        fn read(&mut self) -> Sample {
            let opened = crate::OPENED.load(Ordering::Relaxed);
            if opened != self.opened {
                (self.opened, self.look) = (opened, 2);
            }
            let look = self.look > 0;
            self.look = self.look.saturating_sub(1);
            Sample {
                service: self.probe.read(look),
                desktop: None,
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod os {
    use super::{ByDesktop, Sample};
    use miraishin_core::usage::{parse_fdinfo, parse_kb, parse_stat_cpu, Gpu, Reading};
    use miraishin_ipc::codes;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;
    use zbus::blocking::Connection;

    const PLASMA: &str = "plasmashell";

    pub struct Probe {
        by_desktop: ByDesktop,
        helpers: Vec<String>,
        has_gpu: bool,
        in_flatpak: bool,
        plasma: Option<u32>,
    }

    impl Probe {
        pub fn new(by_desktop: ByDesktop) -> Self {
            Self {
                by_desktop,
                // El sistema corta los nombres a 15 letras.
                helpers: super::helpers()
                    .iter()
                    .map(|h| h.chars().take(15).collect())
                    .collect(),
                has_gpu: !crate::copies::no_real_gpu(),
                in_flatpak: Path::new("/.flatpak-info").exists(),
                plasma: None,
            }
        }

        fn desktop(&mut self) -> Result<Reading, &'static str> {
            if self.in_flatpak {
                // Desde adentro solo se ven los procesos propios, y el número que da el bus es
                // de afuera: aquí podría ser de otro programa.
                return Err(codes::USAGE_SANDBOX);
            }
            let is_plasma = |pid: &u32| comm(*pid).as_deref() == Some(PLASMA);
            // Plasma puede reiniciarse: se vuelve a preguntar solo si ya no está.
            self.plasma = self
                .plasma
                .filter(is_plasma)
                .or_else(|| plasma_pid().filter(is_plasma));
            let pid = self.plasma.ok_or(codes::USAGE_NOT_FOUND)?;
            Ok(read(&[pid], self.has_gpu))
        }
    }

    impl super::Probe for Probe {
        fn read(&mut self) -> Sample {
            let me = std::process::id();
            let mut pids = vec![me];
            pids.extend(
                children(me)
                    .into_iter()
                    .filter(|p| comm(*p).is_some_and(|c| self.helpers.contains(&c))),
            );
            Sample {
                service: read(&pids, self.has_gpu),
                desktop: (self.by_desktop)().then(|| self.desktop()),
            }
        }
    }

    /// El Plasma de esta sesión, por su nombre en el bus: puede haber otro del mismo usuario.
    fn plasma_pid() -> Option<u32> {
        let bus = Connection::session().ok()?;
        let answer = bus.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetConnectionUnixProcessID",
            &("org.kde.plasmashell",),
        );
        answer.ok()?.body().deserialize().ok()
    }

    fn proc_file(pid: u32, name: &str) -> Option<String> {
        std::fs::read_to_string(format!("/proc/{pid}/{name}")).ok()
    }

    fn comm(pid: u32) -> Option<String> {
        proc_file(pid, "comm").map(|t| t.trim_end().to_string())
    }

    fn children(pid: u32) -> Vec<u32> {
        let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
            return Vec::new();
        };
        tasks
            .flatten()
            .filter_map(|t| std::fs::read_to_string(t.path().join("children")).ok())
            .flat_map(|t| {
                t.split_ascii_whitespace()
                    .filter_map(|p| p.parse().ok())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn read(pids: &[u32], has_gpu: bool) -> Reading {
        let mut cpu = BTreeMap::new();
        let mut memory = None;
        for pid in pids {
            if let Some(t) = proc_file(*pid, "stat").and_then(|t| parse_stat_cpu(&t)) {
                cpu.insert(*pid, t);
            }
            // La memoria compartida con otros programas se reparte entre ellos.
            if let Some(m) = proc_file(*pid, "smaps_rollup").and_then(|t| parse_kb(&t, "Pss")) {
                *memory.get_or_insert(0) += m;
            }
        }
        Reading {
            cpu,
            memory,
            gpu: gpu(pids, has_gpu),
        }
    }

    /// Lo que cada controlador cuenta de los archivos de tarjeta gráfica que el programa tiene
    /// abiertos.
    fn gpu(pids: &[u32], has_gpu: bool) -> Gpu {
        let mut engines = BTreeMap::new();
        let mut open = BTreeSet::new();
        for pid in pids {
            let Ok(files) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
                return Gpu::Unknown;
            };
            for f in files.flatten() {
                let Ok(target) = std::fs::read_link(f.path()) else {
                    continue;
                };
                let target = target.to_string_lossy();
                if !target.starts_with("/dev/dri/") && !target.starts_with("/dev/nvidia") {
                    continue;
                }
                let info = format!("fdinfo/{}", f.file_name().to_string_lossy());
                let found = parse_fdinfo(&proc_file(*pid, &info).unwrap_or_default());
                open.insert(target.into_owned());
                engines.extend(found);
            }
        }
        match (engines.is_empty(), open.is_empty()) {
            (false, _) => Gpu::Engines(engines),
            (true, true) if has_gpu => Gpu::Unused,
            // Sin tarjeta de verdad (una máquina virtual), o su controlador no lo cuenta.
            _ => Gpu::Unknown,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::super::Probe as _;
        use super::*;
        use std::sync::Arc;

        #[test]
        fn se_mide_a_si_mismo() {
            let mut probe = Probe::new(Arc::new(|| false));
            let sample = probe.read();
            assert!(sample.desktop.is_none());
            assert!(sample.service.cpu.contains_key(&std::process::id()));
            assert!(sample.service.memory.unwrap() > 100_000);
        }

        #[test]
        fn encuentra_a_sus_hijos() {
            let mut child = std::process::Command::new("sleep")
                .arg("5")
                .spawn()
                .unwrap();
            let found = children(std::process::id());
            let _ = child.kill();
            let _ = child.wait();
            assert!(found.contains(&child.id()), "{found:?}");
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    use super::{ByDesktop, Sample};

    pub struct Probe;

    impl Probe {
        pub fn new(_: ByDesktop) -> Self {
            Self
        }
    }

    impl super::Probe for Probe {
        fn read(&mut self) -> Sample {
            Sample::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    /// Cuenta cuántas veces se mide y cuántas consultas quedan abiertas.
    struct Fake(Arc<[AtomicUsize; 2]>);

    impl Probe for Fake {
        fn read(&mut self) -> Sample {
            let n = self.0[0].fetch_add(1, SeqCst) as u64;
            Sample {
                service: Reading {
                    cpu: [(1, n * 1_000_000)].into(),
                    memory: Some(7),
                    ..Default::default()
                },
                desktop: Some(Err("usage_sandbox")),
            }
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.0[1].fetch_sub(1, SeqCst);
        }
    }

    #[test]
    fn sin_nadie_mirando_no_mide() {
        let count = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
        let (tx, mut rx) = broadcast::channel(64);
        let mine = count.clone();
        let pace = Pace {
            first: Duration::from_millis(10),
            next: Duration::from_millis(10),
        };
        let factory: ProbeFactory = Box::new(move || {
            mine[1].fetch_add(1, SeqCst);
            Box::new(Fake(mine.clone()))
        });
        let stats = Stats::start(factory, pace, tx);
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(count[0].load(SeqCst), 0);

        let (one, two) = (stats.watch(), stats.watch());
        let event = rx.blocking_recv().unwrap();
        assert_eq!(event.event, events::STATS);
        let info: StatsInfo = serde_json::from_value(event.data).unwrap();
        assert!(info.service.cpu.unwrap() > 0.0);
        assert_eq!((info.service.gpu, info.service.memory), (None, Some(7)));
        let desktop = info.desktop.unwrap();
        assert_eq!(desktop.problem.as_deref(), Some("usage_sandbox"));
        assert_eq!(desktop.usage, UsageInfo::default());

        // Con uno todavía mirando, sigue.
        drop(one);
        let before = count[0].load(SeqCst);
        std::thread::sleep(Duration::from_millis(200));
        assert!(count[0].load(SeqCst) > before);

        drop(two);
        std::thread::sleep(Duration::from_millis(200));
        let after = count[0].load(SeqCst);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(count[0].load(SeqCst), after, "siguió midiendo sin nadie");
        assert_eq!(count[1].load(SeqCst), 0, "la consulta quedó abierta");
    }
}
