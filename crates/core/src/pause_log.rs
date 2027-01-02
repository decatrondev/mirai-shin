//! Cuánto tiempo estuvo en pausa el video de cada monitor (fase 4.14). Puro: la hora entra por
//! parámetro, en milisegundos de un reloj que no avanza con el equipo suspendido.

use crate::pause::PauseReason;
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct PauseLog(BTreeMap<String, Track>);

#[derive(Debug, Default)]
struct Track {
    now: Option<Pause>,
    /// Lo ya terminado, por motivo.
    done: Vec<(PauseReason, u64)>,
}

#[derive(Debug)]
struct Pause {
    /// Cuándo empezó la pausa, aunque después haya cambiado el motivo.
    began: u64,
    reason: PauseReason,
    since: u64,
}

/// Lo de un monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paused {
    pub output: String,
    /// Cuánto lleva la pausa de ahora.
    pub now: Option<u64>,
    /// El total por motivo, con la de ahora incluida, del mayor al menor.
    pub reasons: Vec<(PauseReason, u64)>,
}

impl Track {
    /// Termina el motivo de ahora. Antes de suspenderse no es un ahorro: el equipo ya no gasta.
    fn settle(&mut self, now: u64) {
        let Some(p) = &self.now else { return };
        add(&mut self.done, p.reason, now.saturating_sub(p.since));
    }
}

fn add(done: &mut Vec<(PauseReason, u64)>, reason: PauseReason, ms: u64) {
    if reason == PauseReason::Sleep || ms == 0 {
        return;
    }
    match done.iter_mut().find(|(r, _)| *r == reason) {
        Some((_, total)) => *total += ms,
        None => done.push((reason, ms)),
    }
}

impl PauseLog {
    /// Anota cómo está el video de un monitor. `None`: se reproduce, o ahí no hay video.
    pub fn note(&mut self, output: &str, reason: Option<PauseReason>, now: u64) {
        let Some(track) = self.0.get_mut(output) else {
            if let Some(reason) = reason {
                let now = Some(Pause {
                    began: now,
                    reason,
                    since: now,
                });
                let done = Vec::new();
                self.0.insert(output.to_string(), Track { now, done });
            }
            return;
        };
        if track.now.as_ref().map(|p| p.reason) == reason {
            return;
        }
        track.settle(now);
        let began = track.now.as_ref().map_or(now, |p| p.began);
        track.now = reason.map(|reason| Pause {
            began,
            reason,
            since: now,
        });
    }

    /// Termina las pausas de los monitores que ya no tienen un video.
    pub fn keep(&mut self, video: impl Fn(&str) -> bool, now: u64) {
        for (output, track) in &mut self.0 {
            if !video(output) {
                track.settle(now);
                track.now = None;
            }
        }
    }

    pub fn report(&self, now: u64) -> Vec<Paused> {
        self.0
            .iter()
            .map(|(output, track)| {
                let mut reasons = track.done.clone();
                if let Some(p) = &track.now {
                    add(&mut reasons, p.reason, now.saturating_sub(p.since));
                }
                reasons.sort_by_key(|(_, ms)| std::cmp::Reverse(*ms));
                Paused {
                    output: output.clone(),
                    now: track.now.as_ref().map(|p| now.saturating_sub(p.began)),
                    reasons,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PauseReason::*;

    fn one(log: &PauseLog, now: u64) -> (Option<u64>, Vec<(PauseReason, u64)>) {
        let r = log.report(now).remove(0);
        (r.now, r.reasons)
    }

    #[test]
    fn suma_por_motivo() {
        let mut log = PauseLog::default();
        // Lo que nunca se pausó no aparece.
        log.note("A", None, 0);
        assert!(log.report(10).is_empty());
        log.note("A", Some(Fullscreen), 100);
        assert_eq!(one(&log, 150), (Some(50), vec![(Fullscreen, 50)]));
        // Repetir lo mismo no la empieza de nuevo.
        log.note("A", Some(Fullscreen), 160);
        log.note("A", None, 300);
        assert_eq!(one(&log, 900), (None, vec![(Fullscreen, 200)]));
        log.note("A", Some(Locked), 1000);
        log.note("A", None, 1500);
        log.note("A", Some(Fullscreen), 2000);
        assert_eq!(
            one(&log, 2100),
            (Some(100), vec![(Locked, 500), (Fullscreen, 300)])
        );
    }

    #[test]
    fn otro_motivo_no_corta_la_pausa() {
        let mut log = PauseLog::default();
        log.note("A", Some(Fullscreen), 0);
        log.note("A", Some(Locked), 100);
        assert_eq!(
            one(&log, 130),
            (Some(130), vec![(Fullscreen, 100), (Locked, 30)])
        );
    }

    #[test]
    fn suspenderse_no_suma() {
        let mut log = PauseLog::default();
        log.note("A", Some(Fullscreen), 0);
        log.note("A", Some(Sleep), 100);
        // Despierta: la pausa es la misma y ese rato no es de nadie.
        log.note("A", Some(Fullscreen), 105);
        assert_eq!(one(&log, 110), (Some(110), vec![(Fullscreen, 105)]));
        let mut log = PauseLog::default();
        log.note("A", Some(Sleep), 0);
        log.note("A", None, 50);
        assert_eq!(one(&log, 60), (None, vec![]));
    }

    #[test]
    fn un_monitor_que_se_va_termina_su_pausa() {
        let mut log = PauseLog::default();
        log.note("A", Some(Manual), 0);
        log.note("B", Some(Manual), 0);
        log.keep(|o| o == "B", 40);
        let r = log.report(100);
        assert_eq!((r[0].now, &r[0].reasons), (None, &vec![(Manual, 40)]));
        assert_eq!((r[1].now, &r[1].reasons), (Some(100), &vec![(Manual, 100)]));
        // Vuelve en pausa: suma a lo suyo, pero la pausa es otra.
        log.note("A", Some(Manual), 200);
        assert_eq!(one(&log, 210), (Some(10), vec![(Manual, 50)]));
    }

    #[test]
    fn un_reloj_que_retrocede_no_rompe_nada() {
        let mut log = PauseLog::default();
        log.note("A", Some(Manual), 100);
        log.note("A", None, 50);
        assert_eq!(one(&log, 0), (None, vec![]));
    }
}
