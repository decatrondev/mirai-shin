# Daemon and `miraishin-ctl`

> In development: the daemon shows still images on KDE Plasma (through its own Plasma wallpaper add-on), Sway and Hyprland (Wayland with `wlr-layer-shell`), and on Windows. Videos play on all of them. It has been tested on KDE Plasma and on Windows 11; on Sway only without a real screen, and on Hyprland and Windows 10 not yet. X11 and GNOME come in upcoming versions.

## Daemon

`miraishin-daemon` runs in the background, separate from the app, so the wallpaper keeps going when the app is closed. On start it:

1. Reads the settings.
2. Opens the library (and migrates it if needed, making a backup first).
3. Scans the wallpapers folder.
4. Puts back the wallpaper chosen for each monitor.
5. Listens for the app and `miraishin-ctl`.

Only one daemon runs per user. A second one exits with code `3` and leaves the first one untouched.

## `miraishin-ctl`

A console tool to talk to the daemon, shipped with the app for diagnostics and support.

| Command | What it does |
|---|---|
| `status` | Daemon version, uptime, wallpapers folder, how many wallpapers are valid or have problems, license, whether this desktop can show the wallpaper (and why not), and whether the computer is plugged in or on battery |
| `list` | Every wallpaper in the library; the ones with problems show their [codes](wallpaper-format.md#problems) |
| `rescan` | Reads the wallpapers folder again (a wallpaper on screen that changed is drawn again) |
| `outputs` | Monitors (name, size, scale) and what each one shows |
| `set <folder> [--monitor <name>] [--mode <mode>]` | Sets a wallpaper. Without `--monitor`, the same one on all monitors (and drops what each monitor had). Modes: `fill` (default, crops), `fit` (borders), `stretch`, `center` (real size) |
| `clear [--monitor <name>]` | Removes the wallpaper. With `--monitor`, that monitor stays without one even if there is one for all |
| `pause [--monitor <name>]` | Pauses the video wallpaper (the last frame stays on screen) until `resume` or until the daemon restarts. Images do not change. `outputs` shows `paused: by you` |
| `resume [--monitor <name>]` | Plays again what `pause` stopped. Resuming one monitor while all were paused leaves the others paused |
| `speed <n>` | Video speed on every monitor, from 0.25 to 4 (`1` = normal; `1.5` or `1,5`). Saved in the settings |
| `brightness <n>` | Video brightness on every monitor, from -100 (black) to 100 (white); `0` = normal. Saved in the settings |
| `fps <n>` | At most that many frames per second on every monitor, from 1 to 240; `fps off` removes the limit. Saved in the settings |
| `playlists` | Wallpaper playlists: number, name, how often they change, whether they go in order or shuffled, and which monitors use them. For the ones by time of day, also their parts and which one is running. Create and edit them in the [app](app.md#playlists) |
| `play <number> [--monitor <name>] [--mode <mode>]` | Uses that playlist: the wallpaper changes on its own. Without `--monitor`, on every monitor at once, with the same wallpaper. `play off` stops changing and keeps the current wallpaper |
| `next [--monitor <name>]` | Goes to the next wallpaper in the playlist now, on every monitor that uses one, or only on the one you say. If that one follows the playlist of every monitor, they all move. The time starts counting again |
| `ping` | Checks that the daemon answers |
| `shutdown` | Stops the daemon. On Sway, Hyprland and Windows the wallpapers are removed; on KDE Plasma the last one stays |

The folder is the one shown by `list`; the monitor name, the one shown by `outputs`. A new monitor gets the wallpaper chosen for all. If an image cannot be read, that monitor shows a solid graphite color and `outputs` shows the problem code.

A video wallpaper loops without sound and uses the same modes. Where videos are not available yet, the monitor shows the graphite color and `outputs` says so (`video_unsupported`, not an error); if the video file is missing, the code is `video_unreadable`.

On Sway and Hyprland videos are played by libmpv (the Flatpak includes it; elsewhere install your distribution's `mpv` package) and drawn with the graphics card through EGL. Monitors showing the same video with the same mode share one player, so the video is decoded once. Codes: `mpv_unavailable` (libmpv missing), `video_no_gpu` (EGL not available), `video_no_decoder` (format or codec not available, try WebM), `video_unplayable` (damaged file or not a video). `MIRAISHIN_MPV_LOG=v` sends mpv's detailed messages to the log, for diagnosis.

Where the wallpaper cannot be shown yet (X11, GNOME), `set` still saves the choice and `status` explains why; it is not an error.

On KDE Plasma the daemon installs its wallpaper add-on in `~/.local/share/plasma/wallpapers/` and switches each screen to it; `clear` gives the screen back the wallpaper type it had before. The first time, Plasma may need a restart (log out and back in) to see the add-on: `status` says so. Videos are played by Plasma inside the add-on (Qt Multimedia), with the decoders your distribution installs. When you change videos, the previous one stays on screen until the new one has its first frame. The add-on tells the daemon whether the video is really showing, and `outputs` explains it when it is not: `video_no_decoder` (Plasma has no decoder for that format, for example HEVC on some distributions; the screen shows the graphite color), `video_no_frames` (the video opened but no frame reached the screen in 10 seconds; graphite color) and `video_too_slow` (fewer than 80 % of the frames and fewer than 24 per second reach the screen, so it stutters; common in virtual machines). None of these is an error in the app: a lower-resolution video (for example 720p) or WebM usually works.

### Another wallpaper set from Plasma

If you set another wallpaper by hand on KDE Plasma (an image, a color…), Mirai Shin releases that monitor: it does not change it, pause it or count it, and a playlist does not cover it. The other monitors stay the same. It stays released when the daemon restarts, and "Quit" does not touch it.

To go back: set the previous wallpaper again in Monitors, choose any wallpaper or playlist for that monitor or for all, use `miraishin-ctl set`, or choose Mirai Shin in Plasma's wallpaper window. After going back, "Quit" returns the last one you set by hand. Plasma remembers the settings of each wallpaper type separately, so it comes back with your image.

The add-on tells the daemon over D-Bus when it appears, when it goes away, and each time it pauses the video because of a window or resumes it; nothing is polled. On Plasma 6.0 and 6.1 it cannot tell: the daemon checks when the monitors are read and before changing a wallpaper. Switching to another KDE activity does not count as changing the wallpaper. Playlists and pauses stay where ours was; what you choose in the app is also set on the activity you are looking at, and "Quit" gives each one its own back. If you change it while Mirai Shin is off, it sets the one you had chosen in the app when it starts.

On Windows the daemon puts one window per monitor behind the desktop icons; clicks go to the icons and to the desktop as usual. Windows has two desktop layouts and the daemon detects which one is there: `status` shows `windows_raised` (Windows 11 24H2 and later) or `windows_classic` (Windows 10, Windows 11 up to 23H2). Videos are drawn by libmpv (`libmpv-2.dll`, next to the daemon) with Direct3D 11; without it, a video shows the fallback color and `outputs` says why. If File Explorer restarts, the wallpaper comes back by itself, videos included. If the wallpaper does not show, the variable `MIRAISHIN_WORKERW` changes what the daemon asks Explorer to prepare: `auto` (default), `none`, or two numbers such as `0,0` or `0xD,1`; it is only a diagnostic aid.

A paused video stops decoding: on Sway and Hyprland mpv pauses (if two monitors share the same video and only one is paused, mpv keeps playing for the other and the paused one stops drawing); on KDE Plasma the add-on pauses its player; on Windows each monitor's mpv pauses and stops drawing. `outputs` shows why each monitor is paused.

Add `--json` to print the daemon's raw answer. Exit codes: `0` ok, `1` error, `2` the daemon is not running (not a failure). The texts follow the language in the settings or, if it is `system`, the system language: the one in `LC_ALL` or `LANG` and, on Windows without those variables, the one Windows shows its menus in. Spanish if it is Spanish; English for any other.

## Tray icon

`miraishin-tray` is a small separate program: the daemon opens it, and it closes with the daemon. It is next to the clock even if the app is closed. It is on by default and is removed in the [app settings](app.md#settings).

![The Mirai Shin icon in the KDE Plasma tray, with its menu open](images/tray-plasma-en.png)

- **Click** opens the app, or brings it to the front if it is already open. **Right click** opens the menu.
- **Pause** and **Resume** do the same as `pause` and `resume`, on every monitor. If the video is paused for another reason, such as battery, the menu says so.
- **Next in playlist** does the same as `next`. It is grayed out if no playlist in use has another wallpaper.
- **Quit** closes the icon, stops the daemon and removes the wallpapers; on KDE Plasma, the wallpaper you had before comes back. What you chose is kept, and returns when the daemon starts. It does not change autostart.

On Linux it uses `StatusNotifierItem`: KDE Plasma shows it, and so do Waybar with its `tray` module, swaybar if your distribution built it with a tray, and GNOME with the AppIndicator extension. If nothing can show it, that is not an error: the icon waits, and appears on its own once there is a tray. On Windows it may be kept under the "^" arrow in the taskbar; drag it out to see it always.

## Autostart

Turned on in the [app settings](app.md#settings); it is off by default. It starts `miraishin-daemon --autostart` when you log in, without opening the app. With that argument the daemon waits up to a minute for the desktop to be ready.

- **Linux:** a file in `~/.config/autostart/` that points to where the daemon is now. If you move the app to another folder, turn it off and on again. If you disable it from your desktop, the app shows it as off too.
- **Sway, Hyprland and similar desktops** do not always read that folder: the app shows the command to add to the desktop's configuration.
- **Flatpak:** the desktop is asked (`Background` portal), and it may not accept. The portal does not say how it is now, so the app shows its last answer.
- **Windows:** the user's `Run` key in the Windows registry. If you disable it in the Task Manager, the app does not see that change.

## Playlists

The daemon makes the changes, so they keep going with the app closed. It does not keep checking the clock: it sleeps until the next change.

- The time between changes goes from 1 minute to 30 days. There can be up to 100 playlists, with up to 500 wallpapers each.
- When shuffled, none repeats until all of them have been shown.
- By time of day, it uses the time of the computer. With daylight saving time the clock rules: if an hour is skipped, the part of the day starts when the next one comes; if it is repeated, what goes with it repeats too. If you change the time or the zone by hand, it takes up to 10 minutes to notice.
- When the computer starts, wakes up or is unlocked, it goes straight to the current part of the day, without going through the ones it missed.
- If nobody can see the screen (locked session, monitor off or disconnected, computer asleep), it waits. When you are back, if a change was due, it changes only once. A fullscreen app does not hold changes back.
- Wallpapers that are missing or have problems are skipped.
- Setting a wallpaper by hand (`set`) or removing it (`clear`) makes that monitor stop following the playlist.

## Files

| What | Linux | Windows |
|---|---|---|
| Settings | `~/.config/net.decatron.MiraiShin/settings.toml` | `%APPDATA%\net.decatron.MiraiShin\settings.toml` |
| Library | `~/.local/share/net.decatron.MiraiShin/library.db` | `%APPDATA%\net.decatron.MiraiShin\library.db` |
| Backups before migrating (last 5) | `…/backups/` | `…\backups\` |
| Thumbnails (can be deleted: they are made again) | `…/thumbnails/` | `…\thumbnails\` |
| Logs (one per day, last 7) | `…/logs/` | `…\logs\` |
| IPC | `$XDG_RUNTIME_DIR/app/net.decatron.MiraiShin/daemon.sock` (only your user) | named pipe `\\.\pipe\net.decatron.MiraiShin-<user>` |

The library also keeps what was chosen for each monitor and the playlists.

Thumbnails are made when the app asks for them, one at a time and only once. Video thumbnails come from a frame that libmpv extracts, without using the graphics card, in a separate process that ends right away: an odd file cannot close the daemon. If the wallpaper brings its own image (`preview`), that one is used.

Favorites and tags are kept there too, not in the wallpapers: they go with the wallpaper's `id`, so they stay if the folder is renamed or the disk is missing for a while. `miraishin-ctl list` shows them.

The library is only an index: the wallpaper folders are the truth. If the library file gets damaged, it is set aside as `library.db.danada-<date>` and rebuilt from the folders.

## Settings (`settings.toml`)

```toml
wallpapers_dir = "/home/ana/Wallpapers"  # optional; default: the folder above
language = "system"                       # system, es, en
log_level = "info"                        # error, warn, info, debug, trace
video_saver = "auto"                      # auto, on, off (see "Compatible copies")
tray = true                               # tray icon
welcome = "done"                      # first-time welcome: pending or done. Without the key, it does not appear
pause_on_fullscreen = true                # pause the video when an app is in full screen on that monitor
pause_on_maximized = true                 # … when a window is maximized on that monitor
pause_on_battery = true                   # … when the computer runs on battery
pause_on_lock = true                      # … when the session is locked
pause_on_screen_off = true                # … when that monitor's screen is off
pause_on_covering = false                 # … when a window covers 90% or more of that monitor
pause_on_active_window = false            # … when any window is active on that monitor
speed = 1                                 # video speed, 0.25 to 4
brightness = 0                            # video brightness, -100 (black) to 100 (white)
fps_limit = 0                             # frames per second at most, up to 240; 0 = no limit

[[app_rules]]                             # one per rule; they go at the end of the file
app = "eldenring.exe"                     # the .exe on Windows; on Linux, the name the desktop gives it
name = "Elden Ring"                       # how it is shown
when = "open"                             # open, front
action = "pause"                          # pause, light (light copy)
place = "all"                             # all (every monitor), app (only where it is)
on = true
```

All these keys can also be changed from the app, and take effect at once. **Battery** works on Linux: the daemon asks UPower (the Flatpak has permission to talk to it) and pauses the videos as soon as the charger is unplugged, and plays them again when it is plugged back in; `outputs` shows `paused: on battery`. A pause made with `pause` wins: plugging in does not undo it. If the system has no UPower, `status` says the power source is unknown and videos are not paused on battery. **Full screen** works on KDE Plasma, Sway and Hyprland, and pauses only the monitor where the window is (a maximized window does the same, unless `pause_on_maximized = false`; a normal window on top does not pause). On KDE the wallpaper add-on sees the windows of its screen, on the virtual desktop and activity being shown, and pauses by itself; minimized windows do not count. On Sway and Hyprland the daemon reads the window list (`wlr-foreign-toplevel`): a full-screen window pauses its monitor while it is the active window, or while the active window is on another monitor (a game on one monitor stays paused when you click on the other); a full-screen window left on a hidden workspace does not pause anything. If you switch to an empty workspace, the video plays again. `outputs` shows `paused: app in full screen`. **Lock** works on Linux through logind (the Flatpak has permission to talk to it): locking the session pauses the videos on every monitor and unlocking plays them again; `outputs` shows `paused: screen locked` and `status` says whether locking is detected. KDE Plasma and GNOME tell logind when they lock; swaylock does not do it by itself, so on Sway locking may not be detected. **Screen off** works on KDE Plasma (`org_kde_kwin_dpms`), Sway and Hyprland (`wlr-output-power-management`) and pauses only the monitor that is off. **Before the computer sleeps** every video is paused, and they play again on wake (`paused: computer asleep`); this has no setting.

**On Windows** the system announces each change; nothing is polled. Battery: `GUID_ACDC_POWER_SOURCE`, and battery saver counts as battery. Lock: `WTS_SESSION_LOCK`/`UNLOCK`. Screen off: `GUID_SESSION_DISPLAY_STATUS`; Windows reports it for all screens at once, so every monitor pauses together. Full screen and maximized: Windows tells the daemon when the active window changes or a window moves, is resized, minimized or restored (`SetWinEventHook`). The daemon then reads the windows and pauses each monitor that has a visible window maximized or covering the whole monitor, the same rule as on KDE. Windows on other virtual desktops, minimized windows, tool windows and click-through overlays do not count. A game in exclusive full screen also counts (`SHQueryUserNotificationState`). Sleep needs nothing: Windows suspends the whole process.

**Speed, brightness and frame limit** apply to every video at once, and `status` shows them. On Sway and Hyprland mpv does all three: the limit drops the extra frames before drawing (a 24 fps video with a limit of 30 stays at 24), and a lower limit uses less CPU (measured with a 60 fps video: 30 frames used about 20 % less, 15 frames about half). On KDE Plasma speed and brightness are applied by the wallpaper add-on (brightness is a black or white layer over the video, not drawn when it is 0). Plasma's player cannot limit frames, so the daemon makes a copy of the video at that rate once per wallpaper (the same mechanism as compatible copies; meanwhile the previous video keeps playing, and `outputs` shows `copy at 30 frames per second`). A video that already has no more frames than the limit plays as it is. If the copy cannot be made, the video plays without the limit. On Windows mpv does all three, as on Sway.

Every key is optional. An invalid value uses its default and is noted in the log. Keys this version does not know are kept when the settings are saved. If the file cannot be read, it is not overwritten: the change lasts until the daemon restarts, and the app says so. `RUST_LOG` overrides `log_level` for debugging.

## App rules

They act on the videos while a chosen app is open or in front. You create them [from the app](app.md#my-library).

- **How the app is recognized:** on Windows, by the name of its `.exe`. On Linux, by the identifier the desktop gives it (`org.kde.kate`, `steam_app_1245620`). Proton games without a Steam number are all called `steam_proton`, and with gamescope they are all called `gamescope`: a rule with that name applies to all of them.
- **"Open"** means it has a window, even minimized or on another virtual desktop. **"Only where it is"** does not count those two.
- **Pausing wins over the light copy** if two rules apply at once.
- **The light copy** is prepared when the rule is created or the wallpaper changes, never while the app is open. Until it is ready, or if it cannot be made, the rule pauses. After you close the app, it waits about 10 seconds before going back to the original.
- `outputs` and the tray menu say "Elden Ring is open".

| Desktop | App rules | Active window | Window covering 90% |
|---|---|---|---|
| Windows | Yes | Yes | Yes |
| KDE Plasma 6.2 or newer | Yes, with a Mirai Shin wallpaper on some monitor | Yes | Yes |
| Sway, Hyprland | Yes; they do not report whether a window is on another workspace, so there it counts as visible | Yes | No |
| GNOME | No | No | No |

On KDE the wallpaper add-on tells the daemon over D-Bus (`net.decatron.MiraiShin`), and the daemon only believes Plasma. If the name is taken or the system refuses it, only the rules stop working (`rules_dbus_name`) and how long window pauses last is not known.

**Privacy:** the daemon looks at which windows there are only if you have a rule or while you are choosing the app. That list is not saved or logged, and window titles are not read. Only what you put in your rules is saved.

## Compatible copies of videos

If this computer cannot play a video well, the daemon makes a copy of it once, in VP9 (WebM, a free format every distribution includes), and plays that copy. The original is never changed. It goes up one step at a time: the original, then a copy at the size of the largest monitor, then a power-saving copy (720p, 30 frames per second). On KDE Plasma it steps up when Plasma reports `video_no_decoder`, `video_no_frames` or `video_too_slow` (it asks 3, 10 and 22 seconds after showing the video). While the copy is being made, the previous wallpaper stays and `outputs` shows the progress; when it is ready it replaces the old one without a gap. On a computer with a fast processor a copy takes less time than the video lasts (a Ryzen 5 3500U converts 20 seconds of 4K video in about 14 seconds).

`video_saver`: `auto` (default) starts with the power-saving copy when the computer has no real graphics card (a virtual machine, or no graphics card at all) and otherwise steps up only if needed; `on` always uses the power-saving copy; `off` never uses it (at most the copy at monitor size). When you leave `on`, the power-saving copies are deleted; any that is needed is made again. When playback would start with the power-saving copy (`auto` with no real graphics card, or `on`) but the video already is like that (up to 1280×720 and 30 frames per second, in H.264, VP8, VP9 or AV1), the original plays without converting it, and the copy is made only if KDE Plasma reports that it does not play. HEVC video is always copied, because some distributions do not ship its decoder. Copies live in `video-copies/` inside the app's data folder; they can be deleted, and they are made again when needed. When a wallpaper's video changes, its old copy is deleted as soon as the new one is made; copies of removed wallpapers are deleted the next time the daemon starts. Codes: `video_damaged` (the video file is damaged or incomplete, for example a download that was cut short: `ffmpeg` cannot open it; download or copy it again), `copy_failed` (it could not be converted for another reason, for example the disk is full; choosing the wallpaper again tries once more) and `copy_unavailable` (there is no `ffmpeg`; the Flatpak includes it). With these last two, the original plays and `outputs` says so; the fallback color is left for when the original cannot be shown either.
