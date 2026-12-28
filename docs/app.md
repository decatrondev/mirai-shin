# Desktop app

> In development: not released yet. For now it manages your library (import, view and remove wallpapers), sets a wallpaper on each monitor, builds playlists of wallpapers that change on their own and changes the speed, brightness and pauses of the videos. The rest (frame limit, fit modes, removing the wallpaper of a monitor) is done with [`miraishin-ctl`](daemon.md).

The app is only a window. The wallpaper is set by the [daemon](daemon.md), which keeps working after you close it. The app does not read the database or the files: it asks the daemon for everything.

## What it has

- **My library:** a thumbnail of each wallpaper, with its type, its size and the monitor it is set on. You can filter by video or images, and by name with the search box at the top. Wallpapers with problems are listed apart, each with its reason. "Read the folder again" looks for new wallpapers.
- **Playlists:** groups of wallpapers that change on their own every so often ([below](#playlists)).
- **Monitors:** each monitor to scale, its wallpaper, whether it is paused and why, and what to do if the wallpaper could not be shown.
- **Settings:** theme (dark, light or same as system), language (Spanish, English or same as system) and the daemon details.
- **Explore:** it comes in an upcoming version.

## Setting a wallpaper

When you choose a thumbnail, the panel on the right shows that wallpaper inside the chosen monitor, with the real shape of the monitor, and its type, resolution and file size. It is a still picture, not the moving video.

1. Under "Apply to", at the bottom of the panel, choose the monitor. The library thumbnails take its shape: they are cropped the way it will look.
2. Click "Apply wallpaper". If the video needs a [compatible copy](daemon.md#compatible-copies-of-videos), the button shows the progress and the previous wallpaper stays until then.

The wallpaper fills the monitor and what does not fit is cropped. If it could not be shown, the panel says why and the button becomes "Try again". If wallpapers cannot be shown on your desktop yet, what you choose is saved for every monitor.

**Speed and brightness** apply to the videos on every monitor; images do not change. "Back to normal" resets both.

**Pause videos** saves power: with an app in full screen, with a maximized window, on battery, while the screen is locked or while the screen is off. Each one is turned on or off separately, and applies to every monitor. If your computer does not report battery use or locking, the panel says so.

## Playlists

1. In "Playlists", choose "New playlist" and give it a name.
2. With "Add wallpapers", tick the ones you want from your library. You can also do it from "My library", with "Add to a playlist" in the right panel.
3. Order them by dragging the thumbnails or with the arrows that appear over each one.
4. In the right panel choose how often it changes (from 1 minute to 30 days) and whether it goes in order or shuffled.
5. At the bottom of the panel choose a monitor or "All", and "Use".

What you change in a playlist that is in use applies right away. The panel shows the time of the next change. Changes keep going with the window closed; while the screen is locked or off they wait ([details](daemon.md#playlists)).

- With "All", the monitors show the same wallpaper and change together.
- If you apply a wallpaper by hand on a monitor, that monitor stops following the playlist.
- Stopping a playlist, or deleting it, does not remove the wallpaper you see nor delete wallpapers from your library.
- Wallpapers that are gone or have problems are marked and skipped.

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
