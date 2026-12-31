//! La hora del día de las listas por hora (fase 4.12). Manda el reloj del equipo: si con el
//! horario de verano una hora se salta, la franja empieza al llegar a la siguiente; si se repite,
//! se repite lo que toca.

use chrono::{DateTime, Duration, Offset, TimeZone, Timelike, Utc};
use miraishin_core::playlist;

const DAY_SECS: i64 = 24 * 60 * 60;

/// Qué franja corre en ese momento. `starts` va en orden.
pub fn slot_at<Z: TimeZone>(zone: &Z, starts: &[u16], at: DateTime<Utc>) -> Option<usize> {
    let minute = second_of_day(zone, at) / 60;
    playlist::slot_at(starts, minute as u16)
}

/// Cuándo empieza otra franja, y cuál. `None` si hay una sola.
pub fn next_slot<Z: TimeZone>(
    zone: &Z,
    starts: &[u16],
    now: DateTime<Utc>,
) -> Option<(DateTime<Utc>, usize)> {
    if starts.len() < 2 {
        return None;
    }
    let running = slot_at(zone, starts, now)?;
    let mut at = now - Duration::nanoseconds(now.timestamp_subsec_nanos().into());
    // Con el mismo horario alcanza una vuelta; cada cambio de horario agrega otra.
    for _ in 0..starts.len() + 4 {
        let clock = second_of_day(zone, at);
        let left = starts
            .iter()
            .map(|s| (i64::from(*s) * 60 - clock).rem_euclid(DAY_SECS))
            .map(|s| if s == 0 { DAY_SECS } else { s })
            .min()?;
        let then = at + Duration::seconds(left);
        at = if offset(zone, then) == offset(zone, at) {
            then
        } else {
            shift(zone, at, then)
        };
        let slot = slot_at(zone, starts, at)?;
        if slot != running {
            return Some((at, slot));
        }
    }
    None
}

/// El segundo en que el reloj cambia de horario, entre dos momentos con horario distinto.
fn shift<Z: TimeZone>(zone: &Z, before: DateTime<Utc>, after: DateTime<Utc>) -> DateTime<Utc> {
    let old = offset(zone, before);
    let (mut low, mut high) = (0, (after - before).num_seconds());
    while high - low > 1 {
        let middle = (low + high) / 2;
        if offset(zone, before + Duration::seconds(middle)) == old {
            low = middle;
        } else {
            high = middle;
        }
    }
    before + Duration::seconds(high)
}

fn offset<Z: TimeZone>(zone: &Z, at: DateTime<Utc>) -> i32 {
    let there = zone.offset_from_utc_datetime(&at.naive_utc());
    there.fix().local_minus_utc()
}

fn second_of_day<Z: TimeZone>(zone: &Z, at: DateTime<Utc>) -> i64 {
    let clock = at.naive_utc() + Duration::seconds(offset(zone, at).into());
    i64::from(clock.num_seconds_from_midnight())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use chrono::{FixedOffset, MappedLocalTime, NaiveDate, NaiveDateTime};

    /// Una zona inventada: su horario de siempre, y desde cuándo rige cada cambio.
    #[derive(Clone, Debug)]
    pub struct Zone(pub i32, pub Vec<(DateTime<Utc>, i32)>);

    impl TimeZone for Zone {
        type Offset = FixedOffset;
        fn from_offset(offset: &FixedOffset) -> Self {
            Zone(offset.local_minus_utc() / 3600, Vec::new())
        }
        fn offset_from_local_date(&self, _: &NaiveDate) -> MappedLocalTime<FixedOffset> {
            unimplemented!()
        }
        fn offset_from_local_datetime(&self, _: &NaiveDateTime) -> MappedLocalTime<FixedOffset> {
            unimplemented!()
        }
        fn offset_from_utc_date(&self, date: &NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
        }
        fn offset_from_utc_datetime(&self, at: &NaiveDateTime) -> FixedOffset {
            let shifted = self
                .1
                .iter()
                .rev()
                .find(|(from, _)| from.naive_utc() <= *at);
            FixedOffset::east_opt(shifted.map_or(self.0, |(_, h)| *h) * 3600).unwrap()
        }
    }

    pub fn utc(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    const STARTS: [u16; 3] = [360, 720, 1140];

    #[test]
    fn cruza_la_medianoche() {
        let zone = Zone(-3, vec![]);
        // 23:30 hora local: es la noche, y termina a las 06:00 de mañana.
        let now = utc("2026-06-11T02:30:00.7Z");
        assert_eq!(slot_at(&zone, &STARTS, now), Some(2));
        let end = Some((utc("2026-06-11T09:00:00Z"), 0));
        assert_eq!(next_slot(&zone, &STARTS, now), end);
        // 02:00: sigue siendo la noche de ayer.
        assert_eq!(next_slot(&zone, &STARTS, utc("2026-06-11T05:00:00Z")), end);
        // Justo a la hora ya corre la nueva.
        let six = utc("2026-06-11T09:00:00Z");
        assert_eq!(slot_at(&zone, &STARTS, six), Some(0));
        let noon = Some((utc("2026-06-11T15:00:00Z"), 1));
        assert_eq!(next_slot(&zone, &STARTS, six), noon);
        assert_eq!(next_slot(&zone, &[360], six), None);
    }

    #[test]
    fn la_hora_que_se_salta() {
        // A la 01:00 UTC el reloj pasa de las 02:00 a las 03:00.
        let jump = utc("2026-03-29T01:00:00Z");
        let zone = Zone(1, vec![(jump, 2)]);
        // La franja de las 02:30 empieza a las 03:00.
        let starts = [60, 150, 600];
        let now = utc("2026-03-29T00:30:00Z");
        assert_eq!(slot_at(&zone, &starts, now), Some(0));
        assert_eq!(next_slot(&zone, &starts, now), Some((jump, 1)));
        // Una de más tarde empieza a su hora del reloj nuevo.
        let ten = Some((utc("2026-03-29T08:00:00Z"), 1));
        assert_eq!(next_slot(&zone, &[60, 600], now), ten);
    }

    #[test]
    fn la_hora_que_se_repite() {
        // A la 01:00 UTC el reloj vuelve de las 03:00 a las 02:00.
        let back = utc("2026-10-25T01:00:00Z");
        let zone = Zone(2, vec![(back, 1)]);
        let starts = [60, 150];
        let half = utc("2026-10-25T00:30:00Z");
        let now = utc("2026-10-25T00:00:00Z");
        assert_eq!(next_slot(&zone, &starts, now), Some((half, 1)));
        // Al repetirse la hora vuelve la de antes, y a las 02:30 otra vez la siguiente.
        assert_eq!(next_slot(&zone, &starts, half), Some((back, 0)));
        let again = Some((utc("2026-10-25T01:30:00Z"), 1));
        assert_eq!(next_slot(&zone, &starts, back), again);
    }
}
