# Daemon y `miraishin-ctl`

> En desarrollo: el daemon muestra imágenes fijas en KDE Plasma (con su propio complemento de fondo de Plasma), Sway y Hyprland (Wayland con `wlr-layer-shell`), y en Windows. Los videos se reproducen en todos ellos. Está probado en KDE Plasma y en Windows 11; en Sway solo sin una pantalla real, y en Hyprland y Windows 10 todavía no. X11 y GNOME llegan en próximas versiones.

## Daemon

`miraishin-daemon` corre en segundo plano, aparte de la app, para que el fondo siga aunque se cierre la app. Al arrancar:

1. Lee los ajustes.
2. Abre la biblioteca (y la migra si hace falta, con un respaldo antes).
3. Recorre la carpeta de fondos.
4. Vuelve a poner el fondo elegido en cada monitor.
5. Queda atento a la app y a `miraishin-ctl`.

Corre un solo daemon por usuario. Un segundo sale con el código `3` y no toca al primero.

## `miraishin-ctl`

Herramienta de consola para hablar con el daemon. Se entrega con la app, para diagnóstico y soporte.

| Comando | Qué hace |
|---|---|
| `status` | Versión del daemon, tiempo encendido, carpeta de fondos, cuántos fondos son válidos o tienen problemas, licencia, si este escritorio puede mostrar el fondo (y si no, por qué), y si el equipo está con cargador o con batería |
| `list` | Todos los fondos de la biblioteca; los que tienen problemas muestran sus [códigos](wallpaper-format.md#problemas) |
| `rescan` | Vuelve a leer la carpeta de fondos (un fondo en pantalla que cambió se vuelve a dibujar) |
| `outputs` | Monitores (nombre, tamaño, escala) y lo que muestra cada uno |
| `set <carpeta> [--monitor <nombre>] [--mode <modo>]` | Pone un fondo. Sin `--monitor`, el mismo en todos (y se olvida lo que tenía cada monitor). Modos: `fill` (rellenar, por defecto, recorta), `fit` (ajustar, con bordes), `stretch` (estirar), `center` (centrar, tamaño real) |
| `clear [--monitor <nombre>]` | Quita el fondo. Con `--monitor`, ese monitor queda sin fondo aunque haya uno para todos |
| `pause [--monitor <nombre>]` | Pausa el video de fondo (queda el último cuadro en pantalla) hasta `resume` o hasta reiniciar el daemon. Las imágenes no cambian. `outputs` muestra `en pausa: a mano` |
| `resume [--monitor <nombre>]` | Vuelve a reproducir lo que pausó `pause`. Reanudar un monitor cuando estaban todos en pausa deja en pausa a los demás |
| `speed <n>` | Velocidad del video en todos los monitores, de 0,25 a 4 (`1` = normal; vale `1.5` o `1,5`). Se guarda en los ajustes |
| `brightness <n>` | Brillo del video en todos los monitores, de -100 (negro) a 100 (blanco); `0` = normal. Se guarda en los ajustes |
| `fps <n>` | Como mucho esa cantidad de cuadros por segundo en todos los monitores, de 1 a 240; `fps off` quita el límite. Se guarda en los ajustes |
| `playlists` | Listas de fondos: número, nombre, cada cuánto cambian, si van en orden o al azar y en qué monitores se usan. De las que van por hora del día, también sus franjas y cuál es la de ahora. Se crean y se editan desde la [app](app.md#listas) |
| `play <número> [--monitor <nombre>] [--mode <modo>]` | Usa esa lista: el fondo cambia solo. Sin `--monitor`, en todos los monitores a la vez, con el mismo fondo. `play off` deja de cambiar y queda el fondo que se ve |
| `next [--monitor <nombre>]` | Pasa ya al siguiente fondo de la lista, en cada monitor que usa una, o solo en el que digas. Si ese sigue la lista de todos, avanzan todos. El tiempo empieza a contar de nuevo |
| `ping` | Comprueba que el daemon responde |
| `shutdown` | Apaga el daemon. En Sway, Hyprland y Windows los fondos se quitan; en KDE Plasma queda puesto el último |

La carpeta es la que muestra `list`; el nombre del monitor, el que muestra `outputs`. Un monitor nuevo recibe el fondo elegido para todos. Si una imagen no se puede leer, ese monitor muestra un color grafito y `outputs` muestra el código del problema.

Un fondo de video se repite en bucle, sin sonido, y usa los mismos modos. Donde los videos todavía no están disponibles, el monitor muestra el color grafito y `outputs` lo explica (`video_unsupported`, no es un error); si falta el archivo del video, el código es `video_unreadable`.

En Sway y Hyprland los videos los reproduce libmpv (el Flatpak la trae; fuera de él, instala el paquete `mpv` de tu distribución) y se dibujan con la tarjeta gráfica por EGL. Los monitores que muestran el mismo video con el mismo modo comparten un reproductor, así que el video se decodifica una sola vez. Códigos: `mpv_unavailable` (falta libmpv), `video_no_gpu` (EGL no disponible), `video_no_decoder` (formato o códec no disponible, prueba WebM), `video_unplayable` (archivo dañado o no es un video). `MIRAISHIN_MPV_LOG=v` manda los mensajes detallados de mpv al registro, para diagnóstico.

Donde todavía no se puede mostrar el fondo (X11 y GNOME), `set` guarda igual lo elegido y `status` explica por qué; no es un error.

En KDE Plasma el daemon instala su complemento de fondo en `~/.local/share/plasma/wallpapers/` y cambia cada pantalla a ese tipo de fondo; `clear` le devuelve a la pantalla el tipo de fondo que tenía antes. La primera vez, Plasma puede necesitar reiniciarse (cerrar sesión y volver a entrar) para ver el complemento: `status` lo avisa. Los videos los reproduce Plasma dentro del complemento (Qt Multimedia), con los decodificadores que instala tu distribución. Al cambiar de video, el anterior sigue en pantalla hasta que el nuevo tiene su primer cuadro. El complemento le dice al daemon si el video de verdad se ve, y `outputs` lo explica cuando no: `video_no_decoder` (Plasma no tiene decodificador para ese formato, por ejemplo HEVC en algunas distribuciones; la pantalla muestra el color grafito), `video_no_frames` (el video se abrió pero en 10 segundos no llegó ni un cuadro a la pantalla; color grafito) y `video_too_slow` (llega menos del 80 % de los cuadros y menos de 24 por segundo, así que se ve a saltos; pasa mucho en máquinas virtuales). Ninguno es un error de la app: un video de menor resolución (por ejemplo 720p) o WebM suele funcionar.

### Otro fondo puesto desde Plasma

Si en KDE Plasma pones otro fondo a mano (una imagen, un color…), Mirai Shin suelta ese monitor: no lo cambia, no lo pausa, no lo cuenta, y una lista no lo tapa. Los demás monitores siguen igual. Sigue suelto al reiniciar el daemon, y «Salir» no lo toca.

Para volver: «Volver a poner» en Monitores, elegir cualquier fondo o lista para ese monitor o para todos, `miraishin-ctl set`, o elegir Mirai Shin en la ventana de fondos de Plasma. Después de volver, «Salir» devuelve lo último que pusiste a mano. Plasma recuerda aparte los ajustes de cada tipo de fondo, así que vuelve con tu imagen.

El complemento le avisa al daemon por D-Bus al aparecer, al irse y cada vez que pausa el video por una ventana o lo sigue; no se pregunta a cada rato. En Plasma 6.0 y 6.1 no puede avisar: el daemon lo comprueba al mirar los monitores y antes de cambiar un fondo. Pasar a otra actividad de KDE no cuenta como cambiar el fondo. Las listas y las pausas siguen donde estaba el nuestro; lo que eliges en la app queda también en la actividad que estás viendo, y «Salir» le devuelve a cada una el suyo. Si lo cambias con Mirai Shin apagado, al encenderlo vuelve a poner el que habías elegido en la app.

En Windows el daemon pone una ventana por monitor detrás de los íconos del escritorio; los clics llegan a los íconos y al escritorio como siempre. Windows tiene dos formas del escritorio y el daemon detecta cuál hay: `status` muestra `windows_raised` (Windows 11 24H2 en adelante) o `windows_classic` (Windows 10 y Windows 11 hasta 23H2). Los videos los dibuja libmpv (`libmpv-2.dll`, junto al daemon) con Direct3D 11; sin ella, un video muestra el color de respaldo y `outputs` dice por qué. Si el Explorador se reinicia, el fondo vuelve solo, también los videos. Si el fondo no se ve, la variable `MIRAISHIN_WORKERW` cambia lo que el daemon le pide al Explorador que prepare: `auto` (por defecto), `none`, o dos números como `0,0` o `0xD,1`; es solo una ayuda de diagnóstico.

Un video en pausa deja de decodificarse: en Sway y Hyprland se pausa mpv (si dos monitores comparten el mismo video y solo uno está en pausa, mpv sigue para el otro y el que está en pausa deja de dibujar); en KDE Plasma el complemento pausa su reproductor; en Windows se pausa el mpv de cada monitor y deja de dibujar. `outputs` dice por qué está en pausa cada monitor.

Con `--json` muestra la respuesta del daemon tal cual. Códigos de salida: `0` bien, `1` error, `2` el daemon no está corriendo (no es una falla). Los textos salen en el idioma de los ajustes o, si es `system`, en el del sistema: el de `LC_ALL` o `LANG` y, en Windows sin esas variables, el de los menús de Windows. En español si es español; en inglés con cualquier otro.

## Icono de la bandeja

`miraishin-tray` es un programa aparte y pequeño: lo abre el daemon y se cierra con él. Está junto al reloj aunque la app esté cerrada. Viene encendido y se quita en los [ajustes de la app](app.md#ajustes).

![El icono de Mirai Shin en la bandeja de KDE Plasma, con su menú abierto](../images/tray-plasma-es.png)

- **Clic** abre la app, o la trae al frente si ya está abierta. **Clic derecho** abre el menú.
- **Pausar** y **Reanudar** hacen lo mismo que `pause` y `resume`, en todos los monitores. Si el video está en pausa por otra razón, como la batería, el menú lo dice.
- **Siguiente de la lista** hace lo mismo que `next`. Sale gris si ninguna lista en uso tiene otro fondo.
- **Salir** cierra el icono, apaga el daemon y quita los fondos; en KDE Plasma vuelve el fondo que tenías antes. Lo que elegiste se guarda y vuelve al encender el daemon. No cambia el autoarranque.

En Linux usa `StatusNotifierItem`: lo muestran KDE Plasma, Waybar con su módulo `tray`, swaybar si tu distribución la compiló con bandeja, y GNOME con la extensión AppIndicator. Si no hay quién lo muestre no es un error: el icono espera, y aparece solo cuando hay una bandeja. En Windows puede quedar guardado en la flecha «^» de la barra de tareas; arrástralo para verlo siempre.

## Autoarranque

Se enciende en los [ajustes de la app](app.md#ajustes); viene apagado. Arranca `miraishin-daemon --autostart` al iniciar sesión, sin abrir la app. Con ese argumento el daemon espera hasta un minuto a que el escritorio esté listo.

- **Linux:** un archivo en `~/.config/autostart/` que apunta a donde está el daemon ahora. Si mueves la app de carpeta, apágalo y enciéndelo otra vez. Si lo desactivas desde tu escritorio, la app también lo muestra apagado.
- **Sway, Hyprland y parecidos** no siempre leen esa carpeta: la app muestra la orden para agregarla a la configuración del escritorio.
- **Flatpak:** se le pide al escritorio (portal `Background`), que puede no aceptarlo. El portal no dice cómo está ahora, así que la app muestra lo último que contestó.
- **Windows:** la clave `Run` del usuario en el registro de Windows. Si lo deshabilitas en el Administrador de tareas, la app no ve ese cambio.

## Listas

Los cambios los hace el daemon, así que siguen con la app cerrada. No mira el reloj a cada rato: duerme hasta el próximo cambio.

- El tiempo entre cambios va de 1 minuto a 30 días. Hay hasta 100 listas, con hasta 500 fondos cada una.
- Al azar, ninguno se repite hasta que salen todos.
- Por hora del día, usa la hora del equipo. Con el horario de verano manda el reloj: si una hora se salta, la franja empieza al llegar a la siguiente; si se repite, se repite lo que toca. Si cambias la hora o la zona a mano, se nota en 10 minutos como mucho.
- Al encender, despertar o desbloquear el equipo, va directo a la franja de ahora, sin pasar por las que se perdieron.
- Si nadie puede ver la pantalla (sesión bloqueada, monitor apagado o desconectado, equipo suspendido), espera. Al volver, si ya tocaba, cambia una sola vez. Una app en pantalla completa no frena los cambios.
- Los fondos que faltan o tienen problemas se saltan.
- Poner un fondo a mano (`set`) o quitarlo (`clear`) hace que ese monitor deje de seguir la lista.

## Archivos

| Qué | Linux | Windows |
|---|---|---|
| Ajustes | `~/.config/net.decatron.MiraiShin/settings.toml` | `%APPDATA%\net.decatron.MiraiShin\settings.toml` |
| Biblioteca | `~/.local/share/net.decatron.MiraiShin/library.db` | `%APPDATA%\net.decatron.MiraiShin\library.db` |
| Respaldos antes de migrar (los 5 últimos) | `…/backups/` | `…\backups\` |
| Miniaturas (se pueden borrar: se rehacen) | `…/thumbnails/` | `…\thumbnails\` |
| Logs (uno por día, los 7 últimos) | `…/logs/` | `…\logs\` |
| IPC | `$XDG_RUNTIME_DIR/app/net.decatron.MiraiShin/daemon.sock` (solo tu usuario) | named pipe `\\.\pipe\net.decatron.MiraiShin-<usuario>` |

La biblioteca también guarda lo elegido para cada monitor y las listas.

Las miniaturas se hacen cuando la app las pide, de a una y una sola vez. Las de los videos salen de un cuadro que saca libmpv, sin usar la tarjeta gráfica, en un proceso aparte que termina enseguida: un archivo raro no puede cerrar el daemon. Si el fondo trae su propia imagen (`preview`), se usa esa.

Los favoritos y las etiquetas también están ahí, no en los fondos: van con el `id` del fondo, así que siguen si la carpeta cambia de nombre o el disco no está por un rato. `miraishin-ctl list` los muestra.

La biblioteca es solo un índice: la verdad son las carpetas de fondos. Si el archivo de la biblioteca se daña, se aparta como `library.db.danada-<fecha>` y se reconstruye desde las carpetas.

## Ajustes (`settings.toml`)

```toml
wallpapers_dir = "/home/ana/Fondos"  # opcional; por defecto, la carpeta de arriba
language = "system"                   # system, es, en
log_level = "info"                    # error, warn, info, debug, trace
video_saver = "auto"                  # auto, on, off (ver «Copias compatibles»)
tray = true                           # icono de la bandeja
welcome = "done"                      # bienvenida de la primera vez: pending o done. Sin la clave, no sale
pause_on_fullscreen = true            # pausa el video con una app en pantalla completa en ese monitor
pause_on_maximized = true             # … con una ventana maximizada en ese monitor
pause_on_battery = true               # … con el equipo funcionando con batería
pause_on_lock = true                  # … con la sesión bloqueada
pause_on_screen_off = true            # … con la pantalla de ese monitor apagada
pause_on_covering = false             # … con una ventana que cubra el 90 % o más de ese monitor
pause_on_active_window = false        # … con cualquier ventana activa en ese monitor
speed = 1                             # velocidad del video, de 0,25 a 4
brightness = 0                        # brillo del video, de -100 (negro) a 100 (blanco)
fps_limit = 0                         # cuadros por segundo como mucho, hasta 240; 0 = sin límite

[[app_rules]]                         # una por regla; van al final del archivo
app = "eldenring.exe"                 # el .exe en Windows; en Linux, el nombre que da el escritorio
name = "Elden Ring"                   # cómo se muestra
when = "open"                         # open (abierta), front (al frente)
action = "pause"                      # pause (pausar), light (copia liviana)
place = "all"                         # all (todos los monitores), app (solo donde está)
on = true
```

Todas estas claves también se cambian desde la app, en el momento. **La batería** ya funciona en Linux: el daemon le pregunta a UPower (el Flatpak tiene permiso para hablarle) y pausa los videos apenas se desenchufa el cargador; al volver a enchufarlo, siguen. `outputs` muestra «en pausa: con batería». Una pausa hecha con `pause` manda: enchufar no la quita. Si el sistema no tiene UPower, `status` dice que no se sabe la energía y los videos no se pausan por batería. **La pantalla completa** funciona en KDE Plasma, Sway y Hyprland, y pausa solo el monitor donde está la ventana (una ventana maximizada hace lo mismo, salvo con `pause_on_maximized = false`; una ventana normal encima no pausa). En KDE el complemento de fondo ve las ventanas de su pantalla, del escritorio virtual y de la actividad que se ven, y pausa solo; las minimizadas no cuentan. En Sway y Hyprland el daemon lee la lista de ventanas (`wlr-foreign-toplevel`): una ventana en pantalla completa pausa su monitor mientras es la activa, o mientras la activa está en otro monitor (un juego en un monitor sigue en pausa aunque hagas clic en el otro); una ventana en pantalla completa que quedó en un escritorio oculto no pausa nada. Si pasas a un escritorio vacío, el video vuelve a moverse. `outputs` muestra «en pausa: app en pantalla completa». **El bloqueo** funciona en Linux con logind (el Flatpak tiene permiso para hablarle): al bloquear la sesión se pausan los videos de todos los monitores y al desbloquear siguen; `outputs` muestra «en pausa: pantalla bloqueada» y `status` dice si el bloqueo se detecta. KDE Plasma y GNOME avisan a logind al bloquear; swaylock no lo hace solo, así que en Sway el bloqueo puede no llegar. **La pantalla apagada** funciona en KDE Plasma (`org_kde_kwin_dpms`), Sway y Hyprland (`wlr-output-power-management`) y pausa solo el monitor apagado. **Antes de suspender** el equipo se pausan todos los videos y siguen al despertar («en pausa: equipo suspendido»); esto no tiene ajuste.

**En Windows** el sistema avisa cada cambio; no se pregunta nada a cada rato. Batería: `GUID_ACDC_POWER_SOURCE`, y el ahorro de batería cuenta como batería. Bloqueo: `WTS_SESSION_LOCK`/`UNLOCK`. Pantalla apagada: `GUID_SESSION_DISPLAY_STATUS`; Windows lo informa para todas las pantallas a la vez, así que se pausan todos los monitores juntos. Pantalla completa y maximizada: Windows le avisa al daemon cuando cambia la ventana activa o una ventana se mueve, cambia de tamaño, se minimiza o se restaura (`SetWinEventHook`). Entonces el daemon lee las ventanas y pausa cada monitor que tiene una ventana visible maximizada o que lo cubre entero, la misma regla que en KDE. No cuentan las ventanas de otros escritorios virtuales, las minimizadas, las de herramientas ni las capas transparentes que dejan pasar los clics. Un juego en pantalla completa exclusiva también cuenta (`SHQueryUserNotificationState`). La suspensión no necesita nada: Windows suspende todo el proceso.

**La velocidad, el brillo y el límite de cuadros** valen para todos los videos a la vez, y `status` los muestra. En Sway y Hyprland los hace mpv: el límite descarta los cuadros de más antes de dibujarlos (un video de 24 cuadros con límite 30 queda en 24), y un límite más bajo gasta menos CPU (medido con un video de 60 cuadros: con 30 gastó cerca de un 20 % menos; con 15, cerca de la mitad). En KDE Plasma la velocidad y el brillo los aplica el complemento de fondo (el brillo es una capa negra o blanca sobre el video, que no se dibuja cuando vale 0). El reproductor de Plasma no sabe limitar los cuadros, así que el daemon hace una vez por fondo una copia del video a ese ritmo (el mismo mecanismo de las copias compatibles; mientras tanto sigue el video de antes, y `outputs` muestra «copia a 30 cuadros por segundo»). Un video que no pasa del límite se reproduce tal cual. Si la copia no se puede hacer, el video sigue sin límite. En Windows los hace mpv, igual que en Sway.

Todas las claves son opcionales. Un valor no válido usa su valor por defecto y se anota en el log. Las claves que esta versión no conoce se conservan al guardar. Si el archivo no se puede leer, no se pisa: el cambio vale hasta reiniciar el daemon, y la app lo dice. `RUST_LOG` pisa `log_level` para depurar.

## Reglas por app

Hacen algo con los videos mientras una app elegida está abierta o al frente. Se crean [desde la app](app.md#mi-biblioteca).

- **Con qué se reconoce la app:** en Windows, el nombre de su `.exe`. En Linux, el identificador que da el escritorio (`org.kde.kate`, `steam_app_1245620`). Los juegos de Proton sin número de Steam se llaman todos `steam_proton`, y con gamescope todos se llaman `gamescope`: una regla con ese nombre vale para todos.
- **«Abierta»** es que tenga una ventana, también minimizada o en otro escritorio virtual. **«Solo donde está»** no cuenta esas dos.
- **Pausar le gana a la copia liviana** si dos reglas valen a la vez.
- **La copia liviana** se prepara al crear la regla o al cambiar de fondo, nunca con la app abierta. Hasta que esté lista, o si no se puede hacer, la regla pausa. Al cerrar la app se espera unos 10 segundos antes de volver al original.
- `outputs` y el menú de la bandeja dicen «Elden Ring está abierta».

| Escritorio | Reglas por app | Ventana activa | Ventana que tapa el 90 % |
|---|---|---|---|
| Windows | Sí | Sí | Sí |
| KDE Plasma 6.2 o más nuevo | Sí, con un fondo de Mirai Shin en algún monitor | Sí | Sí |
| Sway, Hyprland | Sí; no informan si la ventana está en otro espacio de trabajo, así que ahí cuenta como si se viera | Sí | No |
| GNOME | No | No | No |

En KDE el complemento de fondo le avisa al daemon por D-Bus (`net.decatron.MiraiShin`), y el daemon solo le cree a Plasma. Si el nombre está ocupado o el sistema lo rechaza, solo se quedan sin funcionar las reglas (`rules_dbus_name`) y no se sabe cuánto duran las pausas por una ventana.

**Privacidad:** el daemon mira qué ventanas hay solo si tienes una regla o mientras eliges la app. Esa lista no se guarda ni va al registro, y los títulos de las ventanas no se leen. Solo queda guardado lo que pones en tus reglas.

## Copias compatibles de los videos

Si este equipo no puede reproducir bien un video, el daemon crea una vez una copia en VP9 (WebM, formato libre que traen todas las distribuciones) y reproduce esa. El original nunca se toca. Sube de a un paso: el original, después una copia del tamaño del monitor más grande, y después una copia de ahorro (720p, 30 cuadros por segundo). En KDE Plasma sube cuando Plasma informa `video_no_decoder`, `video_no_frames` o `video_too_slow` (pregunta a los 3, 10 y 22 segundos de poner el video). Mientras se crea la copia sigue el fondo anterior y `outputs` muestra el avance; al terminar reemplaza al viejo sin hueco. En un equipo con un procesador rápido la copia tarda menos de lo que dura el video (un Ryzen 5 3500U convierte 20 segundos de video 4K en unos 14 segundos).

`video_saver`: `auto` (por defecto) empieza con la copia de ahorro cuando el equipo no tiene una tarjeta gráfica real (máquina virtual, o sin tarjeta) y si no, sube solo si hace falta; `on` usa siempre la copia de ahorro; `off` nunca la usa (como mucho, la copia del tamaño del monitor). Al salir de `on`, las copias de ahorro se borran; la que haga falta se vuelve a hacer. Cuando se empezaría por la copia de ahorro (`auto` sin tarjeta real, u `on`) pero el video ya es así (hasta 1280×720 y 30 cuadros por segundo, en H.264, VP8, VP9 o AV1), se reproduce el original sin convertirlo, y la copia se crea solo si KDE Plasma informa que no se ve. Un video HEVC se copia siempre, porque algunas distribuciones no traen su decodificador. Las copias van en `video-copies/` dentro de la carpeta de datos de la app; se pueden borrar y se vuelven a crear cuando hacen falta. Si el video de un fondo cambia, su copia vieja se borra al crear la nueva; las copias de fondos quitados se borran la próxima vez que arranca el daemon. Códigos: `video_damaged` (el archivo del video está dañado o incompleto, por ejemplo una descarga cortada: `ffmpeg` no lo puede abrir; hay que volver a bajarlo o copiarlo), `copy_failed` (no se pudo convertir por otra razón, por ejemplo falta espacio en disco; al volver a elegir el fondo se intenta otra vez) y `copy_unavailable` (no hay `ffmpeg`; el Flatpak lo trae). Con estos dos últimos se reproduce el original y `outputs` lo avisa; el color de respaldo queda para cuando el original tampoco se ve.
