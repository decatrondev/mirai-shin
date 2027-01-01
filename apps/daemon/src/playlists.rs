//! Listas de fondos que cambian solas (fase 4.4). El cambio escribe lo elegido en la biblioteca,
//! como si lo hubiera puesto la persona, y el hilo del fondo lo muestra. Sigue con la app
//! cerrada, y si el equipo se apagó retoma donde quedó.
//!
//! Mientras nadie ve la pantalla (bloqueada, apagada, suspendida o desconectada) no se cambia:
//! sería gastar para nada. Al volver, cambia si ya tocaba.
//!
//! Por hora del día (fase 4.12), la lista tiene franjas: al empezar una se pone el suyo, y dentro
//! de ella cambian con el tiempo y el orden de la lista. Si se perdieron varias, al volver va
//! directo a la de ahora.

use std::collections::HashSet;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Local, SecondsFormat, TimeZone, Utc};
use miraishin_core::playlist::{self, Item, Now, Step, Turn};
use miraishin_ipc::{
    codes, events, Event, PlaylistAddParams, PlaylistCreateParams, PlaylistInfo,
    PlaylistNextParams, PlaylistSlot, PlaylistUpdateParams, PlaylistUseInfo, PlaylistsList,
    RpcError,
};
use miraishin_store::library::StoreError;
use miraishin_store::{Assignment, Library, Playlist, PlaylistUse, Slot, ALL_OUTPUTS};
use serde_json::json;
use tokio::sync::{broadcast, Notify};

use crate::display::Display;
use crate::{hours, internal};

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
        let mut running = Vec::new();
        loop {
            let seen_by: Vec<String> = watched.borrow_and_update().clone();
            let done = advance(&mut self.lock(), &Local, Some(&seen_by), Utc::now());
            let wait = match done {
                Ok(done) => {
                    if done.turned {
                        self.display.apply_nowait();
                    }
                    // Una franja vacía no cambia el fondo, pero sí lo que dicen la app y la bandeja.
                    if done.turned || done.running != running {
                        self.announce();
                    }
                    running = done.running;
                    done.wait
                }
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

    /// El equipo despertó: se mira ya qué toca. Mientras dormía, la espera pudo no correr.
    pub fn awake(&self) {
        self.wake.notify_one();
    }

    pub fn list(&self) -> Result<PlaylistsList, RpcError> {
        let watched = self.display.watched().borrow().clone();
        let now = Utc::now();
        let lib = self.lock();
        let uses = lib.playlist_uses().map_err(internal)?;
        let state = State::read(&lib, &Local).map_err(internal)?;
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
                by_hour: list.by_hour,
                slots: list.slots.iter().map(slot_info).collect(),
                slot_now: state.slot(list, now).map(|s| s.id),
                slot_ends_at: state.next_slot(list, now).map(|(at, _)| stamp(at)),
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
                folders,
                ..Playlist::default()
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
                if list.by_hour {
                    fit_slots(list);
                }
            }
            let hours = p.by_hour == Some(true) && !list.by_hour;
            if hours && p.slots.is_none() {
                fit_slots(list);
            }
            if let Some(slots) = p.slots {
                list.slots = good_slots(lib, slots, list)?;
                join_slots(list)?;
            }
            if hours {
                place_rest(list);
            }
            list.by_hour = p.by_hour.unwrap_or(list.by_hour);
            join_slots(list)
        })
    }

    pub fn add(&self, p: PlaylistAddParams) -> Result<PlaylistInfo, RpcError> {
        self.edit(p.id, |lib, list| {
            let mut folders = list.folders.clone();
            folders.push(p.folder.clone());
            list.folders = good_folders(lib, folders, &list.folders)?;
            if !list.by_hour {
                return Ok(());
            }
            let slot = match p.slot {
                Some(id) => list.slots.iter_mut().find(|s| s.id == id),
                None => list.slots.first_mut(),
            }
            .ok_or_else(|| RpcError::new(codes::PLAYLIST_NOT_FOUND))?;
            if !slot.folders.contains(&p.folder) {
                slot.folders.push(p.folder);
            }
            join_slots(list)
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

    /// Empieza a usar la lista en `output`, desde el primero (o uno al azar). Por hora del día,
    /// el de la franja de ahora; si está vacía, el de la última que tenga algo: es el que se
    /// estaría viendo.
    pub async fn play(&self, id: i64, output: &str, mode: &str) -> Result<(), RpcError> {
        {
            let mut lib = self.lock();
            let list = find(&lib, id)?;
            let playable = playable(&lib).map_err(internal)?;
            let now = Utc::now();
            let first = |folders: &[String]| {
                playlist::next(&Now {
                    items: &items(folders, &playable),
                    every: Duration::ZERO,
                    shuffle: list.shuffle,
                    current: None,
                    elapsed: None,
                    seen: &[],
                    random: random(),
                })
            };
            let found = if list.by_hour {
                let (today, yesterday) = list.slots.split_at(slot_index(&list, &Local, now) + 1);
                let mut back = today.iter().rev().chain(yesterday.iter().rev());
                back.find_map(|s| Some((first(&s.folders)?, Some(s.id))))
            } else {
                first(&list.folders).map(|t| (t, None))
            };
            let (turn, slot) = found.ok_or_else(|| RpcError::new(codes::PLAYLIST_EMPTY))?;
            lib.play(output, id, &turn.folder, mode, &turn.seen, now)
                .map_err(internal)?;
            if let Some(slot) = slot {
                lib.slot_turn(output, slot, &turn.folder, &turn.seen)
                    .map_err(internal)?;
            }
        }
        tracing::info!(output, playlist = id, "playlist in use");
        self.display.apply().await;
        self.changed();
        Ok(())
    }

    /// Pasa al siguiente donde haya una lista en uso, sin esperar su turno; el tiempo vuelve a
    /// empezar. Sin decir cuál, avanzan todas. Por hora del día, dentro de la franja de ahora.
    pub async fn next(&self, p: PlaylistNextParams) -> Result<(), RpcError> {
        next(&mut self.lock(), &Local, &p, Utc::now())?;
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

#[derive(Debug, Default, PartialEq)]
struct Advanced {
    turned: bool,
    /// Cuánto falta para volver a mirar. `None`: no hay nada que esperar.
    wait: Option<Duration>,
    /// La franja de ahora de cada lista en uso.
    running: Vec<(i64, i64)>,
}

/// Hace los cambios que ya tocan. Sin `watched` (al arrancar, todavía sin monitores) solo pone al
/// día las listas por hora.
fn advance<Z: TimeZone>(
    lib: &mut Library,
    zone: &Z,
    watched: Option<&[String]>,
    now: DateTime<Utc>,
) -> Result<Advanced, StoreError> {
    let mut done = Advanced::default();
    let uses = lib.playlist_uses()?;
    if uses.is_empty() {
        return Ok(done);
    }
    let state = State::read(lib, zone)?;
    for u in uses {
        let Some(list) = state.lists.iter().find(|l| l.id == u.playlist) else {
            continue;
        };
        let slot = state.slot(list, now);
        done.running.extend(slot.map(|s| (list.id, s.id)));
        let skip = match watched {
            Some(watched) => !state.is_watched(&u, watched),
            None => slot.is_none_or(|s| is_running(&u, s)),
        };
        if skip {
            continue;
        }
        let mut left = match state.step(list, &u, now, random()) {
            Step::Wait(left) => Some(left),
            Step::Stay => None,
            Step::Show(turn) => {
                lib.turn(&u.output, &turn.folder, &turn.seen, now)?;
                if let Some(s) = slot {
                    lib.slot_turn(&u.output, s.id, &turn.folder, &turn.seen)?;
                }
                tracing::info!(output = %u.output, playlist = u.playlist,
                    slot = slot.map(|s| s.start), folder = %turn.folder, "playlist turn");
                done.turned = true;
                Some(Duration::from_secs(list.every_secs))
            }
        };
        if let Some((at, _)) = state.next_slot(list, now) {
            let change = until(at, now);
            left = Some(left.map_or(change, |l| l.min(change)));
        }
        done.wait = done.wait.into_iter().chain(left).min();
    }
    Ok(done)
}

/// Al arrancar, antes de mostrar nada: que no aparezca primero el fondo de otra hora.
pub fn catch_up(lib: &mut Library) {
    if let Err(e) = advance(lib, &Local, None, Utc::now()) {
        tracing::warn!(error = %e, "could not bring the playlists up to date");
    }
}

fn next<Z: TimeZone>(
    lib: &mut Library,
    zone: &Z,
    p: &PlaylistNextParams,
    now: DateTime<Utc>,
) -> Result<(), RpcError> {
    let state = State::read(lib, zone).map_err(internal)?;
    let mut uses = lib.playlist_uses().map_err(internal)?;
    if let Some(output) = &p.output {
        // Sin nada propio, sigue la de todos.
        let own = state.assignments.iter().any(|a| a.output == *output);
        let from = if own { output } else { ALL_OUTPUTS };
        uses.retain(|u| u.output == from);
    }
    uses.retain(|u| p.id.is_none_or(|id| u.playlist == id));
    if uses.is_empty() {
        return Err(RpcError::new(codes::PLAYLIST_NOT_IN_USE));
    }
    let mut turned = false;
    for u in uses {
        let Some(list) = state.lists.iter().find(|l| l.id == u.playlist) else {
            continue;
        };
        let Some(turn) = state.next(list, &u, now, random()) else {
            continue;
        };
        lib.turn(&u.output, &turn.folder, &turn.seen, now)
            .map_err(internal)?;
        if let Some(s) = state.slot(list, now) {
            lib.slot_turn(&u.output, s.id, &turn.folder, &turn.seen)
                .map_err(internal)?;
        }
        tracing::info!(output = %u.output, playlist = u.playlist,
            folder = %turn.folder, "playlist turn by hand");
        turned = true;
    }
    if turned {
        Ok(())
    } else {
        Err(RpcError::new(codes::PLAYLIST_NO_OTHER))
    }
}

/// La franja ya puso su fondo en ese monitor.
fn is_running(u: &PlaylistUse, slot: &Slot) -> bool {
    u.slots.iter().any(|t| t.running && t.slot == slot.id)
}

fn until(at: DateTime<Utc>, now: DateTime<Utc>) -> Duration {
    (at - now).to_std().unwrap_or_default()
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Lo que hace falta para saber qué toca en cada monitor.
struct State<'z, Z> {
    zone: &'z Z,
    lists: Vec<Playlist>,
    playable: HashSet<String>,
    assignments: Vec<Assignment>,
}

impl<'z, Z: TimeZone> State<'z, Z> {
    fn read(lib: &Library, zone: &'z Z) -> Result<Self, StoreError> {
        Ok(Self {
            zone,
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

    /// La franja de ahora, si la lista va por hora.
    fn slot<'l>(&self, list: &'l Playlist, now: DateTime<Utc>) -> Option<&'l Slot> {
        list.by_hour
            .then(|| list.slots.get(slot_index(list, self.zone, now)))?
    }

    /// La que sigue, y cuándo empieza.
    fn next_slot<'l>(
        &self,
        list: &'l Playlist,
        now: DateTime<Utc>,
    ) -> Option<(DateTime<Utc>, &'l Slot)> {
        if !list.by_hour {
            return None;
        }
        let (at, i) = hours::next_slot(self.zone, &starts(list), now)?;
        Some((at, &list.slots[i]))
    }

    fn step(&self, list: &Playlist, u: &PlaylistUse, now: DateTime<Utc>, random: u64) -> Step {
        match self.slot(list, now) {
            Some(slot) if !is_running(u, slot) => self
                .enter(list, slot, u, now, random)
                .map_or(Step::Stay, Step::Show),
            slot => {
                let items = items(slot.map_or(&list.folders, |s| &s.folders), &self.playable);
                playlist::step(&self.now(list, &items, u, now, random))
            }
        }
    }

    /// Con qué empieza una franja. Si el monitor no viene de otra (la lista se acaba de pasar a
    /// horas, o se volvió a ella), el que se ve se queda si es de esta.
    fn enter(
        &self,
        list: &Playlist,
        slot: &Slot,
        u: &PlaylistUse,
        now: DateTime<Utc>,
        random: u64,
    ) -> Option<Turn> {
        let items = items(&slot.folders, &self.playable);
        let before = u.slots.iter().find(|t| t.slot == slot.id);
        let now = Now {
            seen: before.map_or(&[], |t| &t.seen),
            ..self.now(list, &items, u, now, random)
        };
        let keep = !u.slots.iter().any(|t| t.running);
        playlist::enter(&now, before.map(|t| t.folder.as_str()), keep)
    }

    /// El siguiente a mano.
    fn next(
        &self,
        list: &Playlist,
        u: &PlaylistUse,
        now: DateTime<Utc>,
        random: u64,
    ) -> Option<Turn> {
        let slot = self.slot(list, now);
        let items = items(slot.map_or(&list.folders, |s| &s.folders), &self.playable);
        let state = self.now(list, &items, u, now, random);
        // Todavía no empezó la franja: el suyo, si no es el que ya se ve.
        slot.filter(|s| !is_running(u, s))
            .and_then(|s| self.enter(list, s, u, now, random))
            .filter(|t| Some(t.folder.as_str()) != state.current)
            .or_else(|| playlist::next(&state))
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
            current: self.current(u),
            elapsed: (now - u.changed_at).to_std().ok(),
            seen: &u.seen,
            random,
        }
    }

    /// Cuánto falta para que una franja que viene cambie el fondo. Las vacías, y las que siguen
    /// con el mismo, no lo cambian.
    fn slot_change(
        &self,
        list: &Playlist,
        u: &PlaylistUse,
        now: DateTime<Utc>,
    ) -> Option<Duration> {
        let current = self.current(u);
        let mut from = now;
        for _ in &list.slots {
            let (at, slot) = self.next_slot(list, from)?;
            let first = self.enter(list, slot, u, now, 0);
            let usable = slot.folders.iter().filter(|f| self.playable.contains(*f));
            if first.is_some_and(|t| Some(t.folder.as_str()) != current || usable.count() > 1) {
                return Some(until(at, now));
            }
            from = at;
        }
        None
    }

    /// El fondo que se ve en un monitor con lista.
    fn current(&self, u: &PlaylistUse) -> Option<&str> {
        let a = self.assignments.iter().find(|a| a.output == u.output)?;
        a.folder.as_deref()
    }

    fn use_info(
        &self,
        list: &Playlist,
        u: &PlaylistUse,
        watched: &[String],
        now: DateTime<Utc>,
    ) -> PlaylistUseInfo {
        let turn = match self.step(list, u, now, 0) {
            Step::Wait(left) => Some(left),
            Step::Show(_) => Some(Duration::ZERO),
            Step::Stay => None,
        };
        let left = turn.into_iter().chain(self.slot_change(list, u, now)).min();
        let waiting = left.is_some() && !self.is_watched(u, watched);
        PlaylistUseInfo {
            output: Some(u.output.clone()).filter(|o| o != ALL_OUTPUTS),
            next_at: left.filter(|_| !waiting).map(|l| stamp(now + l)),
            waiting,
            can_next: self.next(list, u, now, 0).is_some(),
        }
    }
}

/// Carpetas de la biblioteca que se pueden mostrar.
fn playable(lib: &Library) -> Result<HashSet<String>, StoreError> {
    Ok(lib
        .list()?
        .into_iter()
        .filter(|r| r.valid && matches!(r.kind.as_deref(), Some("image" | "video")))
        .map(|r| r.folder)
        .collect())
}

fn items<'a>(folders: &'a [String], playable: &HashSet<String>) -> Vec<Item<'a>> {
    folders
        .iter()
        .map(|f| Item {
            folder: f,
            playable: playable.contains(f),
        })
        .collect()
}

fn starts(list: &Playlist) -> Vec<u16> {
    list.slots.iter().map(|s| s.start).collect()
}

fn slot_index<Z: TimeZone>(list: &Playlist, zone: &Z, now: DateTime<Utc>) -> usize {
    hours::slot_at(zone, &starts(list), now).unwrap_or(0)
}

fn slot_info(s: &Slot) -> PlaylistSlot {
    PlaylistSlot {
        id: s.id,
        start: s.start.into(),
        name: s.name.clone(),
        folders: s.folders.clone(),
    }
}

/// Las franjas según los fondos de la lista: sale lo que ya no está, y se ubica lo que falta.
fn fit_slots(list: &mut Playlist) {
    for s in &mut list.slots {
        s.folders.retain(|f| list.folders.contains(f));
    }
    place_rest(list);
}

/// Los fondos que no están en ninguna franja van a la primera. Sin franjas, crea las de siempre.
fn place_rest(list: &mut Playlist) {
    if list.slots.is_empty() {
        list.slots.extend(playlist::SLOTS_DEFAULT.map(|start| Slot {
            start,
            ..Slot::default()
        }));
    }
    for f in &list.folders {
        if !list.slots.iter().any(|s| s.folders.contains(f)) {
            list.slots[0].folders.push(f.clone());
        }
    }
}

/// Por hora, los fondos de la lista son los de sus franjas: en orden y sin repetir.
fn join_slots(list: &mut Playlist) -> Result<(), RpcError> {
    if list.by_hour {
        let mut taken = HashSet::new();
        let all = list.slots.iter().flat_map(|s| &s.folders);
        list.folders = all.filter(|f| taken.insert(*f)).cloned().collect();
    }
    if list.folders.len() > playlist::MAX_ITEMS {
        return Err(RpcError::new(codes::PLAYLIST_LIMIT));
    }
    Ok(())
}

fn good_slots(
    lib: &Library,
    slots: Vec<PlaylistSlot>,
    list: &Playlist,
) -> Result<Vec<Slot>, RpcError> {
    if !(1..=playlist::MAX_SLOTS).contains(&slots.len()) {
        return Err(RpcError::new(codes::PLAYLIST_SLOTS));
    }
    // También los de la lista: al pasar a horas todavía no están en ninguna franja.
    let in_slots = list.slots.iter().flat_map(|b| &b.folders);
    let known: Vec<String> = list.folders.iter().chain(in_slots).cloned().collect();
    let mut out: Vec<Slot> = Vec::with_capacity(slots.len());
    for s in slots {
        let start = u16::try_from(s.start)
            .ok()
            .filter(|m| *m < playlist::DAY_MINUTES)
            .ok_or_else(|| RpcError::new(codes::OUT_OF_RANGE))?;
        if out.iter().any(|o| o.start == start) {
            return Err(RpcError::new(codes::PLAYLIST_SAME_HOUR));
        }
        let before = list.slots.iter().find(|b| b.id == s.id && s.id != 0);
        out.push(Slot {
            id: before.map_or(0, |b| b.id),
            start,
            name: playlist::check_slot_name(&s.name)
                .ok_or_else(|| RpcError::new(codes::PLAYLIST_BAD_NAME))?,
            folders: good_folders(lib, s.folders, &known)?,
        });
    }
    out.sort_by_key(|s| s.start);
    Ok(out)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hours::tests::{utc, Zone};

    const MORNING: i64 = 6 * 60;
    const EVENING: i64 = 12 * 60;
    const NIGHT: i64 = 19 * 60;

    /// Una biblioteca con fondos de `a` a `e` y una lista en uso en todos los monitores, con la
    /// hora que se le diga.
    struct Setup {
        _dir: tempfile::TempDir,
        lib: Library,
        zone: Zone,
        id: i64,
    }

    fn slot(start: i64, folders: &[&str]) -> PlaylistSlot {
        PlaylistSlot {
            start,
            folders: folders.iter().map(|f| f.to_string()).collect(),
            ..Default::default()
        }
    }

    impl Setup {
        /// En UTC: la hora que se lee en las pruebas es la del reloj.
        fn new(every_secs: u64, slots: Vec<PlaylistSlot>, first: &str, at: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let wall = dir.path().join("fondos");
            for f in ["a", "b", "c", "d", "e"] {
                let folder = wall.join(f);
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::write(folder.join("x.png"), f).unwrap();
                let manifest = json!({ "id": format!("fondo-{f}"), "title": f, "type": "image",
                    "schema_version": 1, "file": "x.png" });
                std::fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
            }
            let now = utc(at);
            let (mut lib, _) =
                Library::open(&dir.path().join("l.db"), &dir.path().join("r"), now).unwrap();
            lib.rescan(&wall, now).unwrap();
            assert_eq!(playable(&lib).unwrap().len(), 5);
            let id = lib.create_playlist("Día", every_secs, now).unwrap();
            let mut list = lib.playlist(id).unwrap().unwrap();
            list.by_hour = true;
            list.slots = good_slots(&lib, slots, &list).unwrap();
            join_slots(&mut list).unwrap();
            lib.save_playlist(&list, now).unwrap();
            lib.play(ALL_OUTPUTS, id, first, "fill", &[], now).unwrap();
            Self {
                _dir: dir,
                lib,
                zone: Zone(0, vec![]),
                id,
            }
        }

        /// Pasa a esa hora con la pantalla a la vista. Devuelve qué fondo queda.
        fn at(&mut self, at: &str) -> String {
            self.advance(at);
            self.shown()
        }

        fn advance(&mut self, at: &str) -> Advanced {
            let watched = ["DP-1".to_string()];
            advance(&mut self.lib, &self.zone, Some(&watched), utc(at)).unwrap()
        }

        fn shown(&self) -> String {
            let all = self.lib.assignments().unwrap();
            all[0].folder.clone().unwrap()
        }

        fn next(&mut self, at: &str) -> Result<String, String> {
            let p = PlaylistNextParams::default();
            match next(&mut self.lib, &self.zone, &p, utc(at)) {
                Ok(()) => Ok(self.shown()),
                Err(e) => Err(e.code),
            }
        }

        fn list(&self) -> Playlist {
            self.lib.playlist(self.id).unwrap().unwrap()
        }

        fn info(&self, at: &str) -> PlaylistUseInfo {
            let state = State::read(&self.lib, &self.zone).unwrap();
            let u = &self.lib.playlist_uses().unwrap()[0];
            state.use_info(&self.list(), u, &["DP-1".to_string()], utc(at))
        }
    }

    fn day() -> Vec<PlaylistSlot> {
        vec![
            slot(MORNING, &["a"]),
            slot(EVENING, &["b"]),
            slot(NIGHT, &["c"]),
        ]
    }

    #[test]
    fn cambia_a_la_hora_y_cruza_la_medianoche() {
        let mut s = Setup::new(1800, day(), "a", "2026-06-10T08:00:00Z");
        assert_eq!(s.at("2026-06-10T11:59:59Z"), "a");
        // Espera justo hasta la próxima franja, aunque la lista cambie más seguido.
        let wait = s.advance("2026-06-10T11:59:59Z").wait;
        assert_eq!(wait, Some(Duration::from_secs(1)));
        assert_eq!(s.at("2026-06-10T12:00:00Z"), "b");
        assert_eq!(s.at("2026-06-10T23:59:00Z"), "c");
        assert_eq!(s.at("2026-06-11T00:01:00Z"), "c");
        assert_eq!(s.at("2026-06-11T06:00:00Z"), "a");
        let info = s.info("2026-06-11T07:00:00Z");
        assert_eq!(info.next_at.as_deref(), Some("2026-06-11T12:00:00Z"));
        assert!(!info.can_next);
    }

    #[test]
    fn apagado_varias_franjas_va_directo_a_la_de_ahora() {
        let mut s = Setup::new(1800, day(), "a", "2026-06-10T08:00:00Z");
        s.at("2026-06-10T08:00:00Z");
        // Nadie mira: no cambia nada.
        let done = advance(&mut s.lib, &s.zone, Some(&[]), utc("2026-06-10T13:00:00Z"));
        assert!(!done.unwrap().turned);
        assert_eq!(s.shown(), "a");
        // Al arrancar se pone al día antes de saber qué monitores hay.
        let now = utc("2026-06-12T20:00:00Z");
        assert!(advance(&mut s.lib, &s.zone, None, now).unwrap().turned);
        assert_eq!(s.shown(), "c");
        assert!(!advance(&mut s.lib, &s.zone, None, now).unwrap().turned);
    }

    #[test]
    fn dentro_de_la_franja_y_sigue_donde_quedo_ayer() {
        let slots = vec![slot(MORNING, &["a", "b", "c"]), slot(EVENING, &["d"])];
        let mut s = Setup::new(3600, slots, "a", "2026-06-10T10:00:00Z");
        assert_eq!(s.at("2026-06-10T10:00:00Z"), "a");
        assert_eq!(s.at("2026-06-10T11:00:00Z"), "b");
        assert_eq!(s.at("2026-06-10T12:00:00Z"), "d");
        assert_eq!(s.at("2026-06-10T15:00:00Z"), "d");
        // Al otro día no vuelve al primero.
        assert_eq!(s.at("2026-06-11T06:00:00Z"), "c");
        assert_eq!(s.at("2026-06-11T06:59:00Z"), "c");
        assert_eq!(s.at("2026-06-11T07:00:00Z"), "a");
    }

    #[test]
    fn franja_vacia_y_el_mismo_fondo_en_dos() {
        let slots = vec![
            slot(MORNING, &["a"]),
            slot(EVENING, &[]),
            slot(NIGHT, &["a", "b"]),
        ];
        let mut s = Setup::new(1800, slots, "a", "2026-06-10T08:00:00Z");
        let morning = s.advance("2026-06-10T08:00:00Z").running;
        let empty = s.advance("2026-06-10T12:00:00Z");
        assert_eq!((empty.turned, s.shown().as_str()), (false, "a"));
        assert_ne!(empty.running, morning, "la app tiene que enterarse");
        assert_eq!(empty.wait, Some(Duration::from_secs(7 * 3600)));
        assert_eq!(
            s.next("2026-06-10T13:00:00Z"),
            Err(codes::PLAYLIST_NO_OTHER.into())
        );
        // La noche empieza con el que ya se veía, y sigue con el suyo.
        assert_eq!(s.at("2026-06-10T19:00:00Z"), "a");
        assert_eq!(s.at("2026-06-10T19:30:00Z"), "b");
        // Con una vacía en medio, el próximo cambio es el de la que sí tiene.
        assert_eq!(s.at("2026-06-11T06:00:00Z"), "a");
        let info = s.info("2026-06-11T06:00:00Z");
        assert_eq!(info.next_at.as_deref(), Some("2026-06-11T19:00:00Z"));
    }

    #[test]
    fn siguiente_se_queda_en_la_franja() {
        let slots = vec![slot(MORNING, &["a", "b"]), slot(EVENING, &["c", "d"])];
        let mut s = Setup::new(86400, slots, "a", "2026-06-10T08:00:00Z");
        s.at("2026-06-10T08:00:00Z");
        assert!(s.info("2026-06-10T08:00:00Z").can_next);
        assert_eq!(s.next("2026-06-10T09:00:00Z").unwrap(), "b");
        assert_eq!(s.next("2026-06-10T09:01:00Z").unwrap(), "a");
        // A la hora de la otra sigue lo normal.
        assert_eq!(s.at("2026-06-10T12:00:00Z"), "c");
        // Antes de que el servicio note la hora: el de la franja que ya corre.
        assert_eq!(s.next("2026-06-11T06:00:00Z").unwrap(), "b");
        assert_eq!(s.at("2026-06-11T06:00:01Z"), "b");
    }

    #[test]
    fn al_cambiar_la_zona_vale_el_reloj_nuevo() {
        let mut s = Setup::new(1800, day(), "a", "2026-06-10T08:00:00Z");
        assert_eq!(s.at("2026-06-10T08:00:00Z"), "a");
        s.zone = Zone(5, vec![]);
        assert_eq!(s.at("2026-06-10T08:01:00Z"), "b");
        // Reloj atrasado: no se queda esperando a que se ponga al día.
        assert_eq!(s.at("2026-06-08T02:00:00Z"), "a");
    }

    #[test]
    fn horario_de_verano() {
        let jump = utc("2026-03-29T01:00:00Z");
        let mut s = Setup::new(
            86400,
            vec![slot(60, &["a"]), slot(150, &["b"])],
            "a",
            "2026-03-29T00:10:00Z",
        );
        s.zone = Zone(1, vec![(jump, 2), (utc("2026-10-25T01:00:00Z"), 1)]);
        assert_eq!(s.at("2026-03-29T00:10:00Z"), "a");
        let wait = s.advance("2026-03-29T00:10:00Z").wait;
        assert_eq!(wait, Some(Duration::from_secs(50 * 60)));
        assert_eq!(s.at("2026-03-29T01:00:00Z"), "b");
        // En otoño la hora se repite, y lo que toca también.
        assert_eq!(s.at("2026-10-25T00:00:00Z"), "a");
        assert_eq!(s.at("2026-10-25T00:30:00Z"), "b");
        assert_eq!(s.at("2026-10-25T01:00:00Z"), "a");
        assert_eq!(s.at("2026-10-25T01:30:00Z"), "b");
    }

    #[test]
    fn de_un_modo_al_otro_no_se_pierde_nada() {
        let mut list = Playlist {
            folders: ["a", "b", "c"].map(String::from).to_vec(),
            ..Playlist::default()
        };
        fit_slots(&mut list);
        let starts: Vec<u16> = list.slots.iter().map(|s| s.start).collect();
        assert_eq!(starts, playlist::SLOTS_DEFAULT);
        assert_eq!(list.slots[0].folders, ["a", "b", "c"]);
        list.by_hour = true;
        list.slots[0].folders = vec!["b".into(), "a".into()];
        list.slots[2].folders = vec!["c".into(), "a".into()];
        join_slots(&mut list).unwrap();
        assert_eq!(list.folders, ["b", "a", "c"]);
        // Cada cierto tiempo se sacó uno y se añadió otro: las franjas se recuerdan.
        list.by_hour = false;
        list.folders = ["b", "c", "d"].map(String::from).to_vec();
        fit_slots(&mut list);
        assert_eq!(list.slots[0].folders, ["b", "d"]);
        assert_eq!(list.slots[2].folders, ["c"]);
    }

    #[test]
    fn al_pasar_a_horas_se_queda_el_que_se_ve() {
        let slots = vec![slot(MORNING, &["a", "b"]), slot(EVENING, &["c"])];
        let mut s = Setup::new(3600, slots, "b", "2026-06-10T08:00:00Z");
        assert_eq!(s.at("2026-06-10T08:00:00Z"), "b");
        assert_eq!(s.at("2026-06-10T09:00:00Z"), "a");
        // Se borra la franja que corría: manda la que queda.
        let mut list = s.list();
        list.slots.remove(0);
        s.lib
            .save_playlist(&list, utc("2026-06-10T09:00:00Z"))
            .unwrap();
        assert_eq!(s.at("2026-06-10T09:00:01Z"), "c");
    }
}
