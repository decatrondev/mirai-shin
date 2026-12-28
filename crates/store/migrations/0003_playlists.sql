-- v3: listas de fondos que cambian solas (fase 4.4).
CREATE TABLE IF NOT EXISTS playlists (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL,
    every_secs INTEGER NOT NULL,          -- cada cuánto cambia
    shuffle    INTEGER NOT NULL DEFAULT 0, -- 1 = al azar
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
-- Los fondos de cada lista, en orden. Un fondo va una sola vez por lista.
-- Si una carpeta ya no está en la biblioteca sigue aquí, y al cambiar se salta.
CREATE TABLE IF NOT EXISTS playlist_items (
    playlist_id INTEGER NOT NULL,
    folder      TEXT NOT NULL,
    position    INTEGER NOT NULL,
    PRIMARY KEY (playlist_id, folder)
);
-- Qué lista cambia el fondo de cada monitor ('*' = todos). El fondo que se ve en este momento
-- está en `assignments`, como cualquier otro.
CREATE TABLE IF NOT EXISTS playlist_outputs (
    output      TEXT PRIMARY KEY,
    playlist_id INTEGER NOT NULL,
    changed_at  TEXT NOT NULL,             -- cuándo se puso el fondo de ahora
    seen        TEXT NOT NULL DEFAULT '[]' -- al azar: los que ya salieron en esta vuelta (JSON)
);
