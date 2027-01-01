-- v6: favoritos y etiquetas (fase 4.13). Son de la persona, no del fondo: no van en su manifiesto.
-- Con el id del fondo y no su carpeta: si la carpeta cambia de nombre, o el disco no está por un
-- rato, siguen valiendo. Solo se borran al quitar el fondo desde la app.
CREATE TABLE IF NOT EXISTS wallpaper_marks (
    wallpaper_id TEXT PRIMARY KEY,
    favorite     INTEGER NOT NULL DEFAULT 0,
    own_tags     INTEGER NOT NULL DEFAULT 0  -- 1 = ya se sumaron las que traía el manifiesto
);
CREATE TABLE IF NOT EXISTS wallpaper_tags (
    wallpaper_id TEXT NOT NULL,
    tag_key      TEXT NOT NULL,              -- con qué se compara (core::tags::key)
    tag          TEXT NOT NULL,              -- como se escribió la primera vez
    PRIMARY KEY (wallpaper_id, tag_key)
);
CREATE INDEX IF NOT EXISTS wallpaper_tags_key ON wallpaper_tags (tag_key);
