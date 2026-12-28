# Desktop app

> In development: not released yet. For now it manages your library (import, view and remove wallpapers) and shows your monitors and the daemon status. Choosing the wallpaper of each monitor and playlists come in upcoming versions; until then, use [`miraishin-ctl`](daemon.md).

The app is only a window. The wallpaper is set by the [daemon](daemon.md), which keeps working after you close it. The app does not read the database or the files: it asks the daemon for everything.

## What it has

- **My library:** a thumbnail of each wallpaper, with its type, its size and the monitor it is set on. You can filter by video or images, and by name with the search box at the top. Wallpapers with problems are listed apart, each with its reason. "Read the folder again" looks for new wallpapers.
- **Monitors:** each monitor to scale, its wallpaper, whether it is paused and why, and what to do if the wallpaper could not be shown.
- **Settings:** theme (dark, light or same as system), language (Spanish, English or same as system) and the daemon details.
- **Explore** and **Playlists:** they come in upcoming versions.

## Importing a file

Use "Import file", or drag one or more files onto the window. Videos can be `mp4`, `webm` or `mkv`, and images `png`, `jpg`, `jpeg` or `webp`.

- The file **is copied** to your wallpapers folder: the original is not touched, and the wallpaper stays even if you delete it.
- A damaged file is not imported, and the app says why. If your computer lacks what it needs to read a video, it is imported anyway, without a thumbnail.
- The daemon makes the copy: it goes on even if you close the window.
- On Linux the file picker is the one from your desktop, through `xdg-desktop-portal`. If it does not show up, install the portal for your desktop (for example `xdg-desktop-portal-gtk` on Sway) or drag the file.

## Removing a wallpaper

The button appears when you point at the thumbnail, and it always asks first. It deletes the folder of that wallpaper with everything in it, and **it cannot be undone**. If it was set on a monitor, that monitor is left without a wallpaper.

A folder without a `manifest.json` cannot be removed from the app: it could hold files of yours and not a wallpaper.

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
