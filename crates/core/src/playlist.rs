//! Listas de fondos que cambian solas (fase 4.4), cada cierto tiempo o por hora del día (4.12).
//! Reglas puras: el tiempo que pasó, la hora y el número al azar entran por parámetro.

use std::time::Duration;

/// Cada cuánto cambia, en segundos: de un minuto a 30 días.
pub const EVERY_MIN: u64 = 60;
pub const EVERY_MAX: u64 = 30 * 24 * 60 * 60;
/// Con lo que nace una lista: 30 minutos.
pub const EVERY_DEFAULT: u64 = 30 * 60;
pub const NAME_MAX: usize = 60;
pub const MAX_ITEMS: usize = 500;
pub const MAX_PLAYLISTS: usize = 100;
/// Franjas del día de una lista, como mucho.
pub const MAX_SLOTS: usize = 24;
pub const DAY_MINUTES: u16 = 24 * 60;
/// Con las que empieza una lista por hora: 06:00, 12:00 y 19:00.
pub const SLOTS_DEFAULT: [u16; 3] = [6 * 60, 12 * 60, 19 * 60];

pub fn check_every(secs: i64) -> Option<u64> {
    u64::try_from(secs)
        .ok()
        .filter(|s| (EVERY_MIN..=EVERY_MAX).contains(s))
}

/// El nombre sin espacios de más; `None` si queda vacío, es muy largo o trae caracteres de
/// control.
pub fn check_name(name: &str) -> Option<String> {
    let name = name.trim();
    let ok =
        !name.is_empty() && name.chars().count() <= NAME_MAX && !name.chars().any(char::is_control);
    ok.then(|| name.to_string())
}

/// El nombre de una franja: como el de una lista, pero puede faltar.
pub fn check_slot_name(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        Some(String::new())
    } else {
        check_name(name)
    }
}

/// Qué franja corre en ese minuto del día. `starts` va en orden. Antes de la primera sigue la
/// última, que viene de ayer.
pub fn slot_at(starts: &[u16], minute: u16) -> Option<usize> {
    let last = starts.len().checked_sub(1)?;
    Some(starts.iter().rposition(|s| *s <= minute).unwrap_or(last))
}

/// Un fondo de la lista. `playable`: está en la biblioteca y se puede mostrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item<'a> {
    pub folder: &'a str,
    pub playable: bool,
}

/// Lo que pasa ahora en un monitor que usa una lista.
#[derive(Debug, Clone, Copy)]
pub struct Now<'a> {
    pub items: &'a [Item<'a>],
    pub every: Duration,
    pub shuffle: bool,
    /// El fondo que se ve.
    pub current: Option<&'a str>,
    /// Hace cuánto se puso. `None` si el reloj del equipo se atrasó: no se sabe.
    pub elapsed: Option<Duration>,
    /// Al azar: los que ya salieron en esta vuelta.
    pub seen: &'a [String],
    /// Un número cualquiera, para elegir al azar.
    pub random: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Falta esto para el próximo cambio.
    Wait(Duration),
    /// Toca cambiar a este fondo.
    Show(Turn),
    /// No hay otro fondo al que cambiar.
    Stay,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub folder: String,
    pub seen: Vec<String>,
}

/// ¿Toca cambiar? Si el equipo estuvo apagado varias vueltas, cambia una sola vez. Si el fondo
/// de ahora ya no es de la lista (o no se puede mostrar), cambia sin esperar.
pub fn step(now: &Now) -> Step {
    let Some(turn) = next(now) else {
        return Step::Stay;
    };
    let fits = now
        .items
        .iter()
        .any(|i| i.playable && Some(i.folder) == now.current);
    match now.elapsed {
        Some(e) if fits && e < now.every => Step::Wait(now.every - e),
        _ => Step::Show(turn),
    }
}

/// El primero al empezar una franja. `last`: el último que mostró la vez anterior; sigue desde
/// ahí, o en una franja corta los del final no saldrían nunca. `keep`: si el que se ve ya es de
/// esta franja, se queda. `None` si no hay ninguno que se pueda mostrar.
pub fn enter(now: &Now, last: Option<&str>, keep: bool) -> Option<Turn> {
    let playable = |f: &str| now.items.iter().any(|i| i.playable && i.folder == f);
    let turn = |folder: &str| Turn {
        folder: folder.to_string(),
        seen: Vec::from_iter(now.shuffle.then(|| folder.to_string())),
    };
    if let Some(current) = now.current.filter(|c| keep && playable(c)) {
        return Some(turn(current));
    }
    next(&Now {
        current: last,
        ..*now
    })
    .or_else(|| {
        now.items
            .iter()
            .find(|i| i.playable)
            .map(|i| turn(i.folder))
    })
}

/// El que sigue, sin mirar el tiempo. `None` si no hay otro.
pub fn next(now: &Now) -> Option<Turn> {
    if !now.shuffle {
        let at = now
            .items
            .iter()
            .position(|i| Some(i.folder) == now.current)
            .map_or(0, |p| p + 1);
        let (before, after) = now.items.split_at(at);
        return after
            .iter()
            .chain(before)
            .find(|i| i.playable && Some(i.folder) != now.current)
            .map(|i| Turn {
                folder: i.folder.to_string(),
                seen: Vec::new(),
            });
    }
    let others: Vec<&str> = now
        .items
        .iter()
        .filter(|i| i.playable && Some(i.folder) != now.current)
        .map(|i| i.folder)
        .collect();
    // Al azar, pero sin repetir hasta que salieron todos.
    let fresh: Vec<&str> = others
        .iter()
        .copied()
        .filter(|f| !now.seen.iter().any(|s| s == f))
        .collect();
    let (from, mut seen) = if fresh.is_empty() {
        (others, Vec::new())
    } else {
        (fresh, now.seen.to_vec())
    };
    if from.is_empty() {
        return None;
    }
    let folder = from[(now.random % from.len() as u64) as usize].to_string();
    seen.push(folder.clone());
    Some(Turn { folder, seen })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: Duration = Duration::from_secs(600);

    fn items<'a>(folders: &[&'a str]) -> Vec<Item<'a>> {
        // Con «!» adelante: no se puede mostrar.
        folders
            .iter()
            .map(|f| Item {
                folder: f.trim_start_matches('!'),
                playable: !f.starts_with('!'),
            })
            .collect()
    }

    fn now<'a>(items: &'a [Item<'a>], current: Option<&'a str>, secs: u64) -> Now<'a> {
        Now {
            items,
            every: EVERY,
            shuffle: false,
            current,
            elapsed: Some(Duration::from_secs(secs)),
            seen: &[],
            random: 0,
        }
    }

    fn shown(s: Step) -> String {
        match s {
            Step::Show(t) => t.folder,
            other => panic!("se esperaba un cambio: {other:?}"),
        }
    }

    #[test]
    fn en_orden_y_da_la_vuelta() {
        let l = items(&["a", "b", "c"]);
        assert_eq!(shown(step(&now(&l, None, 0))), "a");
        assert_eq!(shown(step(&now(&l, Some("a"), 600))), "b");
        // Tres vueltas de atraso (equipo apagado): un solo cambio.
        assert_eq!(shown(step(&now(&l, Some("b"), 2000))), "c");
        assert_eq!(shown(step(&now(&l, Some("c"), 600))), "a");
    }

    #[test]
    fn espera_lo_que_falta() {
        let l = items(&["a", "b"]);
        let left = Duration::from_secs(400);
        assert_eq!(step(&now(&l, Some("a"), 200)), Step::Wait(left));
        // El reloj se atrasó: no se queda esperando años.
        let back = Now {
            elapsed: None,
            ..now(&l, Some("a"), 0)
        };
        assert_eq!(shown(step(&back)), "b");
    }

    #[test]
    fn salta_lo_que_no_se_puede_mostrar() {
        let l = items(&["a", "!b", "c"]);
        assert_eq!(shown(step(&now(&l, Some("a"), 600))), "c");
        // El de ahora dejó de servir o se sacó de la lista: no espera.
        assert_eq!(shown(step(&now(&l, Some("b"), 1))), "c");
        assert_eq!(shown(step(&now(&l, Some("z"), 1))), "a");
    }

    #[test]
    fn sin_otro_fondo_se_queda() {
        let l = items(&["a", "!b"]);
        assert_eq!(step(&now(&l, Some("a"), 9999)), Step::Stay);
        assert_eq!(step(&now(&[], None, 0)), Step::Stay);
        let azar = Now {
            shuffle: true,
            ..now(&l, Some("a"), 9999)
        };
        assert_eq!(step(&azar), Step::Stay);
    }

    #[test]
    fn al_azar_sin_repetir_hasta_que_salen_todos() {
        let l = items(&["a", "b", "c", "d", "!e"]);
        let (mut current, mut seen) = (None::<String>, Vec::new());
        let mut order = Vec::new();
        for i in 0..40u64 {
            let t = next(&Now {
                shuffle: true,
                seen: &seen,
                random: i.wrapping_mul(0x9e37_79b9_7f4a_7c15),
                ..now(&l, current.as_deref(), 600)
            })
            .unwrap();
            assert_ne!(Some(&t.folder), current.as_ref(), "dos veces seguidas");
            order.push(t.folder.clone());
            (current, seen) = (Some(t.folder), t.seen);
        }
        let mut first: Vec<_> = order[..4].to_vec();
        first.sort();
        assert_eq!(first, ["a", "b", "c", "d"]);
        for f in ["a", "b", "c", "d"] {
            assert!(order.iter().filter(|o| *o == f).count() >= 8, "{order:?}");
        }
    }

    #[test]
    fn que_franja_corre() {
        let starts = [6 * 60, 12 * 60, 19 * 60];
        for (minute, want) in [
            (0, 2),
            (359, 2),
            (360, 0),
            (719, 0),
            (720, 1),
            (1140, 2),
            (1439, 2),
        ] {
            assert_eq!(slot_at(&starts, minute), Some(want), "{minute}");
        }
        assert_eq!(slot_at(&[600], 5), Some(0), "una sola dura todo el día");
        assert_eq!(slot_at(&[], 5), None);
    }

    #[test]
    fn al_empezar_una_franja() {
        let l = items(&["a", "b", "c"]);
        let first = |last, keep| enter(&now(&l, Some("b"), 0), last, keep).map(|t| t.folder);
        // La primera vez, el primero; después, el que sigue al último que salió.
        assert_eq!(first(None, false).as_deref(), Some("a"));
        assert_eq!(first(Some("b"), false).as_deref(), Some("c"));
        assert_eq!(first(Some("c"), false).as_deref(), Some("a"));
        // El que se ve ya es de la franja.
        assert_eq!(first(None, true).as_deref(), Some("b"));
        // Con uno solo, ese, todos los días.
        let one = items(&["!x", "a"]);
        let t = enter(&now(&one, Some("z"), 0), Some("a"), false).unwrap();
        assert_eq!(t.folder, "a");
        assert_eq!(enter(&now(&items(&["!x"]), Some("z"), 0), None, true), None);
        // Al azar, sigue sin repetir los de ayer.
        let seen = ["a".to_string(), "b".to_string()];
        let azar = Now {
            shuffle: true,
            seen: &seen,
            ..now(&l, Some("z"), 0)
        };
        assert_eq!(enter(&azar, Some("b"), false).unwrap().folder, "c");
    }

    #[test]
    fn nombres_y_tiempos() {
        assert_eq!(check_slot_name("  ").as_deref(), Some(""));
        assert_eq!(check_slot_name(" Tarde ").as_deref(), Some("Tarde"));
        assert_eq!(check_slot_name(&"a".repeat(61)), None);
        assert_eq!(check_name("  Noche  ").as_deref(), Some("Noche"));
        assert_eq!(check_name("   "), None);
        assert_eq!(check_name("a\nb"), None);
        assert_eq!(check_name(&"ñ".repeat(60)).map(|n| n.len()), Some(120));
        assert_eq!(check_name(&"a".repeat(61)), None);
        assert_eq!(check_every(60), Some(60));
        for bad in [-1, 0, 59, EVERY_MAX as i64 + 1] {
            assert_eq!(check_every(bad), None);
        }
    }
}
