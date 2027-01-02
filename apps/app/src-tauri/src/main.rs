//! La app de escritorio (fase 4). Solo ventana: habla con el daemon por `app-bridge` y no
//! toca la base ni los archivos. Al cerrarla, el fondo sigue: lo pone el daemon.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod webview2;

use miraishin_app_bridge::single::{self, Claim};
use miraishin_app_bridge::{
    open_url, start_daemon, Bridge, LaunchError, Notice, State, Timing, IMPORT_EXTENSIONS,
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

/// Si es la primera vez que se abre en este equipo, para la bienvenida.
#[tauri::command]
async fn first_time() -> bool {
    miraishin_app_bridge::first_time()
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

/// Abre el selector para elegir un programa de Windows. Solo se usa su nombre: no se abre ni se lee.
#[tauri::command]
async fn pick_program(window: tauri::WebviewWindow, label: String) -> Option<String> {
    let file = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .add_filter(label, &["exe"])
        .pick_file()
        .await?;
    Some(file.path().to_string_lossy().into_owned())
}

/// Las direcciones de la documentación. La interfaz dice cuál quiere, no a dónde ir: así no puede
/// abrir otra cosa.
fn docs_url(section: &str, language: &str) -> Option<String> {
    let docs: Value = serde_json::from_str(include_str!("../../docs.json")).ok()?;
    let page = docs.get(language)?.get(section)?.as_str()?;
    Some(format!("{}{page}", docs["base"].as_str()?))
}

/// Abre en el navegador la documentación de una sección.
#[tauri::command]
async fn open_docs(section: String, language: String) -> Result<(), String> {
    let url = docs_url(&section, &language).ok_or("unknown_page")?;
    tauri::async_runtime::spawn_blocking(move || open_url(&url))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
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

/// Trae la ventana al frente, también si estaba minimizada. `activation`: el permiso de Wayland;
/// sin él, el escritorio puede dejarla donde está y solo marcarla en la barra de tareas.
fn bring_to_front(app: &tauri::AppHandle, activation: Option<String>) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = handle.get_webview_window("main") else {
            return;
        };
        let _ = window.unminimize();
        let _ = window.show();
        #[cfg(target_os = "linux")]
        if let (Some(token), Ok(gtk)) = (&activation, window.gtk_window()) {
            use gtk::prelude::GtkWindowExt;
            gtk.set_startup_id(token);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = &activation;
        let _ = window.set_focus();
    });
}

/// Windows solo deja que pase al frente quien tiene el clic, que es esta ventana nueva: le cede el
/// permiso a la que ya estaba.
#[cfg(windows)]
fn let_the_other_come_forward() {
    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(process: u32) -> i32;
    }
    const ANY: u32 = u32::MAX;
    // SAFETY: solo recibe un número; si no se puede, no pasa nada.
    unsafe { AllowSetForegroundWindow(ANY) };
}

/// Si ya hay una ventana, la muestra y esta se cierra.
fn only_window() -> Option<miraishin_ipc::Listener> {
    let endpoint = Endpoint::window_for_user().ok()?;
    #[cfg(windows)]
    let_the_other_come_forward();
    let activation = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    let claim = single::claim(&endpoint, activation, single::PATIENCE);
    match tauri::async_runtime::block_on(claim) {
        Claim::First(listener) => Some(listener),
        Claim::Shown => std::process::exit(0),
        Claim::Alone => None,
    }
}

fn main() {
    // En Wayland, el escritorio busca el nombre y el ícono de la ventana en
    // `<app_id>.desktop`, y GTK toma ese `app_id` del nombre del programa.
    #[cfg(target_os = "linux")]
    glib::set_prgname(Some(miraishin_brand::get().app_id.as_str()));

    #[cfg(windows)]
    if webview2::missing() {
        webview2::explain();
        std::process::exit(1);
    }

    let listener = only_window();

    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            daemon_state,
            daemon_call,
            daemon_start,
            daemon_retry,
            first_time,
            pick_files,
            pick_folder,
            pick_program,
            open_docs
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
        .setup(move |app| {
            if let Some(listener) = listener {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(single::listen(listener, move |activation| {
                    bring_to_front(&handle, activation)
                }));
            }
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
    fn solo_se_abre_la_documentacion() {
        let url = super::docs_url("library", "es").unwrap();
        assert!(url.starts_with(&format!("{}/", miraishin_brand::get().repo)));
        assert!(url.contains("docs/es/"));
        assert_eq!(super::docs_url("library", "base"), None);
        assert_eq!(super::docs_url("https://example.com", "es"), None);
    }

    #[test]
    fn el_identificador_es_el_de_la_marca() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], miraishin_brand::get().app_id);
    }
}
