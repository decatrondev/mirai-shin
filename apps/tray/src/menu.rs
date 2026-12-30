//! Qué dice el menú según cómo está el daemon. Sin ventanas ni conexión: se prueba solo.

use miraishin_ipc::{OutputsList, StatusResult};
use miraishin_store::Language;
use serde_json::Value;

/// Lo que se puede pedir desde el icono.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Con el permiso de Wayland para pasar al frente, si el clic lo trajo.
    Open(Option<String>),
    Pause,
    Resume,
    Next,
    Quit,
}

/// Un renglón del menú. Sin `ask` es un aviso, y sale gris.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub ask: Option<Ask>,
    /// Va una raya antes.
    pub apart: bool,
}

/// Lo que se sabe del daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub spanish: bool,
    pub outputs: OutputsList,
    /// El programa de la app está junto a este.
    pub app: bool,
}

impl Default for Known {
    fn default() -> Self {
        Self {
            spanish: Language::System.resolve(miraishin_locale::system().as_deref())
                == Language::Es,
            outputs: OutputsList::default(),
            app: false,
        }
    }
}

impl Known {
    pub fn read_language(&mut self, status: &StatusResult) {
        let chosen = status
            .settings
            .as_ref()
            .and_then(|s| Language::parse(&s.language))
            .unwrap_or_default();
        self.spanish = chosen.resolve(miraishin_locale::system().as_deref()) == Language::Es;
    }

    pub fn menu(&self) -> Vec<Item> {
        let texts = texts(self.spanish);
        let t = |key: &str| {
            texts[key]
                .as_str()
                .unwrap_or(key)
                .replace("{{brand}}", &miraishin_brand::get().name)
        };
        let item = |label: String, ask: Option<Ask>| Item {
            label,
            ask,
            apart: false,
        };
        let videos: Vec<_> = self.outputs.items.iter().filter(|o| o.video).collect();
        let by_hand = videos.iter().any(|o| o.paused.as_deref() == Some("manual"));
        let mut menu = vec![item(t("open"), self.app.then_some(Ask::Open(None)))];
        // Pausado por otra cosa: «Reanudar» no lo quita, así que se dice por qué.
        let reason = videos.iter().find_map(|o| o.paused.as_deref());
        if let Some(reason) = reason.filter(|_| !by_hand) {
            let why = texts["reasons"][reason].as_str().unwrap_or(reason);
            menu.push(item(t("paused").replace("{{reason}}", why), None));
        }
        menu.push(if by_hand {
            item(t("resume"), Some(Ask::Resume))
        } else {
            item(t("pause"), (!videos.is_empty()).then_some(Ask::Pause))
        });
        let lists = self.outputs.items.iter().any(|o| o.playlist.is_some());
        menu.push(item(t("next"), lists.then_some(Ask::Next)));
        menu.push(Item {
            apart: true,
            ..item(t("quit"), Some(Ask::Quit))
        });
        menu
    }
}

fn texts(spanish: bool) -> Value {
    let file = if spanish {
        include_str!("../../../packages/i18n/locales/es/native.json")
    } else {
        include_str!("../../../packages/i18n/locales/en/native.json")
    };
    let mut texts: Value = serde_json::from_str(file).unwrap_or_default();
    texts["tray"].take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use miraishin_core::pause::PauseReason;
    use miraishin_ipc::OutputItem;

    fn known(items: Vec<OutputItem>) -> Known {
        Known {
            spanish: true,
            outputs: OutputsList {
                items,
                ..Default::default()
            },
            app: true,
        }
    }

    fn video(paused: Option<&str>) -> OutputItem {
        OutputItem {
            video: true,
            paused: paused.map(Into::into),
            ..Default::default()
        }
    }

    fn asks(k: &Known) -> Vec<Option<Ask>> {
        k.menu().into_iter().map(|i| i.ask).collect()
    }

    #[test]
    fn con_nada_puesto_solo_se_abre_y_se_sale() {
        let mut k = known(vec![OutputItem::default()]);
        let quit = Some(Ask::Quit);
        assert_eq!(asks(&k), [Some(Ask::Open(None)), None, None, quit.clone()]);
        k.app = false;
        assert_eq!(asks(&k), [None, None, None, quit]);
    }

    #[test]
    fn pausar_y_reanudar() {
        let k = known(vec![OutputItem::default(), video(None)]);
        assert_eq!(k.menu()[1].ask, Some(Ask::Pause));
        let k = known(vec![video(Some("battery")), video(Some("manual"))]);
        assert_eq!(k.menu()[1].ask, Some(Ask::Resume));
        assert_eq!(k.menu().len(), 4, "sin aviso: lo pausó la persona");
        // Con batería, pausarlo a mano sigue valiendo para cuando se enchufe.
        let k = known(vec![video(Some("battery"))]);
        let menu = k.menu();
        assert_eq!((menu.len(), &menu[1].ask), (5, &None));
        assert!(menu[1].label.contains("con batería"), "{}", menu[1].label);
        assert_eq!(menu[2].ask, Some(Ask::Pause));
    }

    #[test]
    fn siguiente_solo_con_una_lista_en_uso() {
        let k = known(vec![OutputItem {
            playlist: Some(3),
            ..Default::default()
        }]);
        assert_eq!(k.menu()[2].ask, Some(Ask::Next));
    }

    #[test]
    fn los_dos_idiomas_tienen_todo() {
        for spanish in [true, false] {
            let k = Known {
                spanish,
                ..known(vec![video(Some("battery"))])
            };
            for i in k.menu() {
                assert!(!i.label.contains("{{") && i.label.len() > 3, "{i:?}");
            }
            for r in [
                PauseReason::Sleep,
                PauseReason::Locked,
                PauseReason::ScreenOff,
                PauseReason::Battery,
                PauseReason::Fullscreen,
                PauseReason::Maximized,
            ] {
                assert!(texts(spanish)["reasons"][r.as_str()].is_string(), "{r:?}");
            }
        }
        assert_ne!(texts(true), texts(false));
    }
}
