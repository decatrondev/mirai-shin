//! Listas de fondos que cambian solas (fase 4.4). El cambio escribe lo elegido en la biblioteca,
//! como si lo hubiera puesto la persona, y el hilo del fondo lo muestra. Sigue con la app
//! cerrada, y si el equipo se apagó retoma donde quedó.
//!
//! Mientras nadie ve la pantalla (bloqueada, apagada, suspendida o desconectada) no se cambia:
//! sería gastar para nada. Al volver, cambia si ya tocaba.

use std::collections::HashSet;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use miraishin_core::playlist::{self, Item, Now, Step};
use miraishin_ipc::{
    codes, events, Event, PlaylistAddParams, PlaylistCreateParams, PlaylistInfo,
    PlaylistUpdateParams, PlaylistUseInfo, PlaylistsList, RpcError,
};
use miraishin_store::{Assignment, Library, Playlist, PlaylistUse, ALL_OUTPUTS};
use serde_json::json;
use tokio::sync::{broadcast, Notify};

use crate::display::Display;
use crate::internal;

/// Lo más que se duerme de una vez: si se cambia la hora del equipo, se nota a tiempo.
const MAX_SLEEP: Duration = Duration::from_secs(10 * 60);

#[derive(Clone)]
pub struct Playlists {
    library: Arc<Mutex<Library>>,
    display: Display,
    events: broadcast::Sender<Event>,
    wake: Arc<Notify>,
}

impl Playlists {
    pub fn new(
        library: Arc<Mutex<Library>>,
        display: Display,
        events: broadcast::Sender<Event>,
    ) -> Self {
        Self {
            library,
            display,
            events,
            wake: Arc::new(Notify::new()),
        }
    }

    /// Cambia los fondos cuando toca. Termina cuando se cierra el hilo del fondo.
    pub async fn run(self) {
        let mut watched = self.display.watched();
        loop {
            let seen_by: Vec<String> = watched.borrow_and_update().clone();
            let wait = match self.turn_due(&seen_by, Utc::now()) {
                Ok(w) => w,
                Err(e) => {
                    tracing::error!(error = %e, "could not change the playlist wallpaper");
                    Some(MAX_SLEEP)
                }
            };
            let sleep = async {
                match wait {
                    Some(w) => tokio::time::sleep(w.min(MAX_SLEEP)).await,
                    // Ninguna lista en uso, o nadie mira: no hay nada que esperar.
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = sleep => {}
                () = self.wake.notified() => {}
                r = watched.changed() => if r.is_err() { return },
            }
        }
    }

    /// Hace los cambios que ya tocan y dice cuánto falta para el próximo.
    fn turn_due(
        &self,
        watched: &[String],
        now: DateTime<Utc>,
    ) -> Result<Option<Duration>, miraishin_store::library::StoreError> {
        let mut wait: Option<Duration> = None;
        let mut turned = false;
        {
            let mut lib = self.lock();
            let uses = lib.playlist_uses()?;
            if uses.is_empty() {
                return Ok(None);
            }
            let state = State::read(&lib)?;
            for u in uses {
                let Some(list) = state.lists.iter().find(|l| l.id == u.playlist) else {
                    continue;
                };
                if !state.is_watched(&u, watched) {
                    continue;
                }
                let next = match state.step(list, &u, now, random()) {
                    Step::Wait(left) => left,
                    Step::Stay => continue,
                    Step::Show(turn) => {
                        lib.turn(&u.output, &turn.folder, &turn.seen, now)?;
                        tracing::info!(output = %u.output, playlist = u.playlist,
                            folder = %turn.folder, "playlist turn");
                        turned = true;
                        Duration::from_secs(list.every_secs)
                    }
                };
                wait = Some(wait.map_or(next, |w| w.min(next)));
            }
        }
        if turned {
            self.display.apply_nowait();
            self.announce();
        }
        Ok(wait)
    }

    pub fn list(&self) -> Result<PlaylistsList, RpcError> {
        let watched = self.display.watched().borrow().clone();
        let now = Utc::now();
        let lib = self.lock();
        let uses = lib.playlist_uses().map_err(internal)?;
        let state = State::read(&lib).map_err(internal)?;
        let items = state
            .lists
            .iter()
            .map(|list| PlaylistInfo {
                id: list.id,
                name: list.name.clone(),
                every_secs: list.every_secs,
                shuffle: list.shuffle,
                folders: list.folders.clone(),
                uses: uses
                    .iter()
                    .filter(|u| u.playlist == list.id)
                    .map(|u| state.use_info(list, u, &watched, now))
                    .collect(),
            })
            .collect();
        Ok(PlaylistsList { items })
    }

    fn info(&self, id: i64) -> Result<PlaylistInfo, RpcError> {
        let list = self.list()?;
        let found = list.items.into_iter().find(|l| l.id == id);
        found.ok_or_else(|| RpcError::new(codes::PLAYLIST_NOT_FOUND))
    }

    pub fn create(&self, p: PlaylistCreateParams) -> Result<PlaylistInfo, RpcError> {
        let name = good_name(&p.name)?;
        let id = {
            let mut lib = self.lock();
            if lib.playlists().map_err(internal)?.len() >= playlist::MAX_PLAYLISTS {
                return Err(RpcError::new(codes::PLAYLIST_LIMIT));
            }
            let folders = good_folders(&lib, p.folders, &[])?;
            let now = Utc::now();
            let id = lib
                .create_playlist(&name, playlist::EVERY_DEFAULT, now)
                .map_err(internal)?;
            let list = Playlist {
                id,
                name,
                every_secs: playlist::EVERY_DEFAULT,
                shuffle: false,
                folders,
            };
            lib.save_playlist(&list, now).map_err(internal)?;
            id
        };
        self.changed();
        self.info(id)
    }

    /// Un valor que no sirve no cambia nada.
    pub fn update(&self, p: PlaylistUpdateParams) -> Result<PlaylistInfo, RpcError> {
        self.edit(p.id, |lib, list| {
            if let Some(name) = &p.name {
                list.name = good_name(name)?;
            }
            if let Some(secs) = p.every_secs {
                list.every_secs = playlist::check_every(secs)
                    .ok_or_else(|| RpcError::new(codes::OUT_OF_RANGE))?;
            }
            if let Some(shuffle) = p.shuffle {
                list.shuffle = shuffle;
            }
            if let Some(folders) = p.folders {
                list.folders = good_folders(lib, folders, &list.folders)?;
            }
            Ok(())
        })
    }

    pub fn add(&self, p: PlaylistAddParams) -> Result<PlaylistInfo, RpcError> {
        self.edit(p.id, |lib, list| {
            let mut folders = list.folders.clone();
            folders.push(p.folder);
            list.folders = good_folders(lib, folders, &list.folders)?;
            Ok(())
        })
    }

    fn edit(
        &self,
        id: i64,
        change: impl FnOnce(&Library, &mut Playlist) -> Result<(), RpcError>,
    ) -> Result<PlaylistInfo, RpcError> {
        {
            let mut lib = self.lock();
            let mut list = find(&lib, id)?;
            change(&lib, &mut list)?;
            lib.save_playlist(&list, Utc::now()).map_err(internal)?;
        }
        self.changed();
        self.info(id)
    }

    pub fn delete(&self, id: i64) -> Result<(), RpcError> {
        if !self.lock().delete_playlist(id).map_err(internal)? {
            return Err(RpcError::new(codes::PLAYLIST_NOT_FOUND));
        }
        self.changed();
        Ok(())
    }

    /// Empieza a usar la lista en `output`, desde el primero (o uno al azar).
    pub async fn play(&self, id: i64, output: &str, mode: &str) -> Result<(), RpcError> {
        {
            let mut lib = self.lock();
            let list = find(&lib, id)?;
            let playable = playable(&lib).map_err(internal)?;
            let items = items(&list, &playable);
            let first = playlist::next(&Now {
                items: &items,
                every: Duration::ZERO,
                shuffle: list.shuffle,
                current: None,
                elapsed: None,
                seen: &[],
                random: random(),
            })
            .ok_or_else(|| RpcError::new(codes::PLAYLIST_EMPTY))?;
            lib.play(output, id, &first.folder, mode, &first.seen, Utc::now())
                .map_err(internal)?;
        }
        tracing::info!(output, playlist = id, "playlist in use");
        self.display.apply().await;
        self.changed();
        Ok(())
    }

    /// Pasa al siguiente donde haya una lista en uso, sin esperar su turno; el tiempo vuelve a
    /// empezar. Con varias listas, avanzan todas.
    pub async fn next(&self) -> Result<(), RpcError> {
        {
            let mut lib = self.lock();
            let uses = lib.playlist_uses().map_err(internal)?;
            if uses.is_empty() {
                return Err(RpcError::new(codes::PLAYLIST_NOT_IN_USE));
            }
            let state = State::read(&lib).map_err(internal)?;
            let now = Utc::now();
            let mut turned = false;
            for u in uses {
                let Some(list) = state.lists.iter().find(|l| l.id == u.playlist) else {
                    continue;
                };
                let items = items(list, &state.playable);
                if let Some(turn) = playlist::next(&state.now(list, &items, &u, now, random())) {
                    lib.turn(&u.output, &turn.folder, &turn.seen, now)
                        .map_err(internal)?;
                    tracing::info!(output = %u.output, playlist = u.playlist,
                        folder = %turn.folder, "playlist turn by hand");
                    turned = true;
                }
            }
            if !turned {
                return Err(RpcError::new(codes::PLAYLIST_NO_OTHER));
            }
        }
        self.display.apply().await;
        self.changed();
        Ok(())
    }

    /// En un monitor o en todos; con `only` y todos, solo donde se use esa lista.
    pub fn stop(&self, output: &str, only: Option<i64>) -> Result<(), RpcError> {
        let mut lib = self.lock();
        match only {
            Some(id) if output == ALL_OUTPUTS => lib.stop_using(id),
            _ => lib.stop_playlist(output, Utc::now()),
        }
        .map_err(internal)?;
        drop(lib);
        self.changed();
        Ok(())
    }

    /// Un fondo que se quitó de la biblioteca sale de las listas.
    pub fn forget(&self, folder: &str) {
        match self.lock().forget_in_playlists(folder) {
            Ok(false) => {}
            Ok(true) => self.changed(),
            Err(e) => tracing::warn!(error = %e, "could not update the playlists"),
        }
    }

    /// Cambió algo que decide qué toca: lo elegido, una lista o la biblioteca.
    pub fn changed(&self) {
        self.wake.notify_one();
        self.announce();
    }

    fn announce(&self) {
        let _ = self
            .events
            .send(Event::new(events::PLAYLISTS_CHANGED, json!({})));
    }

    fn lock(&self) -> MutexGuard<'_, Library> {
        self.library.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Lo que hace falta para saber qué toca en cada monitor.
struct State {
    lists: Vec<Playlist>,
    playable: HashSet<String>,
    assignments: Vec<Assignment>,
}

impl State {
    fn read(lib: &Library) -> Result<Self, miraishin_store::library::StoreError> {
        Ok(Self {
            lists: lib.playlists()?,
            playable: playable(lib)?,
            assignments: lib.assignments()?,
        })
    }

    /// ¿Alguien ve lo que cambia esta lista? La de todos no cuenta en los monitores que tienen
    /// lo suyo.
    fn is_watched(&self, u: &PlaylistUse, watched: &[String]) -> bool {
        if u.output == ALL_OUTPUTS {
            watched
                .iter()
                .any(|w| !self.assignments.iter().any(|a| a.output == *w))
        } else {
            watched.contains(&u.output)
        }
    }

    fn step(&self, list: &Playlist, u: &PlaylistUse, now: DateTime<Utc>, random: u64) -> Step {
        let items = items(list, &self.playable);
        playlist::step(&self.now(list, &items, u, now, random))
    }

    fn now<'a>(
        &'a self,
        list: &Playlist,
        items: &'a [Item<'a>],
        u: &'a PlaylistUse,
        now: DateTime<Utc>,
        random: u64,
    ) -> Now<'a> {
        Now {
            items,
            every: Duration::from_secs(list.every_secs),
            shuffle: list.shuffle,
            current: self
                .assignments
                .iter()
                .find(|a| a.output == u.output)
                .and_then(|a| a.folder.as_deref()),
            elapsed: (now - u.changed_at).to_std().ok(),
            seen: &u.seen,
            random,
        }
    }

    fn use_info(
        &self,
        list: &Playlist,
        u: &PlaylistUse,
        watched: &[String],
        now: DateTime<Utc>,
    ) -> PlaylistUseInfo {
        let left = match self.step(list, u, now, 0) {
            Step::Wait(left) => Some(left),
            Step::Show(_) => Some(Duration::ZERO),
            Step::Stay => None,
        };
        let waiting = left.is_some() && !self.is_watched(u, watched);
        PlaylistUseInfo {
            output: Some(u.output.clone()).filter(|o| o != ALL_OUTPUTS),
            next_at: left
                .filter(|_| !waiting)
                .map(|l| (now + l).to_rfc3339_opts(SecondsFormat::Secs, true)),
            waiting,
        }
    }
}

/// Carpetas de la biblioteca que se pueden mostrar.
fn playable(lib: &Library) -> Result<HashSet<String>, miraishin_store::library::StoreError> {
    Ok(lib
        .list()?
        .into_iter()
        .filter(|r| r.valid && matches!(r.kind.as_deref(), Some("image" | "video")))
        .map(|r| r.folder)
        .collect())
}

fn items<'a>(list: &'a Playlist, playable: &HashSet<String>) -> Vec<Item<'a>> {
    list.folders
        .iter()
        .map(|f| Item {
            folder: f,
            playable: playable.contains(f),
        })
        .collect()
}

fn find(lib: &Library, id: i64) -> Result<Playlist, RpcError> {
    lib.playlist(id)
        .map_err(internal)?
        .ok_or_else(|| RpcError::new(codes::PLAYLIST_NOT_FOUND))
}

fn good_name(name: &str) -> Result<String, RpcError> {
    playlist::check_name(name).ok_or_else(|| RpcError::new(codes::PLAYLIST_BAD_NAME))
}

/// Sin repetidos. Solo carpetas de la biblioteca, o que ya estaban en la lista aunque ahora
/// falten (un disco sin conectar).
fn good_folders(
    lib: &Library,
    folders: Vec<String>,
    before: &[String],
) -> Result<Vec<String>, RpcError> {
    let known: HashSet<String> = lib
        .list()
        .map_err(internal)?
        .into_iter()
        .map(|r| r.folder)
        .collect();
    let mut out: Vec<String> = Vec::with_capacity(folders.len());
    let mut taken = HashSet::new();
    for f in folders {
        if !known.contains(&f) && !before.contains(&f) {
            return Err(RpcError::new(codes::WALLPAPER_NOT_FOUND));
        }
        if taken.insert(f.clone()) {
            out.push(f);
        }
    }
    if out.len() > playlist::MAX_ITEMS {
        return Err(RpcError::new(codes::PLAYLIST_LIMIT));
    }
    Ok(out)
}

/// Un número cualquiera: la semilla que la biblioteca estándar toma del sistema.
fn random() -> u64 {
    RandomState::new().build_hasher().finish()
}
