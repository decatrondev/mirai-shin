# Problems and solutions

The app says on screen what is wrong and how to fix it. This page puts it all together, with the code that [`miraishin-ctl`](daemon.md#miraishin-ctl) and the logs show. When a wallpaper cannot be shown, that monitor shows a plain graphite color, the fallback color, and nothing is deleted.

## The app does not open on Windows

| What you see | What to do |
|---|---|
| A message saying WebView2 is missing | It is a free Microsoft component that draws the window. Install it from [its page](https://developer.microsoft.com/microsoft-edge/webview2/) and open the app again. Windows 11 includes it. |
| "The wallpaper service file (miraishin-daemon) is missing" (`daemon_missing`) | If you opened the app inside the zip, extract the whole zip to a folder and open it from there. |
| "Windows protected your PC" | The test package has no digital signature. If you got it from the people who make the app, choose "More info" and "Run anyway". |

## The wallpaper does not show

| What you see | What to do |
|---|---|
| "The wallpaper service is not running" | Click "Start the service". Your library and your choices are still saved. |
| "The two parts are not the same version" | Update, then restart the computer so the new service takes over. |
| KDE Plasma asks you to log out (`kde_plugin_needs_restart`) | Log out and back in, only the first time: that is how Plasma sees the wallpaper add-on. |
| "Your desktop is still opening" (`desktop_waiting`) | Wait a moment: the wallpapers show up on their own. |
| Could not talk to KDE Plasma (`kde_plasma_unavailable`) | Log out and back in. |
| "This monitor uses a wallpaper set from Plasma" | This is not an error: you set another wallpaper in Plasma and Mirai Shin respects it. To go back, choose that monitor in Monitors and set the previous one again. |
| The Plasma add-on could not be installed (`kde_plugin_install_failed`) | Check that `~/.local/share/plasma/wallpapers` is writable. |
| Your session does not use Wayland (`no_wayland`) | If your login screen offers a "Wayland" session, choose it. X11 comes in an upcoming version. |
| Your desktop does not allow it yet, for example GNOME (`no_layer_shell`) | It comes in an upcoming version. What you choose is saved. |
| The Windows desktop was not found (`windows_no_desktop`) | File Explorer is not running. Restarting the computer fixes it. |
| The wallpaper is not in the current folder (`wallpaper_not_found`) | Choose another one, or go back in Settings to the folder that has it. |

## A video does not show, or stutters

| Code | What happens | What to do |
|---|---|---|
| `mpv_unavailable` | libmpv, which plays the videos, is missing | On Linux, install your distribution's `mpv` package (the Flatpak includes it). On Windows, `libmpv-2.dll` or one of the DLLs that go with it is missing next to `miraishin-daemon.exe`: extract the whole zip again. |
| `video_no_decoder` | This computer cannot read that format | Try another format, for example WebM. |
| `video_no_gpu`, `video_gl_failed` | The graphics card could not be used | Check its driver. Images still work. |
| `video_no_frames` | The video opened, but nothing reached the screen | Try a lower-resolution video, for example 720p. It happens in virtual machines or without the graphics card driver. |
| `video_too_slow` | The computer cannot keep up | In Settings, set "Use a lighter copy of the video" to "Always", or try a 720p video. |
| `video_damaged`, `video_unplayable` | The file is damaged, or is not a video | Download or copy it again. |
| `video_unreadable` | The video file is missing | Read the folder again in My library. |
| `video_no_window` | Windows Explorer did not respond | Restart Explorer: the wallpaper comes back by itself. |
| `copy_unavailable` | A [compatible copy](daemon.md#compatible-copies-of-videos) is needed and there is no `ffmpeg` | On Linux, install the `ffmpeg` package (the Flatpak includes it). On Windows, `ffmpeg.exe` or one of the DLLs that go with it is missing next to `miraishin-daemon.exe`: extract the whole zip again. |
| `copy_failed` | The compatible copy could not be made | Check the free disk space and choose the wallpaper again. |

With `copy_unavailable` and `copy_failed`, the original video is shown, which uses more power. The fallback color is left for when the original cannot be shown either.

After installing `mpv` or `ffmpeg` on Linux you have to **restart the daemon**, because it looks for them only once, when it starts. The simplest way is to restart the computer. You can also use "Quit" on the tray icon (or `miraishin-ctl shutdown`) and then "Turn on the service" in the app.

## HEVC (H.265) videos on Linux

Some distributions ship an `ffmpeg` without what it takes to read HEVC. The app says so in the welcome and next to the video that could not be shown. Other formats work. The Flatpak already includes everything.

The app does not install anything. After following the steps for your distribution, restart the computer.

### Nobara

Update the system with its updater and restart. The full `ffmpeg` is part of its normal packages and arrives with an update, according to the guide that comes with the system (`/usr/share/nobara-updater/UPDATES.md`, "Media codecs"). We have not tested it yet.

### Fedora

Enable RPM Fusion and swap `ffmpeg-free` for `ffmpeg`, as explained in [the RPM Fusion guide](https://rpmfusion.net/Howto/Multimedia). We have not tested it yet.

### openSUSE

Install the codecs with `opi codecs`, as explained in [the openSUSE documentation](https://doc.opensuse.org/documentation/tumbleweed/codecs/). We have not tested it yet.

### Arch Linux, Manjaro

The distribution's `ffmpeg` package already reads HEVC. Seen on Manjaro.

### Other distributions

Look in your distribution's documentation for how to install the full `ffmpeg`. Another way out is converting the video to WebM, which plays everywhere.

## The video is still

It is probably paused, which saves power. "Monitors" says why: an app in full screen, a maximized window, battery, a locked or turned off screen, or an app with a [rule](daemon.md#app-rules). You choose which ones count in the panel of any wallpaper, under "Pause videos".

If it says "by you", it was paused with `miraishin-ctl pause`: `miraishin-ctl resume`, or "Resume" in the tray icon, plays it again.

## An app rule does nothing

| Code | What happens | What to do |
|---|---|---|
| `rules_no_window_list` | The desktop does not report which apps are open (for example, GNOME) | This is not an error: app rules are not possible there. |
| `rules_old_plasma` | Plasma 6.2 or newer is needed | Update your system. |
| `rules_dbus_name` | Another program is using the Mirai Shin name on D-Bus, or the system did not allow it | Log out and back in. Everything else keeps working. |
| `apps_need_wallpaper` | On KDE the wallpaper is what sees the windows, and no monitor has a Mirai Shin one | Apply a wallpaper and read again. |
| `apps_no_answer` | The desktop did not answer | If you just updated on KDE, log out and back in. |

If there is no code, the app may have another name: open it, remove the rule and add it again by choosing it from the list.

## I do not see the icon next to the clock

| What happens | What to do |
|---|---|
| On Windows it is kept under the "^" arrow in the taskbar | Drag it out to the taskbar. |
| The desktop has nowhere to show it (`tray_no_host`) | In Waybar, add the `tray` module; on GNOME, install the AppIndicator extension. The icon appears on its own. This is not an error: the same can be done from the app or with `miraishin-ctl`. |
| The icon's program is missing (`tray_missing`) | `miraishin-tray` goes next to `miraishin-daemon`. Install the app again or extract the whole zip again. |
| The icon could not open or closed on its own (`tray_failed`) | In Settings, turn "Show the icon" off and on. |

## My wallpapers do not come back when I log in

"Show my wallpapers when I log in", in Settings, is off by default.

- **Sway, Hyprland and similar desktops** may need a command in their configuration: the app shows it.
- **If you moved the app** to another folder, turn the option off and on again.
- **On Windows**, if you disabled it in the Task Manager, enable it there too: the app does not see that change.

More in [autostart](daemon.md#autostart).

## A file cannot be imported

- **Formats:** videos `mp4`, `webm` or `mkv`; images `png`, `jpg`, `jpeg` or `webp`, up to 67 million pixels.
- **Damaged or incomplete:** download or copy it again.
- **No space:** free some disk space. Nothing is left half done.
- **It is already in your library:** if the file is identical to one you have, it is not copied again.
- **A folder with more than 1000 files:** import it in parts, without its subfolders or choosing a smaller one.

Wallpapers with problems in your library are explained in [wallpaper format](wallpaper-format.md#problems).

## If it still fails

In Settings, under "Logs", choose "Detailed", repeat what fails and open the folder with the button. The logs are not sent to anyone; they may contain the names of your folders, so read them before sharing them. You can tell us about it on [GitHub](https://github.com/decatrondev/mirai-shin/issues).
