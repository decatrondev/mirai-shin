//! Biblioteca local: índice SQLite de la carpeta de fondos.
//!
//! Los archivos son la verdad; la base es un índice que se puede reconstruir.
//! - Migraciones numeradas que solo agregan; versión en `PRAGMA user_version`.
//! - Respaldo antes de migrar una base existente (se conservan los últimos).
//! - Base dañada: se aparta con otro nombre y se crea una nueva; el siguiente
//!   escaneo la vuelve a llenar.

use chrono::{DateTime, Utc};
use miraishin_core::manifest::{self, Issue};
use miraishin_core::tags;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Migraciones en orden. La posición + 1 es la versión que deja la base.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_assignments.sql"),
    include_str!("../migrations/0003_playlists.sql"),
    include_str!("../migrations/0004_released.sql"),
    include_str!("../migrations/0005_playlist_slots.sql"),
    include_str!("../migrations/0006_marks.sql"),
];

/// Nombre de monitor que significa «todos los monitores» en `assignments`.
pub const ALL_OUTPUTS: &str = "*";

/// Respaldos previos a migrar que se conservan.
pub const KEEP_BACKUPS: usize = 5;

/// Límites al recorrer la carpeta de un fondo, para que una carpeta enorme no frene el daemon.
const MAX_DEPTH: usize = 8;
const MAX_FILES: usize = 10_000;

/// Códigos propios del escaneo (los del manifiesto vienen de `core`).
pub const MISSING_MANIFEST: &str = "missing_manifest";
pub const UNREADABLE_MANIFEST: &str = "unreadable_manifest";
pub const DUPLICATE_ID: &str = "duplicate_id";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("base de datos: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("archivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("falló la migración a la versión {version}: {source}")]
    Migration {
        version: usize,
        source: rusqlite::Error,
    },
    #[error("la carpeta de fondos no existe")]
    WallpapersDirMissing,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenReport {
    /// La base estaba dañada y se apartó con este nombre.
    pub damaged_moved_to: Option<PathBuf>,
    pub version_before: usize,
    pub version_after: usize,
    /// Respaldo hecho antes de migrar.
    pub backup: Option<PathBuf>,
    /// La base la creó una versión más nueva de la app: se usa sin migrar.
    pub newer_db: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ScanReport {
    pub valid: usize,
    pub invalid: usize,
    pub removed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WallpaperRow {
    pub folder: String,
    pub id: Option<String>,
    pub kind: Option<String>,
    pub title: Option<String>,
    pub file: Option<String>,
    pub preview: Option<String>,
    pub valid: bool,
    pub newer_schema: bool,
    pub issues: Vec<String>,
    pub added_at: String,
    pub updated_at: String,
    pub favorite: bool,
    pub tags: Vec<String>,
}

/// Lo elegido para un monitor (o para todos, con `ALL_OUTPUTS`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Assignment {
    pub output: String,
    /// `None` = ese monitor sin fondo.
    pub folder: Option<String>,
    pub mode: String,
}

/// Una lista de fondos que cambian solos (fase 4.4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub every_secs: u64,
    pub shuffle: bool,
    /// Carpetas, en orden. Por hora del día: las de todas las franjas, sin repetir.
    pub folders: Vec<String>,
    /// Cambia por hora del día (fase 4.12) y no cada cierto tiempo.
    pub by_hour: bool,
    /// Las franjas, por hora de inicio. Se conservan aunque ahora cambie cada cierto tiempo.
    pub slots: Vec<Slot>,
}

/// Una franja del día de una lista. Termina donde empieza la siguiente.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Slot {
    /// 0 = todavía sin guardar.
    pub id: i64,
    /// Minuto del día en que empieza.
    pub start: u16,
    pub name: String,
    pub folders: Vec<String>,
}

/// Una lista puesta en un monitor (o en todos, con `ALL_OUTPUTS`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistUse {
    pub output: String,
    pub playlist: i64,
    pub changed_at: DateTime<Utc>,
    pub seen: Vec<String>,
    /// Dónde quedó cada franja de la lista.
    pub slots: Vec<SlotTurn>,
}

/// Lo último que mostró una franja en un monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotTurn {
    pub slot: i64,
    pub folder: String,
    pub seen: Vec<String>,
    /// La última que cambió el fondo.
    pub running: bool,
}

/// Un monitor donde pusieron otro fondo desde el escritorio, y a qué volvería.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Released {
    pub output: String,
    /// `None` en los dos: lo que había ya no está.
    pub folder: Option<String>,
    pub playlist: Option<i64>,
}

pub struct Library {
    conn: Connection,
}

impl Library {
    pub fn open(
        db: &Path,
        backups: &Path,
        now: DateTime<Utc>,
    ) -> Result<(Self, OpenReport), StoreError> {
        Self::open_with(db, backups, now, MIGRATIONS)
    }

    fn open_with(
        db: &Path,
        backups: &Path,
        now: DateTime<Utc>,
        migrations: &[&str],
    ) -> Result<(Self, OpenReport), StoreError> {
        if let Some(dir) = db.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut report = OpenReport::default();
        let existed = db.exists();
        let mut conn = match open_checked(db) {
            Ok(c) => c,
            Err(_) if existed => {
                let moved = set_aside(db, now)?;
                report.damaged_moved_to = Some(moved);
                open_checked(db)?
            }
            Err(e) => return Err(e.into()),
        };

        let version = user_version(&conn)?;
        report.version_before = version;
        report.version_after = version;
        let target = migrations.len();
        if version > target {
            report.newer_db = true;
        } else if version < target {
            if version > 0 {
                report.backup = Some(backup(&conn, backups, version, now)?);
            }
            for (i, sql) in migrations.iter().enumerate().skip(version) {
                let to = i + 1;
                let tx = conn.transaction()?;
                tx.execute_batch(sql)
                    .and_then(|_| tx.pragma_update(None, "user_version", to as i64))
                    .map_err(|source| StoreError::Migration {
                        version: to,
                        source,
                    })?;
                // Si algo falla antes del commit, la transacción se revierte al soltarse.
                tx.commit()?;
                report.version_after = to;
            }
        }
        Ok((Self { conn }, report))
    }

    /// Recorre la carpeta de fondos y deja el índice igual a lo que hay en disco.
    /// Si la carpeta no existe no toca nada (podría ser un disco sin montar).
    pub fn rescan(
        &mut self,
        wallpapers_dir: &Path,
        now: DateTime<Utc>,
    ) -> Result<ScanReport, StoreError> {
        if !wallpapers_dir.is_dir() {
            return Err(StoreError::WallpapersDirMissing);
        }
        let mut folders: Vec<String> = std::fs::read_dir(wallpapers_dir)?
            .filter_map(Result::ok)
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.'))
            .collect();
        // Orden estable: ante ids repetidos gana siempre la misma carpeta.
        folders.sort();

        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut entries = Vec::with_capacity(folders.len());
        for folder in &folders {
            let mut entry = scan_folder(&wallpapers_dir.join(folder));
            if let Some(id) = entry.id.clone().filter(|_| entry.valid) {
                if !seen_ids.insert(id) {
                    entry.valid = false;
                    entry.issues.push(DUPLICATE_ID.to_string());
                }
            }
            entries.push((folder.clone(), entry));
        }

        let stamp = now.to_rfc3339();
        let tx = self.conn.transaction()?;
        let mut report = ScanReport::default();
        for (folder, e) in &entries {
            tx.execute(
                "INSERT INTO wallpapers (folder, wallpaper_id, kind, title, file, preview, manifest_hash,
                     newer_schema, valid, issues, added_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
                 ON CONFLICT(folder) DO UPDATE SET
                     wallpaper_id = excluded.wallpaper_id, kind = excluded.kind, title = excluded.title,
                     file = excluded.file, preview = excluded.preview, manifest_hash = excluded.manifest_hash,
                     newer_schema = excluded.newer_schema, valid = excluded.valid, issues = excluded.issues,
                     updated_at = CASE WHEN wallpapers.manifest_hash = excluded.manifest_hash
                                        AND wallpapers.issues = excluded.issues
                                       THEN wallpapers.updated_at ELSE excluded.updated_at END",
                params![
                    folder,
                    e.id,
                    e.kind,
                    e.title,
                    e.file,
                    e.preview,
                    e.hash,
                    e.newer_schema,
                    e.valid,
                    serde_json::to_string(&e.issues).unwrap_or_else(|_| "[]".into()),
                    stamp,
                ],
            )?;
            if e.valid {
                report.valid += 1;
            } else {
                report.invalid += 1;
            }
        }
        for (_, e) in entries
            .iter()
            .filter(|(_, e)| e.valid && !e.tags.is_empty())
        {
            if let Some(id) = &e.id {
                add_own_tags(&tx, id, &e.tags)?;
            }
        }
        let present: HashSet<&str> = folders.iter().map(String::as_str).collect();
        let stored: Vec<String> = {
            let mut stmt = tx.prepare("SELECT folder FROM wallpapers")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for folder in stored.iter().filter(|f| !present.contains(f.as_str())) {
            tx.execute("DELETE FROM wallpapers WHERE folder = ?1", [folder])?;
            report.removed += 1;
        }
        tx.commit()?;
        Ok(report)
    }

    /// Olvida lo leído de la carpeta, para empezar con otra: dos carpetas pueden tener un fondo
    /// con el mismo nombre y no ser el mismo. Lo elegido por monitor y las listas no se tocan.
    pub fn forget_index(&mut self) -> Result<(), StoreError> {
        self.conn.execute("DELETE FROM wallpapers", [])?;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<WallpaperRow>, StoreError> {
        let mut favorites: HashSet<String> = self
            .conn
            .prepare("SELECT wallpaper_id FROM wallpaper_marks WHERE favorite = 1")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut tagged: HashMap<String, Vec<String>> = HashMap::new();
        let mut stmt = self
            .conn
            .prepare("SELECT wallpaper_id, tag FROM wallpaper_tags ORDER BY tag_key")?;
        for row in stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (id, tag): (String, String) = row?;
            tagged.entry(id).or_default().push(tag);
        }
        let mut stmt = self.conn.prepare(
            "SELECT folder, wallpaper_id, kind, title, file, preview, valid, newer_schema, issues,
                    added_at, updated_at
             FROM wallpapers ORDER BY valid DESC, title COLLATE NOCASE, folder",
        )?;
        let rows = stmt.query_map([], |r| {
            let issues: String = r.get(8)?;
            Ok(WallpaperRow {
                folder: r.get(0)?,
                id: r.get(1)?,
                kind: r.get(2)?,
                title: r.get(3)?,
                file: r.get(4)?,
                preview: r.get(5)?,
                valid: r.get(6)?,
                newer_schema: r.get(7)?,
                issues: serde_json::from_str(&issues).unwrap_or_default(),
                added_at: r.get(9)?,
                updated_at: r.get(10)?,
                favorite: false,
                tags: Vec::new(),
            })
        })?;
        let mut rows: Vec<WallpaperRow> = rows.collect::<Result<_, _>>()?;
        // Solo en los que se pueden usar: uno con el id repetido no lleva las marcas del otro.
        for row in rows.iter_mut().filter(|r| r.valid) {
            if let Some(id) = &row.id {
                row.favorite = favorites.remove(id);
                row.tags = tagged.remove(id).unwrap_or_default();
            }
        }
        Ok(rows)
    }

    // ---- Favoritos y etiquetas (fase 4.13)

    pub fn set_favorite(&mut self, id: &str, on: bool) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO wallpaper_marks (wallpaper_id, favorite) VALUES (?1, ?2)
             ON CONFLICT(wallpaper_id) DO UPDATE SET favorite = ?2",
            params![id, on],
        )?;
        Ok(())
    }

    /// Deja las etiquetas de un fondo como en `list`. Una que ya se usa en otro fondo conserva
    /// cómo se escribió allá. `false` si son demasiadas: no cambia nada.
    pub fn set_tags(&mut self, id: &str, list: &[String]) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM wallpaper_tags WHERE wallpaper_id = ?1", [id])?;
        for tag in list {
            if !add_tag(&tx, id, tag)? {
                return Ok(false);
            }
        }
        tx.commit()?;
        Ok(true)
    }

    /// Suma una etiqueta a un fondo. `false` si ya tiene el máximo: queda como estaba.
    pub fn add_tag(&mut self, id: &str, tag: &str) -> Result<bool, StoreError> {
        Ok(add_tag(&self.conn, id, tag)?)
    }

    /// Se quitó un fondo de la biblioteca: sus marcas se van con él, salvo que otra carpeta
    /// tenga el mismo id.
    pub fn forget_marks(&mut self, id: &str, folder: &str) -> Result<(), StoreError> {
        let shared: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM wallpapers WHERE wallpaper_id = ?1 AND folder <> ?2)",
            [id, folder],
            |r| r.get(0),
        )?;
        if !shared {
            let tx = self.conn.transaction()?;
            tx.execute("DELETE FROM wallpaper_marks WHERE wallpaper_id = ?1", [id])?;
            tx.execute("DELETE FROM wallpaper_tags WHERE wallpaper_id = ?1", [id])?;
            tx.commit()?;
        }
        Ok(())
    }

    /// (válidos, inválidos)
    pub fn counts(&self) -> Result<(usize, usize), StoreError> {
        let (valid, invalid): (i64, i64) = self.conn.query_row(
            "SELECT COALESCE(SUM(valid = 1), 0), COALESCE(SUM(valid = 0), 0) FROM wallpapers",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((valid as usize, invalid as usize))
    }

    pub fn schema_version(&self) -> Result<usize, StoreError> {
        user_version(&self.conn)
    }

    /// Un fondo por su carpeta.
    pub fn get(&self, folder: &str) -> Result<Option<WallpaperRow>, StoreError> {
        Ok(self.list()?.into_iter().find(|r| r.folder == folder))
    }

    pub fn assignments(&self) -> Result<Vec<Assignment>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT output, folder, mode FROM assignments ORDER BY output")?;
        let rows = stmt.query_map([], |r| {
            Ok(Assignment {
                output: r.get(0)?,
                folder: r.get(1)?,
                mode: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Elige un fondo. Para todos (`ALL_OUTPUTS`) borra lo elegido por monitor: queda el
    /// mismo en todos. Para un monitor, solo cambia ese. Si usaba una lista, deja de usarla.
    pub fn assign(
        &mut self,
        output: &str,
        folder: &str,
        mode: &str,
        now: DateTime<Utc>,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        put(&tx, output, folder, mode, now)?;
        tx.commit()?;
        Ok(())
    }

    /// Quita el fondo. De todos (`ALL_OUTPUTS`): borra todo lo elegido. De un monitor: ese
    /// queda sin fondo aunque haya uno para todos.
    pub fn unassign(&mut self, output: &str, now: DateTime<Utc>) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        leave_playlists(&tx, output)?;
        forget_released(&tx, output)?;
        if output == ALL_OUTPUTS {
            tx.execute("DELETE FROM assignments", [])?;
        } else {
            tx.execute(
                "INSERT INTO assignments (output, folder, mode, updated_at) VALUES (?1, NULL, 'fill', ?2)
                 ON CONFLICT(output) DO UPDATE SET folder = NULL, updated_at = ?2",
                params![output, now.to_rfc3339()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Pusieron otro fondo en `output` desde el escritorio: ese monitor queda sin nada elegido,
    /// deja su lista, y se recuerda lo que mostraba. `false` si no mostraba nada.
    pub fn release(&mut self, output: &str, now: DateTime<Utc>) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let own: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM assignments WHERE output = ?1)",
            [output],
            |r| r.get(0),
        )?;
        let from = if own { output } else { ALL_OUTPUTS };
        let kept = tx.execute(
            "INSERT OR REPLACE INTO released
                 (output, folder, mode, playlist_id, seen, everyone, released_at)
             SELECT ?1, a.folder, a.mode, p.playlist_id, COALESCE(p.seen, '[]'), ?3, ?4
             FROM assignments a LEFT JOIN playlist_outputs p ON p.output = a.output
             WHERE a.output = ?2 AND a.folder IS NOT NULL",
            params![output, from, !own, now.to_rfc3339()],
        )?;
        if kept == 0 {
            return Ok(false);
        }
        leave_playlists(&tx, output)?;
        tx.execute(
            "INSERT INTO assignments (output, folder, mode, updated_at) VALUES (?1, NULL, 'fill', ?2)
             ON CONFLICT(output) DO UPDATE SET folder = NULL, updated_at = ?2",
            params![output, now.to_rfc3339()],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Los monitores con un fondo puesto desde el escritorio. El que seguía lo de todos volvería a
    /// lo que haya para todos ahora.
    pub fn released(&self) -> Result<Vec<Released>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT r.output,
                    COALESCE(a.folder, (SELECT folder FROM wallpapers WHERE folder = r.folder AND valid)),
                    CASE WHEN a.folder IS NOT NULL
                         THEN (SELECT playlist_id FROM playlist_outputs WHERE output = a.output)
                         ELSE (SELECT id FROM playlists WHERE id = r.playlist_id) END
             FROM released r
             LEFT JOIN assignments a ON r.everyone AND a.output = ?1 AND a.folder IS NOT NULL
             ORDER BY r.output",
        )?;
        let rows = stmt.query_map([ALL_OUTPUTS], |r| {
            Ok(Released {
                output: r.get(0)?,
                folder: r.get(1)?,
                playlist: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Vuelve a lo que mostraba antes de `release`. `false` si ya no hay a qué volver.
    pub fn take_back(&mut self, output: &str, now: DateTime<Utc>) -> Result<bool, StoreError> {
        let Some(to) = self.released()?.into_iter().find(|r| r.output == output) else {
            return Ok(false);
        };
        if to.folder.is_none() && to.playlist.is_none() {
            return Ok(false);
        }
        let tx = self.conn.transaction()?;
        let follows: bool = tx.query_row(
            "SELECT r.everyone AND EXISTS
                 (SELECT 1 FROM assignments WHERE output = ?2 AND folder IS NOT NULL)
             FROM released r WHERE r.output = ?1",
            [output, ALL_OUTPUTS],
            |r| r.get(0),
        )?;
        if follows {
            tx.execute("DELETE FROM assignments WHERE output = ?1", [output])?;
        } else {
            let (folder, mode, seen): (String, String, String) = tx.query_row(
                "SELECT folder, mode, seen FROM released WHERE output = ?1",
                [output],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            put(&tx, output, &folder, &mode, now)?;
            if let Some(list) = to.playlist {
                tx.execute(
                    "INSERT INTO playlist_outputs (output, playlist_id, changed_at, seen)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![output, list, now.to_rfc3339(), seen],
                )?;
            }
        }
        forget_released(&tx, output)?;
        tx.commit()?;
        Ok(true)
    }

    /// Cambia cómo se acomoda lo elegido, sin tocar el fondo ni la lista. Un monitor que muestra
    /// el de todos pasa a tener el suyo; si ese lo cambia una lista, no: dejaría de seguirla,
    /// así que cambia el de todos. `false` si no hay nada elegido.
    pub fn set_mode(
        &mut self,
        output: &str,
        mode: &str,
        now: DateTime<Utc>,
    ) -> Result<bool, StoreError> {
        let stamp = now.to_rfc3339();
        let tx = self.conn.transaction()?;
        let mut n = tx.execute(
            "UPDATE assignments SET mode = ?2, updated_at = ?3
             WHERE folder IS NOT NULL AND (output = ?1 OR ?1 = ?4)",
            params![output, mode, stamp, ALL_OUTPUTS],
        )?;
        let own: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM assignments WHERE output = ?1)",
            [output],
            |r| r.get(0),
        )?;
        if n == 0 && !own {
            n = tx.execute(
                "UPDATE assignments SET mode = ?1, updated_at = ?2
                 WHERE output = ?3 AND folder IS NOT NULL
                   AND EXISTS (SELECT 1 FROM playlist_outputs WHERE output = ?3)",
                params![mode, stamp, ALL_OUTPUTS],
            )?;
        }
        if n == 0 && !own {
            n = tx.execute(
                "INSERT INTO assignments (output, folder, mode, updated_at)
                 SELECT ?1, folder, ?2, ?3 FROM assignments
                 WHERE output = ?4 AND folder IS NOT NULL",
                params![output, mode, stamp, ALL_OUTPUTS],
            )?;
        }
        tx.commit()?;
        Ok(n > 0)
    }

    /// Un fondo que se va a quitar deja de estar elegido: los monitores que lo tenían quedan
    /// sin fondo. Devuelve lo que había elegido, para `restore_assignments` si no se pudo quitar.
    pub fn unassign_folder(
        &mut self,
        folder: &str,
        now: DateTime<Utc>,
    ) -> Result<Vec<Assignment>, StoreError> {
        let before = self.assignments()?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM assignments WHERE output = ?1 AND folder = ?2",
            [ALL_OUTPUTS, folder],
        )?;
        tx.execute(
            "UPDATE assignments SET folder = NULL, updated_at = ?2 WHERE folder = ?1",
            params![folder, now.to_rfc3339()],
        )?;
        tx.commit()?;
        Ok(before)
    }

    /// Deja lo elegido exactamente como en `list`.
    pub fn restore_assignments(
        &mut self,
        list: &[Assignment],
        now: DateTime<Utc>,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM assignments", [])?;
        for a in list {
            tx.execute(
                "INSERT INTO assignments (output, folder, mode, updated_at) VALUES (?1, ?2, ?3, ?4)",
                params![a.output, a.folder, a.mode, now.to_rfc3339()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---- Listas (fase 4.4)

    pub fn playlists(&self) -> Result<Vec<Playlist>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, every_secs, shuffle,
                    EXISTS (SELECT 1 FROM playlist_by_hour WHERE playlist_id = playlists.id)
             FROM playlists ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(1)?,
                every_secs: r.get::<_, i64>(2)?.max(0) as u64,
                shuffle: r.get(3)?,
                folders: Vec::new(),
                by_hour: r.get(4)?,
                slots: Vec::new(),
            })
        })?;
        let mut lists: Vec<Playlist> = rows.collect::<Result<_, _>>()?;
        let mut stmt = self.conn.prepare(
            "SELECT folder FROM playlist_items WHERE playlist_id = ?1 ORDER BY position",
        )?;
        for list in &mut lists {
            let rows = stmt.query_map([list.id], |r| r.get(0))?;
            list.folders = rows.collect::<Result<_, _>>()?;
        }
        let mut slots = self.conn.prepare(
            "SELECT id, start_min, name FROM playlist_slots WHERE playlist_id = ?1
             ORDER BY start_min, id",
        )?;
        let mut folders = self.conn.prepare(
            "SELECT folder FROM playlist_slot_items WHERE slot_id = ?1 ORDER BY position",
        )?;
        for list in &mut lists {
            let rows = slots.query_map([list.id], |r| {
                Ok(Slot {
                    id: r.get(0)?,
                    start: r.get(1)?,
                    name: r.get(2)?,
                    folders: Vec::new(),
                })
            })?;
            list.slots = rows.collect::<Result<_, _>>()?;
            for slot in &mut list.slots {
                let rows = folders.query_map([slot.id], |r| r.get(0))?;
                slot.folders = rows.collect::<Result<_, _>>()?;
            }
        }
        Ok(lists)
    }

    pub fn playlist(&self, id: i64) -> Result<Option<Playlist>, StoreError> {
        Ok(self.playlists()?.into_iter().find(|p| p.id == id))
    }

    /// Crea una lista vacía y devuelve su número.
    pub fn create_playlist(
        &mut self,
        name: &str,
        every_secs: u64,
        now: DateTime<Utc>,
    ) -> Result<i64, StoreError> {
        self.conn.execute(
            "INSERT INTO playlists (name, every_secs, shuffle, created_at, updated_at)
             VALUES (?1, ?2, 0, ?3, ?3)",
            params![name, every_secs as i64, now.to_rfc3339()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Deja la lista exactamente como `list`. Sin carpetas repetidas.
    pub fn save_playlist(&mut self, list: &Playlist, now: DateTime<Utc>) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE playlists SET name = ?2, every_secs = ?3, shuffle = ?4, updated_at = ?5
             WHERE id = ?1",
            params![
                list.id,
                list.name,
                list.every_secs as i64,
                list.shuffle,
                now.to_rfc3339()
            ],
        )?;
        tx.execute(
            "DELETE FROM playlist_items WHERE playlist_id = ?1",
            [list.id],
        )?;
        for (i, folder) in list.folders.iter().enumerate() {
            tx.execute(
                "INSERT OR IGNORE INTO playlist_items (playlist_id, folder, position)
                 VALUES (?1, ?2, ?3)",
                params![list.id, folder, i as i64],
            )?;
        }
        save_slots(&tx, list)?;
        tx.commit()?;
        Ok(())
    }

    /// Borra la lista. Los monitores que la usaban se quedan con el fondo que tenían.
    pub fn delete_playlist(&mut self, id: i64) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM playlist_outputs WHERE playlist_id = ?1", [id])?;
        tx.execute("DELETE FROM playlist_items WHERE playlist_id = ?1", [id])?;
        tx.execute("DELETE FROM playlist_by_hour WHERE playlist_id = ?1", [id])?;
        tx.execute("DELETE FROM playlist_slots WHERE playlist_id = ?1", [id])?;
        forget_lost_slots(&tx)?;
        let gone = tx.execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(gone > 0)
    }

    /// Deja de usar una lista en todos lados; queda el fondo que se ve.
    pub fn stop_using(&mut self, id: i64) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM playlist_outputs WHERE playlist_id = ?1", [id])?;
        tx.execute(
            "DELETE FROM playlist_slot_turns
             WHERE slot_id IN (SELECT id FROM playlist_slots WHERE playlist_id = ?1)",
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Saca un fondo de todas las listas (se quitó de la biblioteca).
    pub fn forget_in_playlists(&mut self, folder: &str) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let gone = tx.execute("DELETE FROM playlist_items WHERE folder = ?1", [folder])?
            + tx.execute(
                "DELETE FROM playlist_slot_items WHERE folder = ?1",
                [folder],
            )?;
        tx.commit()?;
        Ok(gone > 0)
    }

    pub fn playlist_uses(&self) -> Result<Vec<PlaylistUse>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT output, playlist_id, changed_at, seen FROM playlist_outputs ORDER BY output",
        )?;
        let rows = stmt.query_map([], |r| {
            let (at, seen): (String, String) = (r.get(2)?, r.get(3)?);
            Ok(PlaylistUse {
                output: r.get(0)?,
                playlist: r.get(1)?,
                // Una fecha ilegible cuenta como «hace mucho»: cambia y queda bien escrita.
                changed_at: DateTime::parse_from_rfc3339(&at)
                    .map_or(DateTime::UNIX_EPOCH, |d| d.with_timezone(&Utc)),
                seen: serde_json::from_str(&seen).unwrap_or_default(),
                slots: Vec::new(),
            })
        })?;
        let mut uses: Vec<PlaylistUse> = rows.collect::<Result<_, _>>()?;
        let mut stmt = self.conn.prepare(
            "SELECT t.slot_id, t.folder, t.seen, t.running
             FROM playlist_slot_turns t JOIN playlist_slots s ON s.id = t.slot_id
             WHERE t.output = ?1 AND s.playlist_id = ?2 ORDER BY t.slot_id",
        )?;
        for u in &mut uses {
            let rows = stmt.query_map(params![u.output, u.playlist], |r| {
                let seen: String = r.get(2)?;
                Ok(SlotTurn {
                    slot: r.get(0)?,
                    folder: r.get(1)?,
                    seen: serde_json::from_str(&seen).unwrap_or_default(),
                    running: r.get(3)?,
                })
            })?;
            u.slots = rows.collect::<Result<_, _>>()?;
        }
        Ok(uses)
    }

    /// Pone una lista en un monitor (o en todos, y entonces borra lo de cada uno), empezando
    /// por `folder`.
    pub fn play(
        &mut self,
        output: &str,
        playlist: i64,
        folder: &str,
        mode: &str,
        seen: &[String],
        now: DateTime<Utc>,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        put(&tx, output, folder, mode, now)?;
        tx.execute(
            "INSERT INTO playlist_outputs (output, playlist_id, changed_at, seen)
             VALUES (?1, ?2, ?3, ?4)",
            params![output, playlist, now.to_rfc3339(), json_list(seen)],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Anota lo que mostró una franja en `output`: es la que manda ahora ahí.
    pub fn slot_turn(
        &mut self,
        output: &str,
        slot: i64,
        folder: &str,
        seen: &[String],
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE playlist_slot_turns SET running = 0 WHERE output = ?1",
            [output],
        )?;
        tx.execute(
            "INSERT INTO playlist_slot_turns (output, slot_id, folder, seen, running)
             VALUES (?1, ?2, ?3, ?4, 1)
             ON CONFLICT(output, slot_id) DO UPDATE SET folder = ?3, seen = ?4, running = 1",
            params![output, slot, folder, json_list(seen)],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Cambia al siguiente fondo de la lista que usa `output`.
    pub fn turn(
        &mut self,
        output: &str,
        folder: &str,
        seen: &[String],
        now: DateTime<Utc>,
    ) -> Result<(), StoreError> {
        let stamp = now.to_rfc3339();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE playlist_outputs SET changed_at = ?2, seen = ?3 WHERE output = ?1",
            params![output, stamp, json_list(seen)],
        )?;
        // Puede faltar: al quitar de la biblioteca el fondo de «todos» se borra su fila.
        tx.execute(
            "INSERT INTO assignments (output, folder, mode, updated_at) VALUES (?1, ?2, 'fill', ?3)
             ON CONFLICT(output) DO UPDATE SET folder = ?2, updated_at = ?3",
            params![output, folder, stamp],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Deja de cambiar el fondo; queda el que se ve. De todos (`ALL_OUTPUTS`): en todos los
    /// monitores. En uno que seguía la lista de todos: ese se queda con el de ahora y los
    /// demás siguen cambiando.
    pub fn stop_playlist(&mut self, output: &str, now: DateTime<Utc>) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        let gone = leave_playlists(&tx, output)?;
        if gone == 0 && output != ALL_OUTPUTS {
            let follows: Option<i64> = tx
                .query_row(
                    "SELECT playlist_id FROM playlist_outputs WHERE output = ?1",
                    [ALL_OUTPUTS],
                    |r| r.get(0),
                )
                .optional()?;
            if follows.is_some() {
                tx.execute(
                    "INSERT OR IGNORE INTO assignments (output, folder, mode, updated_at)
                     SELECT ?1, folder, mode, ?3 FROM assignments WHERE output = ?2",
                    params![output, ALL_OUTPUTS, now.to_rfc3339()],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

/// Suma una etiqueta a un fondo. `false` si ya tiene el máximo.
fn add_tag(conn: &Connection, id: &str, tag: &str) -> rusqlite::Result<bool> {
    let Some(tag) = tags::clean(tag) else {
        return Ok(true);
    };
    let key = tags::key(&tag);
    let (count, has): (i64, bool) = conn.query_row(
        "SELECT COUNT(*), COALESCE(MAX(tag_key = ?2), 0) FROM wallpaper_tags WHERE wallpaper_id = ?1",
        [id, &key],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if has {
        return Ok(true);
    }
    if count as usize >= tags::MAX_PER_WALLPAPER {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO wallpaper_tags (wallpaper_id, tag_key, tag)
         VALUES (?1, ?2, COALESCE((SELECT tag FROM wallpaper_tags WHERE tag_key = ?2 LIMIT 1), ?3))",
        [id, &key, &tag],
    )?;
    Ok(true)
}

/// Suma las etiquetas que trae el manifiesto, una sola vez: las que después se quiten no vuelven.
fn add_own_tags(conn: &Connection, id: &str, list: &[String]) -> rusqlite::Result<()> {
    let first = conn.execute(
        "INSERT INTO wallpaper_marks (wallpaper_id, own_tags) VALUES (?1, 1)
         ON CONFLICT(wallpaper_id) DO UPDATE SET own_tags = 1 WHERE own_tags = 0",
        [id],
    )?;
    if first > 0 {
        for tag in list {
            add_tag(conn, id, tag)?;
        }
    }
    Ok(())
}

/// Elige un fondo para un monitor o para todos, y suelta la lista que lo cambiaba.
fn put(
    conn: &Connection,
    output: &str,
    folder: &str,
    mode: &str,
    now: DateTime<Utc>,
) -> rusqlite::Result<()> {
    leave_playlists(conn, output)?;
    forget_released(conn, output)?;
    if output == ALL_OUTPUTS {
        conn.execute("DELETE FROM assignments", [])?;
    }
    conn.execute(
        "INSERT INTO assignments (output, folder, mode, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(output) DO UPDATE SET folder = ?2, mode = ?3, updated_at = ?4",
        params![output, folder, mode, now.to_rfc3339()],
    )?;
    Ok(())
}

/// Deja las franjas de la lista como en `list`. Las que ya estaban conservan su número, y con él
/// dónde quedaron.
fn save_slots(conn: &Connection, list: &Playlist) -> rusqlite::Result<()> {
    if list.by_hour {
        conn.execute(
            "INSERT OR IGNORE INTO playlist_by_hour (playlist_id) VALUES (?1)",
            [list.id],
        )?;
    } else {
        conn.execute(
            "DELETE FROM playlist_by_hour WHERE playlist_id = ?1",
            [list.id],
        )?;
    }
    let mut stmt = conn.prepare("SELECT id FROM playlist_slots WHERE playlist_id = ?1")?;
    let before: Vec<i64> = stmt
        .query_map([list.id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    conn.execute(
        "DELETE FROM playlist_slots WHERE playlist_id = ?1",
        [list.id],
    )?;
    for slot in &list.slots {
        let known = before.contains(&slot.id).then_some(slot.id);
        conn.execute(
            "INSERT INTO playlist_slots (id, playlist_id, start_min, name) VALUES (?1, ?2, ?3, ?4)",
            params![known, list.id, slot.start, slot.name],
        )?;
        let id = conn.last_insert_rowid();
        conn.execute("DELETE FROM playlist_slot_items WHERE slot_id = ?1", [id])?;
        for (i, folder) in slot.folders.iter().enumerate() {
            conn.execute(
                "INSERT OR IGNORE INTO playlist_slot_items (slot_id, folder, position)
                 VALUES (?1, ?2, ?3)",
                params![id, folder, i as i64],
            )?;
        }
    }
    forget_lost_slots(conn)
}

/// Lo que quedó de franjas que ya no existen.
fn forget_lost_slots(conn: &Connection) -> rusqlite::Result<()> {
    for table in ["playlist_slot_items", "playlist_slot_turns"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE slot_id NOT IN (SELECT id FROM playlist_slots)"),
            [],
        )?;
    }
    Ok(())
}

/// Un monitor deja su lista; «todos» las suelta todas. Devuelve cuántas.
fn leave_playlists(conn: &Connection, output: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM playlist_slot_turns WHERE output = ?1 OR ?1 = ?2",
        [output, ALL_OUTPUTS],
    )?;
    conn.execute(
        "DELETE FROM playlist_outputs WHERE output = ?1 OR ?1 = ?2",
        [output, ALL_OUTPUTS],
    )
}

/// Se eligió algo para ese monitor (o para todos): ya no hay a qué volver.
fn forget_released(conn: &Connection, output: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM released WHERE output = ?1 OR ?1 = ?2",
        [output, ALL_OUTPUTS],
    )
}

fn json_list(list: &[String]) -> String {
    serde_json::to_string(list).unwrap_or_else(|_| "[]".into())
}

/// Abre y comprueba que el archivo sea una base SQLite sana.
fn open_checked(db: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(db)?;
    let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
            Some(check),
        ));
    }
    Ok(conn)
}

fn user_version(conn: &Connection) -> Result<usize, StoreError> {
    let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    Ok(v.max(0) as usize)
}

fn file_stamp(now: DateTime<Utc>) -> String {
    now.format("%Y%m%d-%H%M%S").to_string()
}

/// Mueve la base dañada (y sus archivos de diario) a `library.db.danada-<fecha>`.
fn set_aside(db: &Path, now: DateTime<Utc>) -> std::io::Result<PathBuf> {
    let target = PathBuf::from(format!("{}.danada-{}", db.display(), file_stamp(now)));
    std::fs::rename(db, &target)?;
    for suffix in ["-journal", "-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", db.display()));
        if side.exists() {
            let _ = std::fs::rename(&side, format!("{}{suffix}", target.display()));
        }
    }
    Ok(target)
}

/// Copia la base con la API de respaldo de SQLite y rota los respaldos viejos.
fn backup(
    conn: &Connection,
    dir: &Path,
    version: usize,
    now: DateTime<Utc>,
) -> Result<PathBuf, StoreError> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("library-{}-v{version}.db", file_stamp(now)));
    conn.backup(rusqlite::DatabaseName::Main, &path, None)?;
    rotate_backups(dir)?;
    Ok(path)
}

fn rotate_backups(dir: &Path) -> std::io::Result<()> {
    let mut names: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("library-") && n.ends_with(".db"))
        .collect();
    // El nombre empieza con la fecha: orden alfabético = orden en el tiempo.
    names.sort();
    let extra = names.len().saturating_sub(KEEP_BACKUPS);
    for old in &names[..extra] {
        std::fs::remove_file(dir.join(old))?;
    }
    Ok(())
}

#[derive(Debug, Default)]
struct FolderScan {
    id: Option<String>,
    kind: Option<&'static str>,
    title: Option<String>,
    file: Option<String>,
    preview: Option<String>,
    tags: Vec<String>,
    hash: String,
    newer_schema: bool,
    valid: bool,
    issues: Vec<String>,
}

fn scan_folder(folder: &Path) -> FolderScan {
    let text = match std::fs::read_to_string(folder.join("manifest.json")) {
        Ok(t) => t,
        Err(e) => {
            let code = if e.kind() == std::io::ErrorKind::NotFound {
                MISSING_MANIFEST
            } else {
                UNREADABLE_MANIFEST
            };
            return FolderScan {
                issues: vec![code.to_string()],
                ..Default::default()
            };
        }
    };
    let hash = Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let files = list_files(folder);
    match manifest::validate(&text, |p| files.contains(p)) {
        Ok(v) => FolderScan {
            id: Some(v.manifest.id),
            kind: Some(v.manifest.kind.as_str()),
            title: Some(v.manifest.title),
            file: Some(v.manifest.file),
            preview: v.manifest.preview,
            tags: v.manifest.tags,
            hash,
            newer_schema: v.newer_schema,
            valid: true,
            issues: Vec::new(),
        },
        Err(issues) => FolderScan {
            hash,
            issues: issues.iter().map(Issue::to_code_string).collect(),
            ..Default::default()
        },
    }
}

/// Archivos normales dentro de la carpeta, como rutas relativas con `/`.
/// No sigue enlaces simbólicos: un enlace podría apuntar fuera de la carpeta del fondo.
fn list_files(root: &Path) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut stack = vec![(root.to_path_buf(), String::new(), 0usize)];
    while let Some((dir, prefix, depth)) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.filter_map(Result::ok) {
            if out.len() >= MAX_FILES {
                return out;
            }
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if meta.is_file() {
                out.insert(rel);
            } else if meta.is_dir() && depth < MAX_DEPTH {
                stack.push((entry.path(), rel, depth + 1));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::collections::HashMap;

    fn at(h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 10, 30, h, 0, 0).unwrap()
    }

    fn write_wallpaper(dir: &Path, folder: &str, manifest: &str, files: &[&str]) {
        let f = dir.join(folder);
        std::fs::create_dir_all(&f).unwrap();
        std::fs::write(f.join("manifest.json"), manifest).unwrap();
        for file in files {
            let p = f.join(file);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
    }

    fn image(id: &str, title: &str) -> String {
        format!(
            r#"{{"schema_version":1,"id":"{id}","type":"image","file":"img/a.png","title":"{title}"}}"#
        )
    }

    #[test]
    fn base_nueva_queda_en_la_ultima_version_sin_respaldo() {
        let t = tempfile::tempdir().unwrap();
        let (lib, r) =
            Library::open(&t.path().join("library.db"), &t.path().join("b"), at(1)).unwrap();
        assert_eq!(r.version_before, 0);
        assert_eq!(r.version_after, MIGRATIONS.len());
        assert_eq!(r.backup, None);
        assert_eq!(lib.schema_version().unwrap(), MIGRATIONS.len());
        // Abrir de nuevo no migra ni respalda.
        drop(lib);
        let (_, r) =
            Library::open(&t.path().join("library.db"), &t.path().join("b"), at(2)).unwrap();
        assert_eq!((r.version_before, r.backup), (MIGRATIONS.len(), None));
    }

    #[test]
    fn respalda_antes_de_migrar_y_rota() {
        let t = tempfile::tempdir().unwrap();
        let db = t.path().join("library.db");
        let backups = t.path().join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        for i in 0..KEEP_BACKUPS {
            std::fs::write(
                backups.join(format!("library-2020010{i}-000000-v1.db")),
                b"",
            )
            .unwrap();
        }
        let v1: &[&str] = &[MIGRATIONS[0]];
        let v2: &[&str] = &[
            MIGRATIONS[0],
            "ALTER TABLE wallpapers ADD COLUMN rating INTEGER;",
        ];

        let (lib, _) = Library::open_with(&db, &backups, at(1), v1).unwrap();
        lib.conn
            .execute(
                "INSERT INTO wallpapers (folder, manifest_hash, valid, added_at, updated_at)
                 VALUES ('a', '', 1, 'x', 'x')",
                [],
            )
            .unwrap();
        drop(lib);

        let (lib, r) = Library::open_with(&db, &backups, at(3), v2).unwrap();
        assert_eq!((r.version_before, r.version_after), (1, 2));
        let path = r.backup.expect("debió respaldar");
        assert!(path.ends_with("library-20261030-030000-v1.db"));
        assert_eq!(lib.schema_version().unwrap(), 2);

        // El respaldo es la base de antes de migrar, con sus datos.
        let copy = Connection::open(&path).unwrap();
        let v: i64 = copy
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        let n: i64 = copy
            .query_row("SELECT count(*) FROM wallpapers", [], |r| r.get(0))
            .unwrap();
        assert_eq!((v, n), (1, 1));
        let names = std::fs::read_dir(&backups).unwrap().count();
        assert_eq!(names, KEEP_BACKUPS, "rota los más viejos");
    }

    #[test]
    fn migracion_que_falla_no_deja_la_base_a_medias() {
        let t = tempfile::tempdir().unwrap();
        let db = t.path().join("library.db");
        let v1: &[&str] = &[MIGRATIONS[0]];
        let roto: &[&str] = &[
            MIGRATIONS[0],
            "ALTER TABLE wallpapers ADD COLUMN r INTEGER; ESTO NO ES SQL;",
        ];
        drop(Library::open_with(&db, &t.path().join("b"), at(1), v1).unwrap());
        let err = Library::open_with(&db, &t.path().join("b"), at(2), roto)
            .err()
            .unwrap();
        assert!(matches!(err, StoreError::Migration { version: 2, .. }));
        let (lib, _) = Library::open_with(&db, &t.path().join("b"), at(3), v1).unwrap();
        assert_eq!(lib.schema_version().unwrap(), 1);
        // La columna de la migración fallida no quedó.
        assert!(lib.conn.prepare("SELECT r FROM wallpapers").is_err());
    }

    #[test]
    fn base_de_una_version_mas_nueva_se_usa_sin_migrar() {
        let t = tempfile::tempdir().unwrap();
        let db = t.path().join("library.db");
        let (lib, _) = Library::open(&db, &t.path().join("b"), at(1)).unwrap();
        drop(lib);
        let conn = Connection::open(&db).unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
        drop(conn);
        let (lib, r) = Library::open(&db, &t.path().join("b"), at(2)).unwrap();
        assert!(r.newer_db);
        assert_eq!(r.backup, None);
        assert_eq!(lib.schema_version().unwrap(), 99);
    }

    #[test]
    fn favoritos_y_etiquetas() {
        let t = tempfile::tempdir().unwrap();
        let wall = t.path().join("wallpapers");
        let own = image("a", "A").replace("}", r#","tags":["Noche","  lluvia ","noche"]}"#);
        write_wallpaper(&wall, "a", &own, &["img/a.png"]);
        write_wallpaper(&wall, "b", &image("b", "B"), &["img/a.png"]);
        let open = || {
            Library::open(&t.path().join("library.db"), &t.path().join("b"), at(1))
                .unwrap()
                .0
        };
        let mut lib = open();
        lib.rescan(&wall, at(1)).unwrap();
        let tags = |l: &Library, f: &str| l.get(f).unwrap().unwrap().tags;
        // Las del manifiesto, limpias y sin repetir.
        assert_eq!(tags(&lib, "a"), ["lluvia", "Noche"]);

        // Las que se quitan no vuelven al releer, tampoco si el manifiesto suma otras.
        assert!(lib.set_tags("a", &["Noche".into()]).unwrap());
        write_wallpaper(&wall, "a", &own.replace("lluvia", "mar"), &[]);
        lib.rescan(&wall, at(2)).unwrap();
        assert_eq!(tags(&lib, "a"), ["Noche"]);

        // La misma con otra mayúscula se escribe como la que ya se usa.
        assert!(lib.add_tag("b", "NOCHE").unwrap() && lib.add_tag("b", "noché").unwrap());
        assert_eq!(tags(&lib, "b"), ["Noche"]);
        lib.set_favorite("b", true).unwrap();

        // Demasiadas: no cambia nada.
        let many: Vec<String> = (0..21).map(|i| format!("t{i}")).collect();
        assert!(!lib.set_tags("b", &many).unwrap());
        assert_eq!(tags(&lib, "b"), ["Noche"]);
        assert!(lib.set_tags("a", &many[..20]).unwrap());
        assert!(!lib.add_tag("a", "otra").unwrap() && lib.add_tag("a", "T3").unwrap());

        // Sigue con la carpeta fuera por un rato, con otro nombre, y al abrir de nuevo.
        std::fs::rename(wall.join("b"), t.path().join("b-afuera")).unwrap();
        lib.rescan(&wall, at(3)).unwrap();
        drop(lib);
        std::fs::rename(t.path().join("b-afuera"), wall.join("c")).unwrap();
        let mut lib = open();
        lib.rescan(&wall, at(4)).unwrap();
        let c = lib.get("c").unwrap().unwrap();
        assert!(c.favorite && c.tags == ["Noche"]);

        // Una copia con el mismo id no lleva marcas, y quitarla no borra las del original.
        write_wallpaper(&wall, "d", &image("b", "B"), &["img/a.png"]);
        lib.rescan(&wall, at(5)).unwrap();
        let d = lib.get("d").unwrap().unwrap();
        assert!(!d.valid && !d.favorite && d.tags.is_empty());
        lib.forget_marks("b", "d").unwrap();
        assert!(lib.get("c").unwrap().unwrap().favorite);
        std::fs::remove_dir_all(wall.join("d")).unwrap();
        lib.rescan(&wall, at(6)).unwrap();
        lib.forget_marks("b", "c").unwrap();
        let c = lib.get("c").unwrap().unwrap();
        assert!(!c.favorite && c.tags.is_empty());
    }

    #[test]
    fn base_danada_se_aparta_y_se_reconstruye() {
        let t = tempfile::tempdir().unwrap();
        let db = t.path().join("library.db");
        std::fs::write(
            &db,
            b"esto no es una base sqlite, es basura de prueba......",
        )
        .unwrap();
        let wall = t.path().join("wallpapers");
        write_wallpaper(&wall, "a", &image("a", "A"), &["img/a.png"]);

        let (mut lib, r) = Library::open(&db, &t.path().join("b"), at(4)).unwrap();
        let moved = r.damaged_moved_to.expect("debió apartarse");
        assert!(moved.ends_with("library.db.danada-20261030-040000"));
        assert!(moved.exists());
        assert_eq!(lib.rescan(&wall, at(4)).unwrap().valid, 1);
    }

    #[test]
    fn escaneo_validos_invalidos_y_borrados() {
        let t = tempfile::tempdir().unwrap();
        let wall = t.path().join("wallpapers");
        write_wallpaper(&wall, "1-bueno", &image("x", "Bueno"), &["img/a.png"]);
        write_wallpaper(&wall, "2-sin-archivo", &image("y", "Roto"), &[]);
        write_wallpaper(&wall, "3-repetido", &image("x", "Copia"), &["img/a.png"]);
        std::fs::create_dir_all(wall.join("4-sin-manifiesto")).unwrap();
        std::fs::create_dir_all(wall.join(".oculta")).unwrap();
        std::fs::write(wall.join("suelto.png"), b"x").unwrap();

        let (mut lib, _) =
            Library::open(&t.path().join("library.db"), &t.path().join("b"), at(5)).unwrap();
        let r = lib.rescan(&wall, at(5)).unwrap();
        assert_eq!(
            r,
            ScanReport {
                valid: 1,
                invalid: 3,
                removed: 0
            }
        );
        assert_eq!(lib.counts().unwrap(), (1, 3));

        let rows = lib.list().unwrap();
        let by: HashMap<_, _> = rows.iter().map(|r| (r.folder.as_str(), r)).collect();
        assert!(by["1-bueno"].valid);
        assert_eq!(by["1-bueno"].file.as_deref(), Some("img/a.png"));
        assert_eq!(by["2-sin-archivo"].issues, vec!["file_not_found:file"]);
        assert_eq!(by["3-repetido"].issues, vec![DUPLICATE_ID]);
        assert_eq!(by["4-sin-manifiesto"].issues, vec![MISSING_MANIFEST]);

        // Se borra una carpeta y se corrige otra.
        std::fs::remove_dir_all(wall.join("4-sin-manifiesto")).unwrap();
        write_wallpaper(&wall, "2-sin-archivo", &image("y", "Roto"), &["img/a.png"]);
        let r = lib.rescan(&wall, at(6)).unwrap();
        assert_eq!(
            r,
            ScanReport {
                valid: 2,
                invalid: 1,
                removed: 1
            }
        );
        let rows = lib.list().unwrap();
        let fixed = rows.iter().find(|r| r.folder == "2-sin-archivo").unwrap();
        assert!(fixed.valid);
        assert_eq!(
            fixed.added_at,
            at(5).to_rfc3339(),
            "conserva la fecha de alta"
        );
        assert_eq!(fixed.updated_at, at(6).to_rfc3339());
        let same = rows.iter().find(|r| r.folder == "1-bueno").unwrap();
        assert_eq!(
            same.updated_at,
            at(5).to_rfc3339(),
            "sin cambios no se toca"
        );
    }

    #[test]
    fn carpeta_inexistente_no_toca_el_indice() {
        let t = tempfile::tempdir().unwrap();
        let wall = t.path().join("wallpapers");
        write_wallpaper(&wall, "a", &image("a", "A"), &["img/a.png"]);
        let (mut lib, _) =
            Library::open(&t.path().join("library.db"), &t.path().join("b"), at(1)).unwrap();
        lib.rescan(&wall, at(1)).unwrap();
        assert!(matches!(
            lib.rescan(&t.path().join("no-montada"), at(2)),
            Err(StoreError::WallpapersDirMissing)
        ));
        assert_eq!(lib.counts().unwrap(), (1, 0));
    }

    #[cfg(unix)]
    #[test]
    fn no_sigue_enlaces_simbolicos() {
        let t = tempfile::tempdir().unwrap();
        let wall = t.path().join("wallpapers");
        std::fs::write(t.path().join("fuera.png"), b"x").unwrap();
        write_wallpaper(&wall, "a", &image("a", "A"), &[]);
        std::fs::create_dir_all(wall.join("a/img")).unwrap();
        std::os::unix::fs::symlink(t.path().join("fuera.png"), wall.join("a/img/a.png")).unwrap();
        let (mut lib, _) =
            Library::open(&t.path().join("library.db"), &t.path().join("b"), at(1)).unwrap();
        assert_eq!(lib.rescan(&wall, at(1)).unwrap().invalid, 1);
    }

    #[test]
    fn encuadre() {
        let t = tempfile::tempdir().unwrap();
        let (mut lib, _) =
            Library::open(&t.path().join("library.db"), &t.path().join("b"), at(1)).unwrap();
        let now = Utc::now();
        let get = |lib: &Library| -> Vec<(String, Option<String>, String)> {
            let all = lib.assignments().unwrap();
            all.into_iter()
                .map(|a| (a.output, a.folder, a.mode))
                .collect()
        };
        let row = |o: &str, f: &str, m: &str| (o.to_string(), Some(f.to_string()), m.to_string());
        assert!(
            !lib.set_mode(ALL_OUTPUTS, "fit", now).unwrap(),
            "nada elegido"
        );
        assert!(!lib.set_mode("DP-1", "fit", now).unwrap());

        // Uno que mostraba el de todos se aparta, con el mismo fondo.
        lib.assign(ALL_OUTPUTS, "a", "fill", now).unwrap();
        assert!(lib.set_mode("DP-1", "fit", now).unwrap());
        assert_eq!(get(&lib), [row("*", "a", "fill"), row("DP-1", "a", "fit")]);
        assert!(lib.set_mode(ALL_OUTPUTS, "center", now).unwrap());
        assert_eq!(
            get(&lib),
            [row("*", "a", "center"), row("DP-1", "a", "center")]
        );
        // Sin fondo a propósito: no se le pone uno.
        lib.unassign("DP-2", now).unwrap();
        assert!(!lib.set_mode("DP-2", "fit", now).unwrap());

        // Con una lista en todos, nadie deja de seguirla.
        let id = lib.create_playlist("L", 60, now).unwrap();
        lib.play(ALL_OUTPUTS, id, "b", "fill", &[], now).unwrap();
        assert!(lib.set_mode("DP-1", "stretch", now).unwrap());
        assert_eq!(get(&lib), [row("*", "b", "stretch")]);
        assert_eq!(lib.playlist_uses().unwrap().len(), 1);
    }

    #[test]
    fn listas() {
        let t = tempfile::tempdir().unwrap();
        let (mut lib, _) =
            Library::open(&t.path().join("library.db"), &t.path().join("b"), at(1)).unwrap();
        let id = lib.create_playlist("Noche", 1800, at(1)).unwrap();
        let other = lib.create_playlist("Día", 60, at(1)).unwrap();
        let list = Playlist {
            id,
            name: "Noche larga".into(),
            every_secs: 300,
            shuffle: true,
            folders: vec!["mar".into(), "lluvia".into(), "bosque".into()],
            ..Playlist::default()
        };
        lib.save_playlist(&list, at(2)).unwrap();
        assert_eq!(lib.playlist(id).unwrap(), Some(list.clone()));
        assert!(lib.playlist(other).unwrap().unwrap().folders.is_empty());

        // En todos, y otra en un monitor.
        lib.assign("DP-9", "x", "fill", at(2)).unwrap();
        lib.play(ALL_OUTPUTS, id, "mar", "fit", &["mar".into()], at(3))
            .unwrap();
        lib.play("DP-1", other, "x", "fill", &[], at(3)).unwrap();
        let uses = lib.playlist_uses().unwrap();
        assert_eq!(uses.len(), 2);
        assert_eq!(
            uses[0],
            PlaylistUse {
                output: ALL_OUTPUTS.into(),
                playlist: id,
                changed_at: at(3),
                seen: vec!["mar".into()],
                slots: vec![],
            }
        );
        let shown = |lib: &Library, o: &str| {
            let all = lib.assignments().unwrap();
            let a = all.iter().find(|a| a.output == o)?;
            Some((a.folder.clone()?, a.mode.clone()))
        };
        assert_eq!(lib.assignments().unwrap().len(), 2, "lo de DP-9 se borró");

        // El cambio conserva el encuadre y no toca al otro monitor.
        lib.turn(ALL_OUTPUTS, "lluvia", &[], at(4)).unwrap();
        assert_eq!(shown(&lib, "*"), Some(("lluvia".into(), "fit".into())));
        assert_eq!(shown(&lib, "DP-1"), Some(("x".into(), "fill".into())));
        assert_eq!(lib.playlist_uses().unwrap()[0].changed_at, at(4));

        // Un monitor que seguía la de todos se queda con el de ahora; el resto sigue.
        lib.stop_playlist("DP-2", at(5)).unwrap();
        assert_eq!(shown(&lib, "DP-2"), Some(("lluvia".into(), "fit".into())));
        assert_eq!(lib.playlist_uses().unwrap().len(), 2);
        // Uno con la suya propia: la suelta y conserva el fondo.
        lib.stop_playlist("DP-1", at(5)).unwrap();
        assert_eq!(shown(&lib, "DP-1"), Some(("x".into(), "fill".into())));
        assert_eq!(lib.playlist_uses().unwrap().len(), 1);
        // Elegir un fondo o quitarlo también la suelta.
        lib.play("DP-1", other, "x", "fill", &[], at(6)).unwrap();
        lib.assign("DP-1", "mar", "fill", at(6)).unwrap();
        lib.play("DP-2", other, "x", "fill", &[], at(6)).unwrap();
        lib.unassign("DP-2", at(6)).unwrap();
        assert_eq!(lib.playlist_uses().unwrap().len(), 1);

        // Dejar una no toca a la otra.
        lib.play("DP-1", other, "x", "fill", &[], at(6)).unwrap();
        lib.stop_using(other).unwrap();
        let uses = lib.playlist_uses().unwrap();
        assert_eq!((uses.len(), uses[0].playlist), (1, id));

        // Un fondo que ya no existe sale de las listas, y borrar una deja el fondo puesto.
        // Por hora: las franjas guardan su número, y con él dónde quedaron.
        let slot = |id, start, folders: &[&str]| Slot {
            id,
            start,
            name: String::new(),
            folders: folders.iter().map(|f| f.to_string()).collect(),
        };
        let mut hours = lib.playlist(id).unwrap().unwrap();
        hours.by_hour = true;
        hours.slots = vec![slot(0, 720, &["lluvia"]), slot(0, 360, &["mar", "lluvia"])];
        lib.save_playlist(&hours, at(9)).unwrap();
        let mut hours = lib.playlist(id).unwrap().unwrap();
        assert!(hours.by_hour);
        assert_eq!(
            hours.slots[0].folders,
            ["mar", "lluvia"],
            "por hora de inicio"
        );
        let (morning, noon) = (hours.slots[0].id, hours.slots[1].id);
        let on = uses[0].output.clone();
        for (s, f) in [(noon, "lluvia"), (morning, "mar")] {
            lib.slot_turn(&on, s, f, &[]).unwrap();
        }
        hours.slots[0].start = 800;
        lib.save_playlist(&hours, at(9)).unwrap();
        let turns = lib.playlist_uses().unwrap()[0].slots.clone();
        let got: Vec<_> = turns.iter().map(|t| (t.slot, t.running)).collect();
        assert!(
            got.contains(&(noon, false)) && got.contains(&(morning, true)),
            "{got:?}"
        );
        hours.slots.retain(|s| s.id == noon);
        lib.save_playlist(&hours, at(9)).unwrap();
        assert_eq!(lib.playlist_uses().unwrap()[0].slots.len(), 1);
        hours.slots[0].folders.push("mar".into());
        lib.save_playlist(&hours, at(9)).unwrap();

        assert!(lib.forget_in_playlists("mar").unwrap());
        assert!(!lib.forget_in_playlists("mar").unwrap());
        let slots = lib.playlist(id).unwrap().unwrap().slots;
        assert_eq!(slots[0].folders, ["lluvia"]);
        let left = lib.playlist(id).unwrap().unwrap().folders;
        assert_eq!(left, ["lluvia", "bosque"]);
        assert!(lib.delete_playlist(id).unwrap());
        assert!(!lib.delete_playlist(id).unwrap());
        assert!(lib.playlist_uses().unwrap().is_empty());
        let left: i64 = lib
            .conn
            .query_row(
                "SELECT (SELECT count(*) FROM playlist_slots) + (SELECT count(*) FROM playlist_slot_items)
                     + (SELECT count(*) FROM playlist_slot_turns)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
        assert_eq!(shown(&lib, "*"), Some(("lluvia".into(), "fit".into())));
    }

    #[test]
    fn asignaciones_por_monitor_y_para_todos() {
        let t = tempfile::tempdir().unwrap();
        let (mut lib, _) =
            Library::open(&t.path().join("library.db"), &t.path().join("b"), at(1)).unwrap();
        assert!(lib.assignments().unwrap().is_empty());

        lib.assign(ALL_OUTPUTS, "lluvia", "fill", at(1)).unwrap();
        lib.assign("DP-1", "mar", "fit", at(2)).unwrap();
        let a = lib.assignments().unwrap();
        assert_eq!(a.len(), 2);
        assert_eq!(
            a[1],
            Assignment {
                output: "DP-1".into(),
                folder: Some("mar".into()),
                mode: "fit".into()
            }
        );

        // Quitar en un monitor: queda marcado sin fondo.
        lib.unassign("DP-1", at(3)).unwrap();
        let dp = lib
            .assignments()
            .unwrap()
            .into_iter()
            .find(|x| x.output == "DP-1");
        assert_eq!(dp.unwrap().folder, None);

        // Uno para todos borra lo de cada monitor.
        lib.assign("HDMI-A-1", "mar", "fill", at(4)).unwrap();
        lib.assign(ALL_OUTPUTS, "bosque", "center", at(5)).unwrap();
        let a = lib.assignments().unwrap();
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].folder.as_deref(), Some("bosque"));

        lib.unassign(ALL_OUTPUTS, at(6)).unwrap();
        assert!(lib.assignments().unwrap().is_empty());

        // Se conserva al reabrir.
        lib.assign("DP-1", "mar", "fill", at(7)).unwrap();
        drop(lib);
        let (lib, _) =
            Library::open(&t.path().join("library.db"), &t.path().join("b"), at(8)).unwrap();
        assert_eq!(lib.assignments().unwrap().len(), 1);
    }
}
