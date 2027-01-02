# Problemas y soluciones

La app dice en pantalla qué pasa y cómo arreglarlo. Esta página lo junta todo, con el código que muestran [`miraishin-ctl`](daemon.md#miraishin-ctl) y el registro. Cuando un fondo no se puede mostrar, en ese monitor se ve un color grafito liso, el color de respaldo, y no se borra nada.

## La app no abre en Windows

| Qué ves | Qué hacer |
|---|---|
| Un aviso de que falta WebView2 | Es un componente gratuito de Microsoft que dibuja la ventana. Instálalo desde [su página](https://developer.microsoft.com/microsoft-edge/webview2/) y vuelve a abrir la app. Windows 11 lo trae. |
| «Falta el archivo del servicio de fondos (miraishin-daemon)» (`daemon_missing`) | Si abriste la app dentro del zip, descomprímelo completo en una carpeta y ábrela desde ahí. |
| «Windows protegió su PC» | El paquete de prueba no lleva firma digital. Si te lo pasó quien hace la app, elige «Más información» y «Ejecutar de todas formas». |

## El fondo no se ve

| Qué ves | Qué hacer |
|---|---|
| «El servicio de fondos está apagado» | Usa «Encender el servicio». Tu biblioteca y lo que elegiste siguen guardados. |
| «Las dos partes no son de la misma versión» | Actualiza y reinicia el equipo, para que el servicio nuevo tome su lugar. |
| KDE Plasma pide cerrar la sesión (`kde_plugin_needs_restart`) | Cierra tu sesión y vuelve a entrar, solo la primera vez: así Plasma ve el complemento de fondos. |
| «Tu escritorio todavía se está abriendo» (`desktop_waiting`) | Espera un momento: los fondos aparecen solos. |
| No se pudo hablar con KDE Plasma (`kde_plasma_unavailable`) | Cierra tu sesión y vuelve a entrar. |
| «Este monitor usa un fondo puesto desde Plasma» | No es un error: pusiste otro fondo en Plasma y Mirai Shin lo respeta. Para volver, elige ese monitor en Monitores y usa «Volver a poner». |
| No se pudo instalar el complemento de Plasma (`kde_plugin_install_failed`) | Revisa que `~/.local/share/plasma/wallpapers` se pueda escribir. |
| Tu sesión no usa Wayland (`no_wayland`) | Si tu pantalla de inicio de sesión ofrece una sesión «Wayland», elígela. X11 llega en una próxima versión. |
| Tu escritorio todavía no lo permite, por ejemplo GNOME (`no_layer_shell`) | Llega en una próxima versión. Lo que elijas queda guardado. |
| No se encontró el escritorio de Windows (`windows_no_desktop`) | El Explorador no está abierto. Al reiniciar el equipo se arregla. |
| El fondo no está en la carpeta de ahora (`wallpaper_not_found`) | Elige otro, o vuelve en Ajustes a la carpeta donde está. |

## Un video no se ve, o va a saltos

| Código | Qué pasa | Qué hacer |
|---|---|---|
| `mpv_unavailable` | Falta libmpv, que reproduce los videos | En Linux, instala el paquete `mpv` de tu distribución (el Flatpak ya lo trae). En Windows, falta `libmpv-2.dll` o una de las DLL que la acompañan junto a `miraishin-daemon.exe`: descomprime otra vez el zip completo. |
| `video_no_decoder` | Este equipo no puede leer ese formato | Prueba con otro, por ejemplo WebM. |
| `video_no_gpu`, `video_gl_failed` | No se pudo usar la tarjeta gráfica | Revisa su controlador. Las imágenes siguen funcionando. |
| `video_no_frames` | El video se abrió, pero no llegó nada a la pantalla | Prueba con un video de menor resolución, por ejemplo 720p. Pasa en máquinas virtuales o sin el controlador de la tarjeta gráfica. |
| `video_too_slow` | El equipo no da abasto | En Ajustes, pon «Usar una copia más liviana del video» en «Siempre», o prueba con un video de 720p. |
| `video_damaged`, `video_unplayable` | El archivo está dañado o no es un video | Vuelve a bajarlo o copiarlo. |
| `video_unreadable` | No se encuentra el archivo del video | Vuelve a leer la carpeta en Mi biblioteca. |
| `video_no_window` | El Explorador de Windows no respondió | Reinicia el Explorador: el fondo vuelve solo. |
| `copy_unavailable` | Hace falta una [copia compatible](daemon.md#copias-compatibles-de-los-videos) y no hay `ffmpeg` | En Linux, instala el paquete `ffmpeg` (el Flatpak ya lo trae). En Windows, falta `ffmpeg.exe` o una de las DLL que lo acompañan junto a `miraishin-daemon.exe`: descomprime otra vez el zip completo. |
| `copy_failed` | No se pudo hacer la copia compatible | Revisa el espacio libre en el disco y elige el fondo otra vez. |

Con `copy_unavailable` y `copy_failed` se muestra el video original, que gasta más. El color de respaldo queda para cuando el original tampoco se puede ver.

Después de instalar `mpv` o `ffmpeg` en Linux hay que **reiniciar el daemon**, porque los busca una sola vez, al arrancar. Lo más simple es reiniciar el equipo. También puedes usar «Salir» en el icono de la bandeja (o `miraishin-ctl shutdown`) y después «Encender el servicio» en la app.

## Videos HEVC (H.265) en Linux

Algunas distribuciones traen un `ffmpeg` sin lo necesario para leer HEVC. La app lo dice en la bienvenida y junto al video que no se pudo mostrar. Los demás formatos funcionan. El Flatpak ya trae todo.

La app no instala nada. Después de seguir los pasos de tu distribución, reinicia el equipo.

### Nobara

Actualiza el sistema con su actualizador y reinicia. El `ffmpeg` completo es parte de sus paquetes normales y llega con una actualización, según la guía que viene en el sistema (`/usr/share/nobara-updater/UPDATES.md`, «Media codecs»). Todavía no lo probamos.

### Fedora

Activa RPM Fusion y cambia `ffmpeg-free` por `ffmpeg`, como explica [la guía de RPM Fusion](https://rpmfusion.net/Howto/Multimedia). Todavía no lo probamos.

### openSUSE

Instala los códecs con `opi codecs`, como explica [la documentación de openSUSE](https://doc.opensuse.org/documentation/tumbleweed/codecs/). Todavía no lo probamos.

### Arch Linux, Manjaro

El paquete `ffmpeg` de la distribución ya lee HEVC. Visto en Manjaro.

### Otras distribuciones

Busca en la documentación de tu distribución cómo instalar el `ffmpeg` completo. Otra salida es convertir el video a WebM, que se ve en todas partes.

## El video está quieto

Lo más probable es que esté en pausa, para ahorrar energía. «Monitores» dice por qué: una app en pantalla completa, una ventana maximizada, la batería, la pantalla bloqueada o apagada, o una app con una [regla](daemon.md#reglas-por-app). Cuáles cuentan se elige en el panel de cualquier fondo, en «Pausar los videos».

Si dice «a mano», se pausó con `miraishin-ctl pause`: con `miraishin-ctl resume` o «Reanudar», en el icono de la bandeja, sigue.

## Una regla por app no actúa

| Código | Qué pasa | Qué hacer |
|---|---|---|
| `rules_no_window_list` | El escritorio no informa qué apps están abiertas (por ejemplo, GNOME) | No es un error: ahí no puede haber reglas por app. |
| `rules_old_plasma` | Hace falta Plasma 6.2 o más nuevo | Actualiza tu sistema. |
| `rules_dbus_name` | Otro programa usa el nombre de Mirai Shin en D-Bus, o el sistema no lo permitió | Cierra tu sesión y vuelve a entrar. Lo demás sigue funcionando. |
| `apps_need_wallpaper` | En KDE, quien ve las ventanas es el fondo, y ningún monitor tiene uno de Mirai Shin | Pon un fondo y vuelve a leer. |
| `apps_no_answer` | El escritorio no contestó | Si acabas de actualizar en KDE, cierra tu sesión y vuelve a entrar. |

Si no hay ningún código, puede que la app tenga otro nombre: ábrela, quita la regla y agrégala eligiéndola de la lista.

## No veo el icono junto al reloj

| Qué pasa | Qué hacer |
|---|---|
| En Windows está guardado en la flecha «^» de la barra de tareas | Arrástralo a la barra. |
| El escritorio no tiene dónde mostrarlo (`tray_no_host`) | En Waybar, agrega el módulo `tray`; en GNOME, instala la extensión AppIndicator. El icono aparece solo. No es un error: lo mismo se puede hacer desde la app o con `miraishin-ctl`. |
| Falta el programa del icono (`tray_missing`) | `miraishin-tray` va junto a `miraishin-daemon`. Vuelve a instalar la app o descomprime otra vez el zip completo. |
| El icono no se pudo abrir o se cerró solo (`tray_failed`) | En Ajustes, apaga y enciende «Mostrar el icono». |

## Mis fondos no vuelven al iniciar sesión

«Poner los fondos al iniciar sesión», en Ajustes, viene apagado.

- **Sway, Hyprland y parecidos** pueden necesitar una orden en su configuración: la app la muestra.
- **Si moviste la app** a otra carpeta, apaga la opción y vuelve a encenderla.
- **En Windows**, si lo deshabilitaste en el Administrador de tareas, habilítalo también ahí: la app no ve ese cambio.

Más en [autoarranque](daemon.md#autoarranque).

## No se puede importar un archivo

- **Formatos:** videos `mp4`, `webm` o `mkv`; imágenes `png`, `jpg`, `jpeg` o `webp`, de hasta 67 millones de píxeles.
- **Dañado o incompleto:** vuelve a bajarlo o copiarlo.
- **Sin espacio:** libera espacio en el disco. No queda nada a medias.
- **Ya está en tu biblioteca:** si el archivo es idéntico a otro que tienes, no se copia otra vez.
- **Una carpeta con más de 1000 archivos:** impórtala por partes, sin sus subcarpetas o eligiendo una más chica.

Los fondos con problemas de tu biblioteca se explican en [formato de fondo](wallpaper-format.md#problemas).

## Si sigue fallando

En Ajustes, en «Registro», elige «Detallado», repite lo que falla y abre la carpeta con el botón. El registro no se envía a nadie; puede tener nombres de tus carpetas, así que léelo antes de compartirlo. Puedes contarnos en [GitHub](https://github.com/decatrondev/mirai-shin/issues).
