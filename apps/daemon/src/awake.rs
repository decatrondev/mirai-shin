//! Un reloj que no avanza mientras el equipo está suspendido (fase 4.14). Así una noche dormido no
//! cuenta como tiempo en pausa, aunque el sistema avise tarde o no avise.

/// Milisegundos desde un momento cualquiera: solo sirve para restar.
#[cfg(windows)]
pub fn now_ms() -> u64 {
    let mut ticks = 0;
    // SAFETY: escribe solo en `ticks`. Está desde Windows 7.
    let ok = unsafe {
        windows_sys::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime(&mut ticks)
    };
    // Viene de a 100 ns.
    if ok == 0 {
        0
    } else {
        ticks / 10_000
    }
}

/// Milisegundos desde un momento cualquiera: solo sirve para restar. En Linux, `Instant` es
/// `CLOCK_MONOTONIC`, que se detiene al suspender.
#[cfg(not(windows))]
pub fn now_ms() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

#[cfg(test)]
mod tests {
    #[test]
    fn avanza_con_el_equipo_despierto() {
        let before = super::now_ms();
        std::thread::sleep(std::time::Duration::from_millis(60));
        let passed = super::now_ms() - before;
        assert!((30..5000).contains(&passed), "{passed}");
    }
}
