-- v4: monitores donde alguien puso otro fondo desde el escritorio (KDE), y lo que mostraban, para
-- poder volver. Mientras tanto, en `assignments` ese monitor queda sin fondo.
CREATE TABLE IF NOT EXISTS released (
    output      TEXT PRIMARY KEY,
    folder      TEXT NOT NULL,
    mode        TEXT NOT NULL,
    playlist_id INTEGER,                    -- si lo cambiaba una lista
    seen        TEXT NOT NULL DEFAULT '[]', -- como en `playlist_outputs`
    everyone    INTEGER NOT NULL,           -- 1 = seguía lo de todos los monitores
    released_at TEXT NOT NULL
);
