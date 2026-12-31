//! Lo que manda el complemento (`Rules.qml`) sobre las apps abiertas. Puro: se prueba sin Plasma.

use std::collections::{HashMap, HashSet};

use miraishin_core::rules::AppWindow;

/// Una lista de ventanas de verdad no llega ni cerca.
pub const MAX_LEN: usize = 256 * 1024;

/// La versión de Plasma desde la que QML puede llamar por D-Bus.
pub const RULES_SINCE: (u32, u32) = (6, 2);

/// Hay un complemento por monitor: cada uno manda todas las ventanas y cuáles se ven en el suyo.
#[derive(Default)]
pub struct Reports {
    open: Vec<AppWindow>,
    here: HashMap<String, Vec<AppWindow>>,
    /// Monitores sin nuestro fondo o que ya no están: un aviso suyo que llegue tarde no cuenta.
    gone: HashSet<String>,
    /// Lo último que se avisó.
    told: Option<Vec<AppWindow>>,
}

impl Reports {
    /// Anota un aviso. Devuelve la lista nueva si cambió. `token`: el de ahora; lo que venga con
    /// otro es de antes. `None` también si no se entiende.
    pub fn take(&mut self, text: &str, token: &str) -> Option<Vec<AppWindow>> {
        #[derive(Default)]
        struct Entry(String, String, bool);
        if text.len() > MAX_LEN {
            return None;
        }
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        if v["token"].as_str()? != token {
            return None;
        }
        let screen = v["screen"].as_str()?.to_string();
        if self.gone.contains(&screen) {
            return None;
        }
        let entries = |key: &str| -> Option<Vec<Entry>> {
            v[key]
                .as_array()?
                .iter()
                .map(|e| {
                    let e = e.as_array()?;
                    let text = |i: usize| e.get(i)?.as_str().map(str::to_string);
                    let front = e.last()?.as_bool()?;
                    Some(Entry(text(0)?, text(1).unwrap_or_default(), front))
                })
                .collect()
        };
        let window = |outputs: Vec<String>| {
            move |Entry(app, name, front)| AppWindow {
                // Plasma a veces da el archivo `.desktop` y a veces solo el nombre.
                app: app.strip_suffix(".desktop").unwrap_or(&app).to_string(),
                name,
                outputs: outputs.clone(),
                front,
            }
        };
        self.open = entries("open")?.into_iter().map(window(vec![])).collect();
        let here = entries("here")?;
        let here = here.into_iter().map(window(vec![screen.clone()])).collect();
        self.here.insert(screen, here);
        self.news()
    }

    /// Ese monitor va a tener nuestro fondo, o volvió: sus avisos cuentan.
    pub fn expect(&mut self, screen: &str) {
        self.gone.remove(screen);
    }

    /// Ese monitor ya no tiene nuestro fondo o no está: nadie va a corregir lo que dijo. Devuelve
    /// la lista nueva si cambió.
    pub fn forget(&mut self, screen: &str) -> Option<Vec<AppWindow>> {
        self.gone.insert(screen.to_string());
        self.leave(screen)
    }

    /// El complemento se fue de ese monitor. Si vuelve, sus avisos cuentan.
    pub fn leave(&mut self, screen: &str) -> Option<Vec<AppWindow>> {
        self.here.remove(screen)?;
        if self.here.is_empty() {
            // No queda quien avise: lo que diga el próximo es nuevo, aunque sea lo mismo.
            self.open.clear();
            self.told = None;
            return None;
        }
        self.news()
    }

    /// Todo junto, si no es lo último que se avisó.
    fn news(&mut self) -> Option<Vec<AppWindow>> {
        let mut all = self.open.clone();
        all.extend(self.here.values().flatten().cloned());
        all.sort_by(|a, b| {
            (&a.app, &a.outputs, a.front, &a.name).cmp(&(&b.app, &b.outputs, b.front, &b.name))
        });
        if self.told.as_ref() == Some(&all) {
            return None;
        }
        self.told = Some(all.clone());
        Some(all)
    }
}

/// Lo que avisa `Presence.qml`: en qué monitor, y si el complemento apareció o se fue.
pub fn presence(text: &str) -> Option<(String, bool)> {
    if text.len() > MAX_LEN {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    Some((v["screen"].as_str()?.to_string(), v["there"].as_bool()?))
}

/// De `6.4.2`, `(6, 4)`.
pub fn version(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.trim().split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(token: &str, screen: &str, open: &str, here: &str) -> String {
        format!(r#"{{"token":"{token}","screen":"{screen}","open":{open},"here":{here}}}"#)
    }

    #[test]
    fn junta_los_monitores() {
        let mut r = Reports::default();
        let open = r#"[["org.kde.kate.desktop","Kate",true],["steam_app_123","",false]]"#;
        let list = r
            .take(&text("1", "DP-1", open, r#"[["org.kde.kate",true]]"#), "1")
            .unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].app, "org.kde.kate");
        assert_eq!((list[0].name.as_str(), list[0].front), ("Kate", true));
        assert_eq!(list[1].outputs, ["DP-1"]);
        assert!(list[2].outputs.is_empty());
        // El otro monitor suma lo suyo y no borra lo del primero.
        let here = r#"[["steam_app_123",false]]"#;
        let list = r.take(&text("1", "DP-2", open, here), "1").unwrap();
        assert_eq!(list.len(), 4);
        // Lo mismo otra vez no avisa.
        assert!(r.take(&text("1", "DP-2", open, here), "1").is_none());
        // Sin ventanas también es una respuesta.
        let mut r = Reports::default();
        assert_eq!(r.take(&text("1", "DP-1", "[]", "[]"), "1"), Some(vec![]));
    }

    /// F1 de la revisión del PR 13: la app se veía en un monitor que se quedó sin nuestro fondo.
    #[test]
    fn un_monitor_que_se_va_no_deja_su_lista() {
        let calc = r#"[["org.kde.kcalc","KCalc",true]]"#;
        let here = r#"[["org.kde.kcalc",true]]"#;
        let mut r = Reports::default();
        r.take(&text("1", "DP-1", calc, "[]"), "1").unwrap();
        r.take(&text("1", "DP-2", calc, here), "1").unwrap();
        // Se avisa en el momento, sin esperar a otro cambio.
        let list = r.forget("DP-2").unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].outputs.is_empty());
        assert!(r.forget("DP-2").is_none());
        // Un aviso suyo que llega tarde no lo revive.
        assert!(r.take(&text("1", "DP-2", calc, here), "1").is_none());
        // Al cerrar la app no queda nada.
        assert_eq!(r.take(&text("1", "DP-1", "[]", "[]"), "1"), Some(vec![]));
        // Cuando vuelve, cuenta otra vez.
        r.expect("DP-2");
        let list = r.take(&text("1", "DP-2", calc, here), "1").unwrap();
        assert_eq!(list[1].outputs, ["DP-2"]);
        // Cambiar el fondo a mano en Plasma: se despide el complemento.
        assert_eq!(r.leave("DP-2").unwrap().len(), 1);
        assert!(r.take(&text("1", "DP-2", calc, here), "1").is_some());
    }

    /// F2 de la revisión del PR 13: quitar el fondo y ponerlo otra vez con la misma app abierta.
    #[test]
    fn sin_ningun_monitor_lo_mismo_vuelve_a_avisar() {
        let calc = r#"[["org.kde.kcalc","KCalc",true]]"#;
        let same = text("1", "DP-1", calc, r#"[["org.kde.kcalc",true]]"#);
        let mut r = Reports::default();
        let list = r.take(&same, "1").unwrap();
        assert!(r.take(&same, "1").is_none());
        assert!(r.forget("DP-1").is_none());
        r.expect("DP-1");
        assert_eq!(r.take(&same, "1"), Some(list));
    }

    #[test]
    fn lo_que_no_se_entiende_o_es_viejo_no_cuenta() {
        let mut r = Reports::default();
        assert!(r.take(&text("0", "DP-1", "[]", "[]"), "1").is_none());
        for bad in ["", "{}", "[]", r#"{"token":"1"}"#] {
            assert!(r.take(bad, "1").is_none(), "{bad}");
        }
        assert!(r.take(&text("1", "DP-1", "[[1,2]]", "[]"), "1").is_none());
        let long = text("1", &"x".repeat(MAX_LEN), "[]", "[]");
        assert!(r.take(&long, "1").is_none());
    }

    #[test]
    fn el_complemento_aparece_y_se_va() {
        assert_eq!(
            presence(r#"{"screen":"DP-1","there":false}"#),
            Some(("DP-1".into(), false))
        );
        // Una lista de ventanas no es eso.
        assert_eq!(presence(&text("1", "DP-1", "[]", "[]")), None);
        assert_eq!(presence("{"), None);
    }

    #[test]
    fn versiones() {
        assert_eq!(version("6.8.4\n"), Some((6, 8)));
        assert!(version("6.1.5").unwrap() < RULES_SINCE);
        assert!(version("6.10.0").unwrap() >= RULES_SINCE);
        assert_eq!(version("undefined"), None);
    }
}
