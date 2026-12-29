//! La app de escritorio (fase 4). Solo ventana: habla con el daemon por `app-bridge` y no
//! toca la base ni los archivos. Al cerrarla, el fondo sigue: lo pone el daemon.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use miraishin_app_bridge::{
    start_daemon, Bridge, LaunchError, Notice, State, Timing, IMPORT_EXTENSIONS,
};
use miraishin_ipc::Endpoint;
use serde_json::{json, Value};
use std::path::PathBuf;
use tauri::webview::Color;
use tauri::{DragDropEvent, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// Avisos hacia la interfaz (`src/backend.ts`).
const EVENT_STATE: &str = "daemon-state";
const EVENT_DAEMON: &str = "daemon-event";
const EVENT_FILES: &str = "files-dragged";

#[tauri::command]
fn daemon_state(bridge: tauri::State<'_, Bridge>) -> State {
    bridge.state()
}

#[tauri::command]
async fn daemon_call(
    bridge: tauri::State<'_, Bridge>,
    method: String,
    params: Option<Value>,
) -> Result<Value, String> {
    bridge.call(&method, params.unwrap_or_default()).await
}

/// Enciende el daemon que vino con la app. La conexión llega sola por `daemon-state`.
#[tauri::command]
async fn daemon_start(bridge: tauri::State<'_, Bridge>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|_| LaunchError::Failed.code())?;
    start_daemon(&exe).map_err(LaunchError::code)?;
    bridge.retry().await;
    Ok(())
}

#[tauri::command]
async fn daemon_retry(bridge: tauri::State<'_, Bridge>) -> Result<(), String> {
    bridge.retry().await;
    Ok(())
}

/// Abre el selector de archivos del sistema. Vacío si la persona lo cierra sin elegir.
/// `label` es el nombre del filtro, ya traducido.
#[tauri::command]
async fn pick_files(window: tauri::WebviewWindow, label: String) -> Vec<PathBuf> {
    let mut extensions: Vec<String> = IMPORT_EXTENSIONS.iter().map(|e| e.to_string()).collect();
    // El selector de Linux distingue mayúsculas: `FOTO.JPG` también cuenta.
    if cfg!(target_os = "linux") {
        extensions.extend(IMPORT_EXTENSIONS.iter().map(|e| e.to_uppercase()));
    }
    rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .add_filter(label, &extensions)
        .pick_files()
        .await
        .unwrap_or_default()
        .iter()
        .map(|f| f.path().to_path_buf())
        .collect()
}

/// Abre el selector de carpetas del sistema. `None` si la persona lo cierra sin elegir.
#[tauri::command]
async fn pick_folder(window: tauri::WebviewWindow) -> Option<String> {
    let folder = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .pick_folder()
        .await?;
    // Una ruta que no es texto no se puede guardar: el daemon no la encuentra y lo dice.
    Some(folder.path().to_string_lossy().into_owned())
}

/// Archivos que se arrastran sobre la ventana: la interfaz lo muestra y los importa al soltar.
fn dragged(event: &DragDropEvent) -> Option<Value> {
    Some(match event {
        DragDropEvent::Enter { .. } => json!({ "state": "over", "paths": [] }),
        DragDropEvent::Drop { paths, .. } => json!({ "state": "drop", "paths": paths }),
        DragDropEvent::Leave => json!({ "state": "leave", "paths": [] }),
        _ => return None,
    })
}

fn main() {
    // En Wayland, el escritorio busca el nombre y el ícono de la ventana en
    // `<app_id>.desktop`, y GTK toma ese `app_id` del nombre del programa.
    #[cfg(target_os = "linux")]
    glib::set_prgname(Some(miraishin_brand::get().app_id.as_str()));

    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            daemon_state,
            daemon_call,
            daemon_start,
            daemon_retry,
            pick_files,
            pick_folder
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::DragDrop(event) => {
                if let Some(data) = dragged(event) {
                    let _ = window.emit(EVENT_FILES, data);
                }
            }
            // WebView2 no se entera de que la ventana está minimizada: seguiría dibujando y
            // midiendo el consumo sin que nadie lo vea.
            #[cfg(windows)]
            WindowEvent::Resized(_) => {
                if let Some(view) = window.get_webview_window(window.label()) {
                    let view: &tauri::Webview = view.as_ref();
                    let _ = match window.is_minimized() {
                        Ok(true) => view.hide(),
                        _ => view.show(),
                    };
                }
            }
            _ => {}
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let (bridge, link) = Bridge::new(
                Endpoint::default_for_user()?,
                Timing::default(),
                move |notice| {
                    // Falla solo si la ventana ya se cerró: no hay a quién avisar.
                    let _ = match notice {
                        Notice::State(s) => handle.emit(EVENT_STATE, s),
                        Notice::Event(e) => handle.emit(EVENT_DAEMON, e),
                    };
                },
            );
            app.manage(bridge);
            tauri::async_runtime::spawn(link);

            // La ventana se arma aquí y no en `tauri.conf.json` porque su título sale de
            // `brand.json`. Sin el marco del sistema: lo dibuja la interfaz.
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title(&miraishin_brand::get().name)
                .inner_size(1300.0, 860.0)
                .min_inner_size(720.0, 480.0)
                .decorations(false)
                // El color de la ventana, para que no destelle en blanco al abrir.
                .background_color(Color(29, 32, 38, 255))
                .center()
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(e) = app {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn el_identificador_es_el_de_la_marca() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], miraishin_brand::get().app_id);
    }
}
