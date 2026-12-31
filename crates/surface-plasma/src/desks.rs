//! En qué escritorios de Plasma está nuestro fondo, y qué tenía cada uno antes. Puro: se prueba
//! sin Plasma.
//!
//! Con las actividades de KDE, una pantalla tiene un escritorio por actividad y solo se ve uno. Los
//! otros no siempre dicen de qué pantalla son (`screen` es -1 en Plasma 6.7), así que se recuerda
//! su `id`, que no cambia al reiniciar Plasma. Se guarda en disco: hay que poder devolver el fondo
//! aunque el daemon se haya reiniciado.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use serde_json::{json, Value};

use crate::script::PLASMA_DEFAULT;

/// Lo que se ve en una pantalla, y todos los escritorios de Plasma.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct View {
    /// El escritorio a la vista en la pantalla.
    now: i64,
    /// Los de la actividad actual, en todas las pantallas. Vacío si no se sabe.
    here: Vec<i64>,
    /// El tipo de fondo de cada escritorio.
    kinds: BTreeMap<i64, String>,
}

impl View {
    /// De la respuesta de `script::view`. `None` si esa pantalla no tiene escritorio.
    pub fn parse(reply: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(reply.trim()).ok()?;
        let kinds = v["kinds"].as_object()?;
        let kinds: BTreeMap<i64, String> = kinds
            .iter()
            .filter_map(|(id, kind)| Some((id.parse().ok()?, kind.as_str()?.to_string())))
            .collect();
        let here = v["here"].as_array()?;
        let now = v["now"].as_i64()?;
        kinds.contains_key(&now).then(|| Self {
            now,
            here: here.iter().filter_map(Value::as_i64).collect(),
            kinds,
        })
    }

    pub fn now(&self) -> i64 {
        self.now
    }

    pub fn shows(&self, kind: &str) -> bool {
        self.kinds.get(&self.now).is_some_and(|k| k == kind)
    }
}

pub struct Desks {
    file: PathBuf,
    ours: &'static str,
    /// Los escritorios de cada monitor donde está el nuestro.
    on: BTreeMap<String, BTreeSet<i64>>,
    /// El último fondo que no era nuestro en cada escritorio: el que eligió la persona.
    kinds: BTreeMap<i64, String>,
    /// Lo mismo por monitor, como lo guardaban las versiones anteriores.
    old: HashMap<String, String>,
}

impl Desks {
    pub fn load(file: PathBuf, ours: &'static str) -> Self {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let saved: Value = serde_json::from_str(&text).unwrap_or_default();
        let old = if saved["on"].is_object() {
            saved["old"].clone()
        } else {
            saved.clone()
        };
        Self {
            file,
            ours,
            on: serde_json::from_value(saved["on"].clone()).unwrap_or_default(),
            kinds: serde_json::from_value(saved["kinds"].clone()).unwrap_or_default(),
            old: serde_json::from_value(old).unwrap_or_default(),
        }
    }

    /// Los escritorios de `output` donde está el nuestro, a la vista o en otra actividad. Vacío si
    /// ya no está en ninguno: pusieron otro. `None` si Plasma está a medio cambiar de actividad.
    pub fn see(&mut self, output: &str, view: &View) -> Option<BTreeSet<i64>> {
        let before = (self.on.clone(), self.kinds.clone());
        let known = self.on.get(output).cloned().unwrap_or_default();
        let is_ours = |id: &i64| view.kinds.get(id).is_some_and(|k| k == self.ours);
        let mut mine: BTreeSet<i64> = known.iter().copied().filter(|id| is_ours(id)).collect();
        if is_ours(&view.now) {
            // También si lo eligieron en Plasma, o si Plasma pasó ese escritorio a esta pantalla.
            mine.insert(view.now);
            for (other, ids) in &mut self.on {
                if other != output {
                    ids.remove(&view.now);
                }
            }
        } else if !mine.is_empty() && !view.here.is_empty() && !view.here.contains(&view.now) {
            return None;
        }
        // De la actividad actual cuenta solo el que se ve: otro quedó en otra pantalla.
        mine.retain(|id| *id == view.now || !(view.here.is_empty() || view.here.contains(id)));
        for id in known.iter().chain([&view.now]) {
            if let Some(kind) = view.kinds.get(id) {
                if !kind.is_empty() && kind != self.ours {
                    self.kinds.insert(*id, kind.clone());
                }
            }
        }
        self.on.insert(output.to_string(), mine.clone());
        if before != (self.on.clone(), self.kinds.clone()) {
            self.save();
        }
        Some(mine)
    }

    /// Se acaba de poner el nuestro ahí.
    pub fn placed(&mut self, output: &str, ids: &BTreeSet<i64>) {
        if self.on.get(output) != Some(ids) {
            self.on.insert(output.to_string(), ids.clone());
            self.save();
        }
    }

    /// Los escritorios de esos monitores donde lo pusimos.
    pub fn of<'a>(&self, outputs: impl IntoIterator<Item = &'a String>) -> BTreeSet<i64> {
        let ids = outputs.into_iter().filter_map(|o| self.on.get(o));
        ids.flatten().copied().collect()
    }

    /// Qué devolver, y dónde, al quitar el nuestro de `output`. Entran los de otra actividad que no
    /// son de ningún monitor: quedaron de una versión que no los recordaba.
    pub fn restore(&self, output: &str, view: &View) -> BTreeMap<i64, String> {
        let lost = |id: &i64| {
            !view.here.is_empty()
                && !view.here.contains(id)
                && !self.on.values().any(|ids| ids.contains(id))
        };
        let mine = self.on.get(output);
        view.kinds
            .iter()
            .filter(|(_, kind)| *kind == self.ours)
            .map(|(id, _)| *id)
            .filter(|id| *id == view.now || mine.is_some_and(|m| m.contains(id)) || lost(id))
            .map(|id| {
                let kind = self.kinds.get(&id).or_else(|| self.old.get(output));
                (id, kind.map_or(PLASMA_DEFAULT, String::as_str).to_string())
            })
            .collect()
    }

    /// Ese monitor ya no tiene el nuestro.
    pub fn forget(&mut self, output: &str) {
        let had = self.on.remove(output).is_some();
        if self.old.remove(output).is_some() || had {
            self.save();
        }
    }

    fn save(&self) {
        let text = json!({ "on": self.on, "kinds": self.kinds, "old": self.old }).to_string();
        let _ = std::fs::write(&self.file, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OURS: &str = "net.x.Y";
    const SHOW: &str = "org.kde.slideshow";
    const IMAGE: &str = "org.kde.image";
    const COLOR: &str = "org.kde.color";

    fn view(now: i64, here: &[i64], kinds: &[(i64, &str)]) -> View {
        View {
            now,
            here: here.to_vec(),
            kinds: kinds.iter().map(|(i, k)| (*i, k.to_string())).collect(),
        }
    }

    fn ids(list: &[i64]) -> Option<BTreeSet<i64>> {
        Some(list.iter().copied().collect())
    }

    fn back(list: &[(i64, &str)]) -> BTreeMap<i64, String> {
        list.iter().map(|(i, k)| (*i, k.to_string())).collect()
    }

    /// Pone el nuestro en el escritorio 1 de DP-1, sobre una presentación.
    fn on_slideshow(file: &std::path::Path) -> Desks {
        let mut d = Desks::load(file.to_path_buf(), OURS);
        assert_eq!(d.see("DP-1", &view(1, &[1], &[(1, SHOW)])), ids(&[]));
        d.placed("DP-1", &[1].into());
        d
    }

    #[test]
    fn lee_la_respuesta() {
        assert_eq!(
            View::parse("{\"now\":1,\"here\":[1],\"kinds\":{\"1\":\"a\",\"7\":\"b\"}}\n"),
            Some(view(1, &[1], &[(1, "a"), (7, "b")]))
        );
        for bad in ["", "TypeError: x", "no_desktop", "{}"] {
            assert_eq!(View::parse(bad), None, "{bad}");
        }
        assert_eq!(
            View::parse(r#"{"now":3,"here":[],"kinds":{"1":"a"}}"#),
            None
        );
    }

    /// F1 del PR 14: en otra actividad hay otro escritorio, y nadie cambió nada.
    #[test]
    fn otra_actividad_no_es_un_cambio() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("state.json");
        let mut d = on_slideshow(&file);
        let first = view(1, &[1], &[(1, OURS), (7, IMAGE)]);
        let other = view(7, &[7], &[(1, OURS), (7, IMAGE)]);
        for v in [&first, &other, &first, &other] {
            assert_eq!(d.see("DP-1", v), ids(&[1]));
        }
        // «Salir» devuelve la presentación, desde cualquiera de las dos y tras un reinicio.
        let mut d = Desks::load(file, OURS);
        assert_eq!(d.see("DP-1", &other), ids(&[1]));
        assert_eq!(d.restore("DP-1", &other), back(&[(1, SHOW)]));
        assert_eq!(d.restore("DP-1", &first), back(&[(1, SHOW)]));
        // A medio cambiar: el escritorio que se ve todavía no es de la actividad actual.
        assert_eq!(d.see("DP-1", &view(7, &[1], &other.kinds())), None);
        assert_eq!(d.see("DP-1", &view(1, &[7], &other.kinds())), ids(&[1]));
        assert_eq!(d.restore("DP-1", &other), back(&[(1, SHOW)]));
    }

    impl View {
        fn kinds(&self) -> Vec<(i64, &str)> {
            self.kinds.iter().map(|(i, k)| (*i, k.as_str())).collect()
        }
    }

    /// C3 del 4.12: después de volver al nuestro, se devuelve lo último que puso la persona.
    #[test]
    fn devuelve_el_ultimo_que_eligio_la_persona() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("state.json");
        let mut d = on_slideshow(&file);
        let ours = view(1, &[1], &[(1, OURS)]);
        assert_eq!(d.restore("DP-1", &ours), back(&[(1, SHOW)]));
        // Pone un color a mano, se suelta, y vuelve al nuestro.
        assert_eq!(d.see("DP-1", &view(1, &[1], &[(1, COLOR)])), ids(&[]));
        d.forget("DP-1");
        let mut d = Desks::load(file, OURS);
        assert_eq!(d.see("DP-1", &ours), ids(&[1]));
        assert_eq!(d.restore("DP-1", &ours), back(&[(1, COLOR)]));
        // En dos actividades, a cada una lo suyo.
        assert_eq!(
            d.see("DP-1", &view(7, &[7], &[(1, OURS), (7, IMAGE)])),
            ids(&[1])
        );
        d.placed("DP-1", &[1, 7].into());
        assert_eq!(
            d.restore("DP-1", &view(7, &[7], &[(1, OURS), (7, OURS)])),
            back(&[(1, COLOR), (7, IMAGE)])
        );
    }

    /// Plasma puede intercambiar los escritorios al desconectar un monitor.
    #[test]
    fn el_escritorio_cambia_de_pantalla() {
        let t = tempfile::tempdir().unwrap();
        let mut d = on_slideshow(&t.path().join("state.json"));
        let kinds = [(1, OURS), (2, COLOR)];
        assert_eq!(d.see("DP-1", &view(2, &[1, 2], &kinds)), ids(&[]));
        assert_eq!(d.see("DP-2", &view(1, &[1, 2], &kinds)), ids(&[1]));
        assert_eq!(
            d.restore("DP-2", &view(1, &[1, 2], &kinds)),
            back(&[(1, SHOW)])
        );
    }

    #[test]
    fn lo_guardado_por_una_version_anterior() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("state.json");
        std::fs::write(&file, r#"{"DP-1":"org.kde.slideshow"}"#).unwrap();
        let mut d = Desks::load(file.clone(), OURS);
        let v = view(1, &[1], &[(1, OURS), (7, OURS)]);
        assert_eq!(d.see("DP-1", &v), ids(&[1]));
        let d = Desks::load(file, OURS);
        // El 7 quedó puesto en otra actividad y nadie lo recordaba.
        assert_eq!(d.restore("DP-1", &v), back(&[(1, SHOW), (7, SHOW)]));
        // Sin nada guardado, el de Plasma por defecto.
        let d = Desks::load(t.path().join("no.json"), OURS);
        assert_eq!(d.restore("DP-9", &v)[&1], PLASMA_DEFAULT);
    }
}
