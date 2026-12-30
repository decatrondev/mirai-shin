//! StatusNotifierItem, el icono que muestran Plasma, Waybar o swaybar. Si no hay quién lo
//! muestre, espera sin gastar: cuando aparece una bandeja, se anota solo.

use crate::link::{End, Link};
use crate::menu::{Ask, Item};
use crate::{ask, Start, PATIENCE};
use ksni::{menu::StandardItem, MenuItem, OfflineReason, ToolTip, TrayMethods};
use std::path::PathBuf;
use tokio::sync::{mpsc, watch};

struct Icon {
    menu: Vec<Item>,
    exe: PathBuf,
    asks: mpsc::UnboundedSender<Ask>,
    visible: watch::Sender<Option<bool>>,
}

impl Icon {
    fn ask(&self, what: Ask) {
        let what = match what {
            Ask::Open(_) => Ask::Open(activation()),
            other => other,
        };
        ask(what, &self.exe, &self.asks);
    }
}

/// El permiso de Wayland para pasar al frente. Plasma lo puede mandar un instante después del
/// clic.
fn activation() -> Option<String> {
    ksni::current_xdg_activation_token().or_else(|| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        ksni::current_xdg_activation_token()
    })
}

impl ksni::Tray for Icon {
    fn id(&self) -> String {
        miraishin_brand::get().app_id.clone()
    }

    fn title(&self) -> String {
        miraishin_brand::get().name.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.title(),
            ..Default::default()
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        macro_rules! drawing {
            ($size:literal) => {
                ksni::Icon {
                    width: $size,
                    height: $size,
                    data: include_bytes!(concat!(env!("OUT_DIR"), "/", $size, ".argb")).to_vec(),
                }
            };
        }
        vec![drawing!(22), drawing!(32), drawing!(48), drawing!(64)]
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.ask(Ask::Open(None));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut out = Vec::new();
        for item in &self.menu {
            if item.apart {
                out.push(MenuItem::Separator);
            }
            let what = item.ask.clone();
            out.push(
                StandardItem {
                    // Un «_» solo marcaría la letra del atajo.
                    label: item.label.replace('_', "__"),
                    enabled: what.is_some(),
                    activate: Box::new(move |icon: &mut Self| {
                        if let Some(what) = what.clone() {
                            icon.ask(what);
                        }
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }
        out
    }

    fn watcher_online(&self) {
        self.visible.send_replace(Some(true));
    }

    fn watcher_offline(&self, _reason: OfflineReason) -> bool {
        self.visible.send_replace(Some(false));
        true
    }
}

pub fn run(start: Start) -> End {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let Ok(runtime) = runtime else {
        return End::Lost;
    };
    runtime.block_on(async move {
        let (asks_tx, asks) = mpsc::unbounded_channel();
        // Si no hay bandeja, `watcher_offline` lo cambia al empezar.
        let (visible_tx, visible) = watch::channel(Some(true));
        let icon = Icon {
            menu: start.known.menu(),
            exe: start.exe,
            asks: asks_tx,
            visible: visible_tx,
        };
        // Sin nombre propio en el bus: el Flatpak necesitaría otro permiso.
        let Ok(handle) = icon
            .disable_dbus_name(true)
            .assume_sni_available(true)
            .spawn()
            .await
        else {
            return End::Lost;
        };
        let (menus, mut changed) = watch::channel(start.known.menu());
        let link = Link {
            endpoint: start.endpoint,
            token: start.token,
            patience: PATIENCE,
            asks,
            visible,
            show: move |known: &crate::menu::Known| {
                menus.send_if_modified(|now| {
                    let new = known.menu();
                    let differs = *now != new;
                    *now = new;
                    differs
                });
            },
        };
        let link = link.run(start.known);
        tokio::pin!(link);
        let end = loop {
            tokio::select! {
                end = &mut link => break end,
                Ok(()) = changed.changed() => {
                    let menu = changed.borrow_and_update().clone();
                    handle.update(|icon| icon.menu = menu).await;
                }
            }
        };
        handle.shutdown().await;
        end
    })
}
