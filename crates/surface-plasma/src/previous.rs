//! Qué tipo de fondo de Plasma se devuelve en cada monitor al quitar el nuestro. Se guarda en
//! disco: hay que poder devolverlo aunque el daemon se haya reiniciado.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::script::PLASMA_DEFAULT;

pub struct Previous {
    file: PathBuf,
    kinds: HashMap<String, String>,
}

impl Previous {
    pub fn load(file: PathBuf) -> Self {
        let kinds = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { file, kinds }
    }

    /// En `output` se vio este tipo de fondo. Si no es el nuestro, es el que hay que devolver:
    /// el último que eligió la persona, no uno más viejo.
    pub fn saw(&mut self, output: &str, kind: &str, ours: &str) {
        let known = self.kinds.get(output).is_some_and(|k| k == kind);
        if kind.is_empty() || kind == ours || known {
            return;
        }
        self.kinds.insert(output.to_string(), kind.to_string());
        self.save();
    }

    /// El que va en `output`; si no se sabe, el de Plasma por defecto.
    pub fn of(&self, output: &str) -> String {
        let kind = self.kinds.get(output).map(String::as_str);
        kind.unwrap_or(PLASMA_DEFAULT).to_string()
    }

    /// Ya se devolvió.
    pub fn done(&mut self, output: &str) {
        if self.kinds.remove(output).is_some() {
            self.save();
        }
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_string(&self.kinds) {
            let _ = std::fs::write(&self.file, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C3 del 4.12: después de «Volver a poner», «Salir» devuelve lo que la persona puso a mano.
    #[test]
    fn devuelve_el_ultimo_que_eligio_la_persona() {
        const OURS: &str = "net.x.Y";
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("state.json");
        let mut p = Previous::load(file.clone());
        assert_eq!(p.of("DP-1"), PLASMA_DEFAULT);
        // Ponemos el nuestro encima de una presentación, y varias veces más.
        p.saw("DP-1", "org.kde.slideshow", OURS);
        p.saw("DP-1", OURS, OURS);
        assert_eq!(p.of("DP-1"), "org.kde.slideshow");
        // La persona pone un color a mano y después vuelve al nuestro.
        p.saw("DP-1", "org.kde.color", OURS);
        p.saw("DP-1", OURS, OURS);
        // También si el daemon se reinició en el medio.
        let mut p = Previous::load(file.clone());
        assert_eq!(p.of("DP-1"), "org.kde.color");
        assert_eq!(p.of("DP-2"), PLASMA_DEFAULT);
        p.done("DP-1");
        assert_eq!(Previous::load(file).of("DP-1"), PLASMA_DEFAULT);
    }
}
