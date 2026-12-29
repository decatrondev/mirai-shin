//! Consumo de un programa (fase 4.7): las cuentas, sin tocar el sistema.
//!
//! El sistema da contadores que solo suben (cuánto trabajó el procesador, cuánto cada motor de
//! la tarjeta gráfica). El consumo es la diferencia entre dos lecturas. Lo que no se pudo leer
//! es `None`, nunca cero.

use std::collections::BTreeMap;
use std::time::Duration;

/// Un motor de la tarjeta gráfica visto por un cliente: los motores son del equipo, y un mismo
/// programa puede tener varios clientes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct EngineKey {
    pub device: String,
    pub engine: String,
    pub client: String,
}

/// Cuánto trabajó un motor para un cliente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineTime {
    pub busy: u64,
    pub unit: EngineUnit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineUnit {
    /// `busy` va en nanosegundos. `capacity`: cuántos motores iguales hay.
    Nanos { capacity: u64 },
    /// `busy` va en ciclos, y estos son todos los que pasaron (controlador `xe`).
    Cycles { total: u64, capacity: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Gpu {
    /// Este equipo o su controlador no lo dice.
    #[default]
    Unknown,
    /// Se sabe que el programa no usa la tarjeta gráfica: es un cero de verdad.
    Unused,
    Engines(BTreeMap<EngineKey, EngineTime>),
}

/// Una lectura de un programa y de los que abrió para trabajar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reading {
    /// Nanosegundos de procesador de cada proceso. Vacío: no se pudo leer.
    pub cpu: BTreeMap<u32, u64>,
    /// Bytes de memoria.
    pub memory: Option<u64>,
    pub gpu: Gpu,
}

/// El consumo entre dos lecturas. Los porcentajes son de todo el equipo, de 0 a 100.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Usage {
    pub cpu: Option<f64>,
    pub gpu: Option<f64>,
    pub memory: Option<u64>,
}

/// `cores`: los hilos del procesador; con todos ocupados, la CPU está al 100 %.
pub fn between(before: &Reading, now: &Reading, elapsed: Duration, cores: usize) -> Usage {
    let nanos = elapsed.as_nanos() as f64;
    if nanos <= 0.0 {
        return Usage {
            memory: now.memory,
            ..Default::default()
        };
    }
    // Sin algo en común con la lectura anterior (se reinició) no hay diferencia que sacar.
    let same = now.cpu.keys().any(|p| before.cpu.contains_key(p));
    let cpu = same.then(|| {
        // Un proceso nuevo cuenta entero: todo lo que gastó, lo gastó en este rato.
        let spent: u64 = now
            .cpu
            .iter()
            .map(|(pid, t)| t.saturating_sub(before.cpu.get(pid).copied().unwrap_or(0)))
            .sum();
        percent(spent as f64, nanos * cores.max(1) as f64)
    });
    Usage {
        cpu,
        gpu: gpu_between(&before.gpu, &now.gpu, nanos),
        memory: now.memory,
    }
}

/// Lo que ocupa el motor más ocupado, como el administrador de tareas de Windows: los motores
/// trabajan a la vez, y sumarlos daría más de 100.
fn gpu_between(before: &Gpu, now: &Gpu, nanos: f64) -> Option<f64> {
    let empty = BTreeMap::new();
    let (before, now) = match (before, now) {
        (_, Gpu::Unused) => return Some(0.0),
        (Gpu::Engines(b), Gpu::Engines(n)) => (b, n),
        // Empezó a usarla en este rato.
        (Gpu::Unused, Gpu::Engines(n)) => (&empty, n),
        _ => return None,
    };
    let mut engines: BTreeMap<(&str, &str), f64> = BTreeMap::new();
    for (key, t) in now {
        let old = before.get(key);
        let busy = t.busy.saturating_sub(old.map_or(0, |o| o.busy)) as f64;
        let used = match t.unit {
            EngineUnit::Nanos { capacity } => percent(busy, nanos * capacity.max(1) as f64),
            EngineUnit::Cycles { total, capacity } => {
                // Los ciclos del equipo vienen de antes: sin la lectura anterior no se comparan.
                let Some(EngineUnit::Cycles { total: was, .. }) = old.map(|o| o.unit) else {
                    continue;
                };
                percent(
                    busy,
                    total.saturating_sub(was) as f64 * capacity.max(1) as f64,
                )
            }
        };
        *engines.entry((&key.device, &key.engine)).or_default() += used;
    }
    Some(engines.values().copied().fold(0.0, f64::max).min(100.0))
}

fn percent(part: f64, all: f64) -> f64 {
    if all <= 0.0 {
        return 0.0;
    }
    (part / all * 100.0).clamp(0.0, 100.0)
}

/// Tiempo de procesador de `/proc/<pid>/stat`, en nanosegundos (`utime` + `stime`).
pub fn parse_stat_cpu(text: &str) -> Option<u64> {
    // El nombre va entre paréntesis y puede llevar espacios y paréntesis: se corta en el último.
    let mut fields = text.rsplit_once(')')?.1.split_ascii_whitespace();
    let user: u64 = fields.nth(11)?.parse().ok()?;
    let system: u64 = fields.next()?.parse().ok()?;
    // El sistema los da en centésimas de segundo (`USER_HZ`, 100 en todos los procesadores
    // para los que se publica la app).
    Some((user + system) * 10_000_000)
}

/// Un valor en bytes de un texto como `smaps_rollup` (`Pss:   56478 kB`).
pub fn parse_kb(text: &str, name: &str) -> Option<u64> {
    text.lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))?
        .trim()
        .strip_suffix("kB")?
        .trim()
        .parse::<u64>()
        .ok()
        .map(|kb| kb * 1024)
}

/// Los motores que cuenta `/proc/<pid>/fdinfo/<n>` de una tarjeta gráfica (formato común de los
/// controladores de Linux, `drm-usage-stats`). Vacío si ese controlador no los da.
pub fn parse_fdinfo(text: &str) -> Vec<(EngineKey, EngineTime)> {
    let fields: BTreeMap<&str, &str> = text
        .lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect();
    let Some(client) = fields.get("drm-client-id") else {
        return Vec::new();
    };
    let device = fields
        .get("drm-pdev")
        .or(fields.get("drm-driver"))
        .copied()
        .unwrap_or_default();
    let number = |v: &str| v.split_ascii_whitespace().next()?.parse::<u64>().ok();
    let capacity = |engine: &str| {
        fields
            .get(format!("drm-engine-capacity-{engine}").as_str())
            .and_then(|v| number(v))
            .unwrap_or(1)
    };
    let found = |engine: &str, busy, unit| {
        let key = EngineKey {
            device: device.to_string(),
            engine: engine.to_string(),
            client: client.to_string(),
        };
        (key, EngineTime { busy, unit })
    };
    fields
        .iter()
        .filter_map(|(name, value)| {
            if let Some(engine) = name.strip_prefix("drm-engine-") {
                if engine.starts_with("capacity-") {
                    return None;
                }
                let unit = EngineUnit::Nanos {
                    capacity: capacity(engine),
                };
                return Some(found(engine, number(value)?, unit));
            }
            let engine = name.strip_prefix("drm-cycles-")?;
            let total = number(fields.get(format!("drm-total-cycles-{engine}").as_str())?)?;
            let unit = EngineUnit::Cycles {
                total,
                capacity: capacity(engine),
            };
            Some(found(engine, number(value)?, unit))
        })
        .collect()
}

/// Lee el nombre de un contador de GPU de Windows
/// (`pid_7916_luid_0x00000000_0x0000ED7B_phys_0_eng_0_engtype_3D`).
pub fn parse_gpu_instance(name: &str) -> Option<(u32, EngineKey)> {
    let (pid, rest) = name.strip_prefix("pid_")?.split_once('_')?;
    let (device, engine) = rest.split_once("_eng_")?;
    let key = EngineKey {
        device: device.to_string(),
        engine: engine.to_string(),
        client: pid.to_string(),
    };
    Some((pid.parse().ok()?, key))
}

/// Un contador de GPU de Windows: qué proceso, en qué motor y cuántos nanosegundos trabajó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuCounter {
    pub pid: u32,
    pub key: EngineKey,
    pub busy: u64,
}

/// El número que Windows le da a un adaptador gráfico (LUID): parte alta y parte baja.
pub type AdapterId = (u32, u32);

/// Un adaptador gráfico de Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Adapter {
    pub id: AdapterId,
    /// Sirve para dibujar; los que solo muestran la imagen, no.
    pub renders: bool,
    /// Dibuja con el procesador, como «Microsoft Basic Render Driver». Está en todos los
    /// equipos, también en los que no tienen tarjeta gráfica.
    pub software: bool,
}

/// El adaptador de un contador (`luid_0x00000000_0x0000ED7B_phys_0`).
pub fn adapter_of(key: &EngineKey) -> Option<AdapterId> {
    let mut parts = key.device.strip_prefix("luid_")?.split('_');
    let mut hex = || u32::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok();
    Some((hex()?, hex()?))
}

/// Lo que estos procesos trabajaron en las tarjetas gráficas de verdad. Sin ninguna, no hay
/// consumo de tarjeta gráfica que decir: no es un cero.
pub fn gpu_from_counters(counters: Vec<GpuCounter>, adapters: &[Adapter], pids: &[u32]) -> Gpu {
    let is_card = |id| {
        adapters
            .iter()
            .any(|a| a.id == id && a.renders && !a.software)
    };
    let mut counted = false;
    let mut engines = BTreeMap::new();
    for c in counters {
        if !adapter_of(&c.key).is_some_and(is_card) {
            continue;
        }
        counted = true;
        if pids.contains(&c.pid) {
            let unit = EngineUnit::Nanos { capacity: 1 };
            engines.insert(c.key, EngineTime { busy: c.busy, unit });
        }
    }
    match (counted, engines.is_empty()) {
        (false, _) => Gpu::Unknown,
        // El sistema lleva la cuenta de los demás programas y estos no están: no la usan.
        (true, true) => Gpu::Unused,
        (true, false) => Gpu::Engines(engines),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: Duration = Duration::from_secs(1);

    fn cpu(pairs: &[(u32, u64)]) -> Reading {
        Reading {
            cpu: pairs.iter().copied().collect(),
            ..Default::default()
        }
    }

    fn engines(list: &[(&str, &str, u64)]) -> Reading {
        let nanos = EngineUnit::Nanos { capacity: 1 };
        Reading {
            gpu: Gpu::Engines(
                list.iter()
                    .map(|(engine, client, busy)| {
                        let key = EngineKey {
                            device: "gpu".into(),
                            engine: engine.to_string(),
                            client: client.to_string(),
                        };
                        (
                            key,
                            EngineTime {
                                busy: *busy,
                                unit: nanos,
                            },
                        )
                    })
                    .collect(),
            ),
            ..Default::default()
        }
    }

    #[test]
    fn la_cpu_es_de_todo_el_equipo() {
        let u = between(&cpu(&[(1, 0)]), &cpu(&[(1, 500_000_000)]), SEC, 4);
        assert_eq!(u.cpu, Some(12.5));
        // Un ayudante nuevo suma entero y uno que terminó no resta.
        let u = between(
            &cpu(&[(1, 100), (2, 900)]),
            &cpu(&[(1, 100), (3, 400_000_000)]),
            SEC,
            4,
        );
        assert_eq!(u.cpu, Some(10.0));
    }

    #[test]
    fn lo_que_no_se_lee_no_es_cero() {
        let nothing = Reading::default();
        assert_eq!(between(&nothing, &nothing, SEC, 4), Usage::default());
        // Se reinició entre las dos lecturas.
        assert_eq!(between(&cpu(&[(1, 9)]), &cpu(&[(2, 9)]), SEC, 4).cpu, None);
        assert_eq!(
            between(&cpu(&[(1, 0)]), &cpu(&[(1, 9)]), Duration::ZERO, 4).cpu,
            None
        );
        // Un controlador que recién empieza a contar todavía no da una diferencia.
        assert_eq!(
            between(&nothing, &engines(&[("3d", "1", 5)]), SEC, 4).gpu,
            None
        );
        let unused = Reading {
            gpu: Gpu::Unused,
            ..Default::default()
        };
        assert_eq!(between(&nothing, &unused, SEC, 4).gpu, Some(0.0));
    }

    #[test]
    fn la_gpu_es_la_del_motor_mas_ocupado() {
        let before = engines(&[("3d", "1", 0), ("video", "1", 0)]);
        let now = engines(&[
            ("3d", "1", 100_000_000),
            // Otro cliente del mismo programa, en el mismo motor.
            ("3d", "2", 100_000_000),
            ("video", "1", 150_000_000),
        ]);
        let gpu = between(&before, &now, SEC, 4).gpu.unwrap();
        assert!((gpu - 20.0).abs() < 1e-9, "{gpu}");
    }

    #[test]
    fn lee_proc() {
        let stat = "912 (plasma (shell) x) S 1 912 912 0 -1 4194560 1 2 3 4 1617 658 5 6 20 0";
        assert_eq!(parse_stat_cpu(stat), Some((1617 + 658) * 10_000_000));
        assert_eq!(parse_stat_cpu("roto"), None);
        let rollup = "Rss:              132552 kB\nPss:               56478 kB\nPss_Dirty:  1 kB\n";
        assert_eq!(parse_kb(rollup, "Pss"), Some(56478 * 1024));
        assert_eq!(parse_kb(rollup, "Swap"), None);
    }

    #[test]
    fn lee_los_motores_de_linux() {
        // Copiado de una Radeon Vega.
        let amd = "pos:\t0\ndrm-driver:\tamdgpu\ndrm-client-id:\t40\ndrm-pdev:\t0000:05:00.0\n\
                   drm-total-vram:\t94924 KiB\ndrm-engine-gfx:\t1309015946 ns\n";
        let found = parse_fdinfo(amd);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0.engine, "gfx");
        assert_eq!(found[0].1.busy, 1_309_015_946);

        let intel = "drm-driver: i915\ndrm-client-id: 7\ndrm-engine-video: 5 ns\ndrm-engine-capacity-video: 2\n";
        let found = parse_fdinfo(intel);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1.unit, EngineUnit::Nanos { capacity: 2 });

        // Una máquina virtual: hay cliente, pero no motores.
        assert!(parse_fdinfo("drm-driver: vmwgfx\ndrm-client-id: 3\n").is_empty());
        assert!(parse_fdinfo("pos: 0\nflags: 02\n").is_empty());
    }

    #[test]
    fn los_ciclos_se_comparan_con_los_del_equipo() {
        let at = |busy, total| {
            let t = format!("drm-driver: xe\ndrm-client-id: 7\ndrm-cycles-rcs: {busy}\ndrm-total-cycles-rcs: {total}\n");
            Reading {
                gpu: Gpu::Engines(parse_fdinfo(&t).into_iter().collect()),
                ..Default::default()
            }
        };
        assert_eq!(
            between(&at(100, 1000), &at(150, 1200), SEC, 4).gpu,
            Some(25.0)
        );
    }

    #[test]
    fn lee_los_motores_de_windows() {
        let (pid, key) =
            parse_gpu_instance("pid_7916_luid_0x00000000_0x0000ED7B_phys_0_eng_0_engtype_3D")
                .unwrap();
        assert_eq!(pid, 7916);
        assert_eq!(key.device, "luid_0x00000000_0x0000ED7B_phys_0");
        assert_eq!(key.engine, "0_engtype_3D");
        assert_eq!(parse_gpu_instance("_Total"), None);
        assert_eq!(adapter_of(&key), Some((0, 0xED7B)));
    }

    #[test]
    fn en_windows_solo_cuentan_las_tarjetas_de_verdad() {
        let adapter = |low, renders, software| Adapter {
            id: (0, low),
            renders,
            software,
        };
        let (card, basic) = (adapter(0xA, true, false), adapter(0xB, true, true));
        let only_shows = adapter(0xC, false, false);
        let counter = |pid: u32, low: u32, busy| {
            let name = format!("pid_{pid}_luid_0x00000000_0x{low:08X}_phys_0_eng_0_engtype_3D");
            let (pid, key) = parse_gpu_instance(&name).unwrap();
            GpuCounter { pid, key, busy }
        };
        // Sin tarjeta: ni el trabajo del procesador ni que otros lo usen es un dato.
        let without = [basic, only_shows];
        for pid in [1, 2] {
            let counters = vec![counter(1, 0xB, 700), counter(3, 0xC, 5)];
            assert_eq!(gpu_from_counters(counters, &without, &[pid]), Gpu::Unknown);
        }
        // Con tarjeta, lo que se dibujó con el procesador no se suma.
        let all = [card, basic];
        let counters = vec![counter(1, 0xA, 300), counter(1, 0xB, 700)];
        let Gpu::Engines(found) = gpu_from_counters(counters, &all, &[1]) else {
            panic!("no contó la tarjeta");
        };
        assert_eq!(found.values().map(|t| t.busy).collect::<Vec<_>>(), [300]);
        // Otros la usan y este no: un cero de verdad.
        let counters = vec![counter(2, 0xA, 300), counter(1, 0xB, 700)];
        assert_eq!(gpu_from_counters(counters, &all, &[1]), Gpu::Unused);
        // No se pudo saber qué adaptadores hay, o el sistema no lleva la cuenta.
        let counters = vec![counter(1, 0xA, 300)];
        assert_eq!(gpu_from_counters(counters, &[], &[1]), Gpu::Unknown);
        assert_eq!(gpu_from_counters(vec![], &all, &[1]), Gpu::Unknown);
    }
}
