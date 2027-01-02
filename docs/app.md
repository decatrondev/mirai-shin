# Desktop app

> In development: not released yet. For now it manages your library (import, view and remove wallpapers), sets a wallpaper on each monitor or the same one on all, builds playlists of wallpapers that change on their own, changes the speed, brightness and pauses of the videos, and has the general settings. For the console there is [`miraishin-ctl`](daemon.md).

The app is only a window. The wallpaper is set by the [daemon](daemon.md), which keeps working after you close it. The app does not read the database or the files: it asks the daemon for everything.

## What it has

- **My library:** a thumbnail of each wallpaper, with its type, its size and the monitor it is set on. You can filter by video or images, and by name with the search box at the top. Wallpapers with problems are listed apart, each with its reason. "Read the folder again" looks for new wallpapers.
- **Playlists:** groups of wallpapers that change on their own every so often ([below](#playlists)).
- **Monitors:** your screens drawn in their real place, with the wallpaper of each one ([below](#monitors)).
- **Performance:** how much Mirai Shin uses and how long the videos were paused ([below](#performance)).
- **Settings:** theme, language, showing your wallpapers when you log in, the wallpapers folder, how much the videos use, the logs and the daemon details ([below](#settings)).
- **Explore:** it comes in an upcoming version.

Each section says what it is for and how to use it: the "Guide" button is next to its title, and the same button takes you back. It can also be read while the service is not running.

## The first time

When you open the app on a computer where it was never used, a four-screen welcome appears. You can skip it at any point, and nothing changes unless you choose it.

1. **Welcome:** "Turn on and start" turns on the daemon. Your wallpaper does not change. If it was already on, this screen does not appear.
2. **Your computer:** which desktop was found, what works on it and what does not, with the reason and what to do.
3. **Your wallpapers:** the folder where they are kept, and whether you want them to appear when you log in. It starts turned off.
4. **Your first wallpaper:** an example, "Ember", to set it or just add it to your library. You can also import your own, or finish without one.

If you close the window halfway, the welcome comes back next time; what you already chose stays chosen. If you were already using the app before updating it, it does not appear. To see it whenever you want: "See the welcome again", at the end of [Settings](#settings).

"Ember" is a 1.4 MB video made by the project, [in the public domain (CC0)](../assets/example/LICENSE.txt). It comes with the app; nothing is downloaded. You remove it like any other wallpaper.

## My library

Your wallpapers, in thumbnails. They come from the files you [import](#importing-files), or from the [folders you make by hand](wallpaper-format.md).

- **All, Video and Images** choose what is shown, with how many there are of each. The search box at the top looks by name and by tag.
- **Favorites:** the star shows up when you point at a thumbnail, and it is also in the wallpaper's panel. "Favorites" shows only those, together with the type you choose.
- **Tags:** you write them in each wallpaper's panel, up to 20 per wallpaper and 30 letters each. "Night" and "night" are the same one. Pick one or more above the thumbnails: you get the wallpapers that have all of them. The ones a wallpaper brings in its `manifest.json` are added on their own the first time; if you remove them, they do not come back.
- Each thumbnail says which monitor its wallpaper is set on, and "New" if you just imported it.
- Wallpapers with problems are at the end, each with its reason. They cannot be used, but nothing is deleted.
- "Read the folder again" looks for what you added or changed by hand in the folder.

## Setting a wallpaper

When you choose a thumbnail, the panel on the right shows that wallpaper inside the chosen monitor, with the real shape of the monitor, and its type, resolution and file size. It is a still picture, not the moving video.

1. Under "Apply to", at the bottom of the panel, choose the monitor, or "All". The library thumbnails take its shape: they are cropped the way it will look.
2. Click "Apply wallpaper", or "Apply to all" if you chose "All". If the video needs a [compatible copy](daemon.md#compatible-copies-of-videos), the button shows the progress and the previous wallpaper stays until then.

You can also drag the thumbnail onto one of the monitors under "Apply to": it is applied there when you drop it. Escape cancels.

The wallpaper fits the way that monitor is set to; at first, it fills the screen and what does not fit is cropped. You can change it in [Monitors](#monitors). With "All", a monitor you connect later gets it too. If it could not be shown, the panel says why and the button becomes "Try again". If wallpapers cannot be shown on your desktop yet, what you choose is saved for every monitor.

**Speed and brightness** apply to the videos on every monitor; images do not change. "Back to normal" resets both.

**Pause videos** saves power: with an app in full screen, with a maximized window, on battery, while the screen is locked or while the screen is off. Each one is turned on or off separately, and applies to every monitor. If your computer does not report battery use or locking, the panel says so.

There are two more options, off at first: **with a window covering almost the whole screen** (a single one covering 90% or more) and **with any active window** (only on that window's monitor). With them a bit of the wallpaper still shows, and it looks still.

**App rules** pause the videos while you use an app of your choice, such as a game:

1. In "App rules", at the end of "Pause videos", choose "Add".
2. Choose the app from the ones that are open. On Windows you can also browse for its `.exe`; on Linux, type the name your desktop gives it.
3. Choose when (it is open, or it is in front), what to do (pause, or go on with a lighter copy of the video) and where (every monitor, or only where the app is).

An app that is minimized or on another virtual desktop is still open, but does not count for "only where the app is". One that is only in the tray, with no window, does not count as open. The light copy is prepared while the app is closed; until it is ready, the video pauses. What your desktop cannot report is grayed out, with the reason ([details](daemon.md#app-rules)).

## Playlists

1. In "Playlists", choose "New playlist" and give it a name.
2. With "Add wallpapers", tick the ones you want from your library. You can also do it from "My library", with "Add to a playlist" in the right panel.
3. Order them by dragging the thumbnails or with the arrows that appear over each one.
4. In the right panel choose when it changes: every so often (from 1 minute to 30 days) or [by time of day](#by-time-of-day). Also whether it goes in order or shuffled.
5. At the bottom of the panel choose a monitor or "All", and "Use".

What you change in a playlist that is in use applies right away. The panel shows the time of the next change. Changes keep going with the window closed; while the screen is locked or off they wait ([details](daemon.md#playlists)).

- With "All", the monitors show the same wallpaper and change together.
- If you apply a wallpaper by hand on a monitor, that monitor stops following the playlist.
- "Next wallpaper" goes to the next one without waiting. It is in the panel of the playlist and in the panel of each monitor. If the monitor follows the playlist of "All", they move together.
- Stopping a playlist, or deleting it, does not remove the wallpaper you see nor delete wallpapers from your library.
- Wallpapers that are gone or have problems are marked and skipped.

### By time of day

With "By time of day", the playlist is split into parts of the day: it starts with Morning (6:00 AM), Afternoon (12:00 PM) and Night (7:00 PM). You can change their time and name, delete them or add others, up to 24. You only type what time each one starts; it ends where the next one starts. They are the same every day.

- Each part has its own wallpapers. With one, it stays until the next part. With several, they change with the time and order of the playlist, and the next day they go on from where they were.
- The same wallpaper can be in several parts. If it is also in the next one, the video does not start again.
- An empty part changes nothing: the wallpaper that was already there stays.
- "Next wallpaper" stays within the current part.
- When you switch a playlist to "By time of day", all its wallpapers go to the first part. If you switch it back to "Every so often", they are all joined and the parts are remembered.

## Monitors

At the top are your screens, in the position and size they have in the system, each with its wallpaper. Below there is a row per monitor: what it shows, which playlist it uses, or why it is paused. If the system does not say where each screen is, or they are mirrored, they are drawn in a row.

When you choose a screen, or "All monitors", the right panel lets you:

- **Change wallpaper:** opens My library with that monitor already chosen.
- **How it fits:** "Fill" covers the screen and crops what does not fit; "Fit" shows the whole wallpaper and may leave borders; "Stretch" covers the screen without cropping and may distort it; "Center" keeps its real size. It does not stop the playlist in use. On a monitor that follows the playlist for all, the change applies to every monitor that follows it.
- **Set this wallpaper on all** (or **Use this playlist on all**): the other monitors show the same.
- **Remove the wallpaper:** the monitor stops showing a wallpaper from the app and leaves its playlist. Nothing is deleted from your library.
- **Set "…" again:** on KDE, when you set [another wallpaper from Plasma](daemon.md#another-wallpaper-set-from-plasma) on that monitor. It goes back to what it showed before, or to its playlist.

## Performance

It also opens when you click the figures in the [status bar](#status-bar).

- **Now:** CPU, GPU and RAM, each with a line for the last 10 minutes, its average and its highest value. It is measured only with the window in view: the time it was minimized is left as a gap. It is lost when you close the window.
- **Each monitor:** whether the video is playing or why it is paused, and for how long.
- **How much was saved:** how long each video was paused, by reason, since the daemon started. It also counts with the window closed, and goes back to zero when the daemon restarts. Images, which use nothing while still, time with the computer asleep, and time with Plasma closed do not count.
- **Playing and paused:** what the videos use on your computer, measured both ways. It needs a minute of each with the window in view. For the second one, pause the wallpapers with "Pause", in the [tray icon](daemon.md#tray-icon), or with `miraishin-ctl pause`. If you change the wallpaper, the speed, the brightness, the frame limit or the monitors, it starts over.

Watts, money and a percentage saved are not shown: there is no way to know how much energy a single program uses, and the percentages would be made up.

On KDE Plasma, pauses caused by a window on top are decided by the wallpaper add-on, which tells the daemon when they start and end. This needs Plasma 6.2 or newer and, after updating Mirai Shin, logging out and back in once. Until then videos still pause, but how long those pauses last is not known.

## Settings

Every change takes effect at once. Except for the theme and the language, everything needs the daemon running.

- **Theme and language:** `miraishin-ctl` uses the same language. If you change it while the daemon is stopped, the daemon is told when it starts.
- **Show my wallpapers when I log in:** starts the daemon, not this window. It is off by default. How each system does it: [autostart](daemon.md#autostart).
- **Tray icon:** the [icon next to the clock](daemon.md#tray-icon). It is on by default. If this desktop has nowhere to show it, it says so here.
- **Wallpapers folder:** choosing another one does not move or delete anything. The wallpapers in the previous folder are no longer shown in the app, and come back if you return to it. If a monitor was showing a wallpaper that is not in the new folder, it shows a plain color and the app explains it. The folder cannot be changed while a file is being imported.
- **Use a lighter copy of the video** and **frames per second, at most:** to use less power ([details](daemon.md#compatible-copies-of-videos)). On KDE Plasma the frame limit is done with a copy of each video, which takes a while the first time.
- **Logs:** how much the daemon writes, and a button to open the folder with those files. They are not sent to anyone.

- **See the welcome again:** opens the screens from [the first time](#the-first-time) again. It is also a way to check what works on your computer after updating it.

## Status bar

At the bottom: what each monitor shows, how much Mirai Shin uses, your desktop, and whether the service is running. Clicking the figures opens [Performance](#performance).

- **Service** is the part that shows the wallpapers and keeps working when you close the window, plus the programs it opens to work (such as `ffmpeg`). What the window itself uses is not included.
- **CPU** is a percentage of the whole computer. **GPU** is the busiest engine of the graphics card, like in the Windows Task Manager. **RAM** is the memory only the service uses; on Linux, memory shared with other programs is split between them.
- **On KDE there is a second group, Plasma**, because Plasma is what draws the videos. It includes the panel and the rest of the desktop: the system does not say how much is only the wallpaper. The Flatpak runs isolated and cannot read it.
- What cannot be read says "not available", never zero. This is normal for the GPU in a virtual machine and with drivers that do not report it.

It is measured every 2 seconds, and only while the window is in view: closed or minimized, nothing is measured.

## Importing files

Use "Import files" or "Import folder", or drag them onto the window. Videos can be `mp4`, `webm` or `mkv`, and images `png`, `jpg`, `jpeg` or `webp`.

- The file **is copied** to your wallpapers folder: the original is not touched, and the wallpaper stays even if you delete it.
- **A folder:** before copying, the app shows what it has, how much it takes and what cannot be used. There you choose whether to include its subfolders and whether to add its name as a tag, also to the wallpapers you already had. Up to 1000 files at a time. Hidden files and links are skipped, and a subfolder that is already a [complete wallpaper](wallpaper-format.md) is not imported in pieces.
- **Repeated files:** a file identical to one in your library is not copied again, even if it has another name.
- **Cancelling:** what was already copied stays, and nothing is left half done.
- A damaged file is not imported, and the app says why. If your computer lacks what it needs to read a video, it is imported anyway, without a thumbnail.
- The daemon makes the copy: it goes on even if you close the window.
- On Linux the file picker is the one from your desktop, through `xdg-desktop-portal`. If it does not show up, install the portal for your desktop (for example `xdg-desktop-portal-gtk` on Sway) or drag the file.

## Removing a wallpaper

The button appears when you point at the thumbnail, and it always asks first. It deletes the folder of that wallpaper with everything in it, and **it cannot be undone**. If it was set on a monitor, that monitor is left without a wallpaper.

A folder without a `manifest.json` cannot be removed from the app: it could hold files of yours and not a wallpaper.

## "The wallpaper service is not running"

This is not an error: the daemon is not running. "Start the service" opens the `miraishin-daemon` that sits in the same folder as the app. If you start it some other way, the app connects by itself.

## Only one window

If you open the app when it is already open, the window you had comes to the front, even if it was minimized. On some Linux desktops, the system may only highlight it in the taskbar.

## Building

You need Node.js 22 and stable Rust. On Linux, also the WebKitGTK 4.1 development files (`libwebkit2gtk-4.1-dev` on Debian and Ubuntu, `webkit2gtk4.1-devel` on Fedora).

```
npm ci
npm run build:app
cd apps/app/src-tauri
cargo build
```

`npm run build:app` goes first because the interface is embedded in the executable. To use the start button, copy `miraishin-daemon` next to the built app, and `miraishin-tray` to have the tray icon.

`npm run dev:app` opens only the interface at `http://127.0.0.1:5194`, with sample data.

### Test package for Windows

```
npm run package:windows
```

Makes a zip in `dist/windows/` with the app, `miraishin-daemon`, `miraishin-tray`, `miraishin-ctl`, the video DLLs, `ffmpeg.exe`, the licenses and a `README.txt` in English (`LEEME.txt` in Spanish). It runs on 64-bit Windows; besides Node.js and Rust it needs the Windows SDK, which comes with the Visual C++ build tools.

Before that, `packaging/windows/dist/` must hold what [`build-libmpv.sh`](../packaging/windows/build-libmpv.sh) leaves: the DLLs, `ffmpeg.exe`, `licenses/` and `VERSIONES.txt`. The license texts of the code inside those DLLs are already in [`packaging/windows/licenses/`](../packaging/windows/licenses/LEEME-README.txt). Each file is compared with its SHA-256 in [`SHA256SUMS`](../packaging/windows/SHA256SUMS); if one is missing, extra or different, the command says so and makes nothing. If you build those pieces again, review the new files and update that list.

The command also checks that every DLL a program asks for is in the zip or belongs to Windows, and that no library is left without its license text. The programs in the zip do not need the Visual C++ package. They are not signed: Windows warns when you open them.
