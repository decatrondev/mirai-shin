-- v5: listas por hora del día (fase 4.12). Lo de antes no se toca: `playlist_items` sigue con
-- todos los fondos de la lista, juntos y sin repetir, y así la lee una versión anterior.
-- Las franjas de una lista. Quedan guardadas aunque la lista vuelva a cambiar por tiempo.
CREATE TABLE IF NOT EXISTS playlist_slots (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id INTEGER NOT NULL,
    start_min   INTEGER NOT NULL,          -- minuto del día en que empieza (0 a 1439)
    name        TEXT NOT NULL DEFAULT ''
);
-- Los fondos de cada franja, en orden. El mismo puede estar en varias.
CREATE TABLE IF NOT EXISTS playlist_slot_items (
    slot_id  INTEGER NOT NULL,
    folder   TEXT NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (slot_id, folder)
);
-- Las listas que cambian por hora del día. Las demás, cada cierto tiempo.
CREATE TABLE IF NOT EXISTS playlist_by_hour (
    playlist_id INTEGER PRIMARY KEY
);
-- Dónde quedó cada franja en cada monitor, para seguir desde ahí al día siguiente.
CREATE TABLE IF NOT EXISTS playlist_slot_turns (
    output  TEXT NOT NULL,
    slot_id INTEGER NOT NULL,
    folder  TEXT NOT NULL,
    seen    TEXT NOT NULL DEFAULT '[]',
    running INTEGER NOT NULL DEFAULT 0,    -- 1 = la última que cambió el fondo
    PRIMARY KEY (output, slot_id)
);
