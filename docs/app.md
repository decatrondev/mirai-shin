# Desktop app

> In development: not released yet. For now it shows your library, your monitors and the daemon status. Choosing wallpapers, importing files and playlists come in upcoming versions; until then, use [`miraishin-ctl`](daemon.md).

The app is only a window. The wallpaper is set by the [daemon](daemon.md), which keeps working after you close it. The app does not read the database or the files: it asks the daemon for everything.

## What it has

- **My library:** the wallpapers in your folder, which ones are in use and which ones have problems. The search box at the top filters by name. "Read the folder again" looks for new wallpapers.
- **Monitors:** each monitor to scale, its wallpaper, whether it is paused and why, and what to do if the wallpaper could not be shown.
- **Settings:** theme (dark, light or same as system), language (Spanish, English or same as system) and the daemon details.
- **Explore** and **Playlists:** they come in upcoming versions.

## "The wallpaper service is not running"

This is not an error: the daemon is not running. "Start the service" opens the `miraishin-daemon` that sits in the same folder as the app. If you start it some other way, the app connects by itself.

## Building

You need Node.js 22 and stable Rust. On Linux, also the WebKitGTK 4.1 development files (`libwebkit2gtk-4.1-dev` on Debian and Ubuntu, `webkit2gtk4.1-devel` on Fedora).

```
npm ci
npm run build:app
cd apps/app/src-tauri
cargo build
```

`npm run build:app` goes first because the interface is embedded in the executable. To use the start button, copy `miraishin-daemon` next to the built app.

`npm run dev:app` opens only the interface at `http://127.0.0.1:5194`, with sample data.
