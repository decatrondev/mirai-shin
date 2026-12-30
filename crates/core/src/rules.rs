//! Reglas por app (fase 4.11): pausar el video, o pasar a la copia liviana, cuando una app
//! elegida está abierta o al frente. Reglas puras: las ventanas entran por parámetro.
//!
//! Los nombres de las apps no van al registro: `Debug` no los muestra, a propósito.

use std::collections::HashMap;
use std::fmt;

/// Lo más que se guarda, para que un archivo de ajustes raro no lo llene todo.
pub const MAX_RULES: usize = 100;
/// Largo máximo del identificador y del nombre de una app.
pub const MAX_TEXT: usize = 200;

macro_rules! choice {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident = $code:literal),+ }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($(#[$vdoc])* $variant),+ }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $code),+ }
            }

            pub fn parse(s: &str) -> Option<Self> {
                match s { $($code => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

choice! {
    /// Cuándo vale una regla.
    When {
        /// Tiene alguna ventana, también minimizada o en otro escritorio virtual.
        Open = "open",
        /// Es la que se está usando.
        Front = "front"
    }
}

choice! {
    /// Qué hace.
    Action {
        Pause = "pause",
        /// La copia de ahorro del video (`copies::CopyTarget::SAVER`).
        Light = "light"
    }
}

choice! {
    /// En qué monitores.
    Place {
        All = "all",
        /// Solo donde se ve la app.
        App = "app"
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct AppRule {
    /// Cómo se reconoce: el nombre del `.exe` en Windows; en Linux, el identificador que da el
    /// escritorio.
    pub app: String,
    /// Cómo se muestra.
    pub name: String,
    pub when: When,
    pub action: Action,
    pub place: Place,
    /// Apagada, se guarda y no hace nada.
    pub on: bool,
}

impl AppRule {
    /// La regla ya limpia, o `None` si el identificador o el nombre no sirven.
    pub fn checked(self) -> Option<Self> {
        let app = self.app.trim().to_string();
        let name = match self.name.trim() {
            "" => app.clone(),
            n => n.to_string(),
        };
        let good = |s: &str| {
            !s.is_empty() && s.chars().count() <= MAX_TEXT && !s.chars().any(char::is_control)
        };
        (good(&app) && good(&name)).then_some(Self { app, name, ..self })
    }
}

impl fmt::Debug for AppRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "AppRule({} {} {} on={})",
            self.when.as_str(),
            self.action.as_str(),
            self.place.as_str(),
            self.on
        )
    }
}

/// Una ventana de otro programa, con lo justo para las reglas. El título no se lee.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct AppWindow {
    pub app: String,
    pub name: String,
    /// Monitores donde se ve. Vacío si está minimizada o en otro escritorio virtual.
    pub outputs: Vec<String>,
    /// Es la que se está usando.
    pub front: bool,
}

impl fmt::Debug for AppWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AppWindow({:?} front={})", self.outputs, self.front)
    }
}

/// La misma app, sin importar las mayúsculas.
pub fn same_app(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Qué reglas valen ahora en un monitor: el nombre de la app de la primera de cada tipo.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Hit {
    pub pause: Option<String>,
    pub light: Option<String>,
}

fn applies(rule: &AppRule, windows: &[AppWindow], output: &str) -> bool {
    rule.on
        && windows.iter().any(|w| {
            same_app(&w.app, &rule.app)
                && (rule.when == When::Open || w.front)
                && (rule.place == Place::All || w.outputs.iter().any(|o| o == output))
        })
}

/// Lo que piden las reglas en cada monitor. Si valen varias del mismo tipo, cuenta la primera de
/// la lista. Devuelve solo los monitores donde vale alguna.
pub fn hits(
    rules: &[AppRule],
    windows: &[AppWindow],
    outputs: impl IntoIterator<Item = String>,
) -> HashMap<String, Hit> {
    outputs
        .into_iter()
        .filter_map(|output| {
            let first = |action: Action| {
                rules
                    .iter()
                    .find(|r| r.action == action && applies(r, windows, &output))
                    .map(|r| r.name.clone())
            };
            let hit = Hit {
                pause: first(Action::Pause),
                light: first(Action::Light),
            };
            (hit != Hit::default()).then_some((output, hit))
        })
        .collect()
}

/// Las apps abiertas para elegir: cada una una vez, por nombre. `(identificador, nombre)`.
pub fn open_apps(windows: &[AppWindow]) -> Vec<(String, String)> {
    let mut apps: Vec<(String, String)> = Vec::new();
    for w in windows {
        if !w.app.is_empty() && !apps.iter().any(|(a, _)| same_app(a, &w.app)) {
            let name = if w.name.is_empty() { &w.app } else { &w.name };
            apps.push((w.app.clone(), name.clone()));
        }
    }
    apps.sort_by_key(|(app, name)| (name.to_lowercase(), app.to_lowercase()));
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(app: &str, when: When, action: Action, place: Place) -> AppRule {
        AppRule {
            app: app.into(),
            name: format!("Nombre de {app}"),
            when,
            action,
            place,
            on: true,
        }
    }

    fn window(app: &str, outputs: &[&str], front: bool) -> AppWindow {
        AppWindow {
            app: app.into(),
            name: String::new(),
            outputs: outputs.iter().map(|o| o.to_string()).collect(),
            front,
        }
    }

    fn on(rules: &[AppRule], windows: &[AppWindow]) -> HashMap<String, Hit> {
        hits(rules, windows, ["A".to_string(), "B".to_string()])
    }

    #[test]
    fn abierta_o_al_frente() {
        let open = [rule("juego.exe", When::Open, Action::Pause, Place::All)];
        assert!(on(&open, &[]).is_empty());
        assert!(on(&open, &[window("otro.exe", &["A"], true)]).is_empty());
        // Minimizada o en otro escritorio virtual también está abierta.
        let hit = on(&open, &[window("Juego.EXE", &[], false)]);
        assert_eq!(hit["A"].pause.as_deref(), Some("Nombre de juego.exe"));
        assert!(hit.contains_key("B"), "vale para todos los monitores");
        let front = [rule("juego.exe", When::Front, Action::Pause, Place::All)];
        assert!(on(&front, &[window("juego.exe", &["A"], false)]).is_empty());
        assert_eq!(on(&front, &[window("juego.exe", &["A"], true)]).len(), 2);
    }

    #[test]
    fn solo_donde_se_ve() {
        let rules = [rule("juego.exe", When::Open, Action::Pause, Place::App)];
        let hit = on(&rules, &[window("juego.exe", &["B"], false)]);
        assert!(hit.contains_key("B") && !hit.contains_key("A"));
        assert!(on(&rules, &[window("juego.exe", &[], false)]).is_empty());
    }

    #[test]
    fn con_varias_cuenta_la_primera() {
        let mut rules = [
            rule("a", When::Open, Action::Light, Place::All),
            rule("b", When::Open, Action::Pause, Place::All),
            rule("a", When::Open, Action::Pause, Place::All),
        ];
        let windows = [window("a", &["A"], true), window("b", &["A"], false)];
        let hit = &on(&rules, &windows)["A"];
        assert_eq!(hit.pause.as_deref(), Some("Nombre de b"));
        assert_eq!(hit.light.as_deref(), Some("Nombre de a"));
        rules[1].on = false;
        let hit = &on(&rules, &windows)["A"];
        assert_eq!(hit.pause.as_deref(), Some("Nombre de a"));
    }

    #[test]
    fn las_abiertas_van_una_vez_y_en_orden() {
        let mut named = window("z.exe", &[], false);
        named.name = "Álbum".into();
        let list = open_apps(&[
            window("b.exe", &["A"], true),
            window("B.exe", &["B"], false),
            named,
            window("", &["A"], false),
        ]);
        assert_eq!(
            list,
            [
                ("b.exe".to_string(), "b.exe".to_string()),
                ("z.exe".to_string(), "Álbum".to_string())
            ]
        );
    }

    #[test]
    fn se_limpia_lo_que_se_guarda() {
        let r = |app: &str, name: &str| {
            AppRule {
                name: name.into(),
                ..rule(app, When::Open, Action::Pause, Place::All)
            }
            .checked()
        };
        assert_eq!(r("  a.exe ", " ").unwrap().name, "a.exe");
        assert_eq!(r(" a.exe ", "A").unwrap().app, "a.exe");
        assert!(r("  ", "A").is_none());
        assert!(r("a\nb", "A").is_none());
        assert!(r(&"x".repeat(MAX_TEXT + 1), "A").is_none());
    }

    #[test]
    fn los_nombres_no_salen_en_el_registro() {
        let r = rule("secreto.exe", When::Open, Action::Pause, Place::All);
        let w = window("secreto.exe", &["A"], true);
        let text = format!("{r:?} {w:?} {:?}", [(r.clone(), w.clone())]);
        assert!(!text.to_lowercase().contains("secreto"), "{text}");
    }

    #[test]
    fn codigos() {
        for w in [When::Open, When::Front] {
            assert_eq!(When::parse(w.as_str()), Some(w));
        }
        for a in [Action::Pause, Action::Light] {
            assert_eq!(Action::parse(a.as_str()), Some(a));
        }
        for p in [Place::All, Place::App] {
            assert_eq!(Place::parse(p.as_str()), Some(p));
        }
        assert_eq!(When::parse("siempre"), None);
    }
}
