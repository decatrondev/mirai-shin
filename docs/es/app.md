# App de escritorio

> En desarrollo: todavía no se publica. Por ahora maneja tu biblioteca (importar, ver y quitar fondos), pone un fondo en cada monitor o el mismo en todos, arma listas de fondos que cambian solos, cambia la velocidad, el brillo y las pausas de los videos, y tiene los ajustes generales. Para la consola está [`miraishin-ctl`](daemon.md).

La app es solo una ventana. El fondo lo pone el [daemon](daemon.md), que sigue trabajando cuando la cierras. La app no lee la base ni los archivos: todo se lo pide al daemon.

## Qué hay

- **Mi biblioteca:** una miniatura de cada fondo, con su tipo, su tamaño y en qué monitor está puesto. Se filtra por video o imágenes, y el buscador de arriba, por nombre. Los fondos con problemas van aparte, cada uno con su motivo. «Volver a leer la carpeta» busca fondos nuevos.
- **Listas:** grupos de fondos que cambian solos cada cierto tiempo ([más abajo](#listas)).
- **Monitores:** tus pantallas dibujadas en su lugar real, con el fondo de cada una ([más abajo](#monitores)).
- **Rendimiento:** cuánto gasta Mirai Shin y cuánto tiempo estuvieron en pausa los videos ([más abajo](#rendimiento)).
- **Ajustes:** tema, idioma, que los fondos aparezcan al iniciar sesión, la carpeta de fondos, cuánto gastan los videos, el registro y los datos del daemon ([más abajo](#ajustes)).
- **Explorar:** llega en una próxima versión.

Cada sección explica para qué sirve y cómo se usa: el botón «Guía» está junto a su título, y el mismo botón te lleva de vuelta. También se puede leer con el servicio apagado.

## La primera vez

Al abrir la app en un equipo donde nunca se usó, sale una bienvenida de cuatro pantallas. Se puede saltar en cualquiera, y nada cambia sin que lo elijas.

1. **Bienvenida:** «Encender y empezar» enciende el daemon. Tu fondo no cambia. Si ya estaba encendido, esta pantalla no sale.
2. **Tu equipo:** qué escritorio se encontró, qué funciona en él y qué no, con el motivo y qué hacer.
3. **Tus fondos:** la carpeta donde se guardan, y si quieres que aparezcan al iniciar sesión. Viene apagado.
4. **Tu primer fondo:** uno de ejemplo, «Brasa», para ponerlo o solo agregarlo a tu biblioteca. También puedes importar los tuyos, o terminar sin ninguno.

Si cierras la ventana a la mitad, la bienvenida vuelve la próxima vez; lo que ya elegiste sigue elegido. Si ya usabas la app antes de actualizarla, no sale. Para verla cuando quieras: «Ver la bienvenida otra vez», al final de [Ajustes](#ajustes).

«Brasa» es un video de 1,4 MB hecho por el proyecto, [de dominio público (CC0)](../../assets/example/LICENSE.txt). Viene con la app, no se descarga. Se quita como cualquier otro fondo.

## Mi biblioteca

Tus fondos, en miniaturas. Salen de los archivos que [importas](#importar-archivos) o de las [carpetas que armas a mano](wallpaper-format.md).

- **Todos, Video e Imágenes** eligen qué se muestra, con cuántos hay de cada uno. El buscador de arriba busca por nombre y por etiqueta.
- **Favoritos:** la estrella sale al pasar por la miniatura, y también está en el panel del fondo. «Favoritos» muestra solo esos, junto con el tipo que elijas.
- **Etiquetas:** se escriben en el panel de cada fondo, hasta 20 por fondo y de 30 letras como mucho. «Noche» y «noche» son la misma. Elige una o varias sobre las miniaturas: salen los fondos que las tienen todas. Las que trae un fondo en su `manifest.json` se suman solas la primera vez; si las quitas, no vuelven.
- Cada miniatura dice en qué monitor está puesto su fondo, y «Nuevo» si lo acabas de importar.
- Los fondos con problemas van al final, cada uno con su motivo. No se pueden usar, pero no se borra nada.
- «Volver a leer la carpeta» busca lo que agregaste o cambiaste a mano en la carpeta.

## Poner un fondo

Al elegir una miniatura, el panel de la derecha muestra ese fondo dentro del monitor elegido, con la forma real del monitor, y su tipo, su resolución y su peso. Es una imagen quieta, no el video en movimiento.

1. En «Aplicar en», al pie del panel, elige el monitor, o «Todos». Las miniaturas de la biblioteca toman su forma: se recortan como va a quedar.
2. Haz clic en «Aplicar fondo», o «Aplicar en todos» si elegiste «Todos». Si el video necesita una [copia compatible](daemon.md#copias-compatibles-de-los-videos), el botón muestra cuánto falta y mientras tanto sigue el fondo de antes.

También puedes arrastrar la miniatura hasta uno de los monitores de «Aplicar en»: al soltarla, se aplica ahí. Con Escape se cancela.

El fondo se acomoda como esté elegido en ese monitor; al principio, llena la pantalla y se recorta lo que sobra. Se cambia en [Monitores](#monitores). Con «Todos», un monitor que conectes después también lo recibe. Si no se pudo mostrar, el panel dice por qué y el botón pasa a «Intentar otra vez». Si en tu escritorio todavía no se pueden mostrar los fondos, lo que elijas se guarda para todos los monitores.

**Velocidad y brillo** valen para los videos de todos los monitores; las imágenes no cambian. «Volver a lo normal» deja los dos como al principio.

**Pausar los videos** ahorra energía: con una app en pantalla completa, con una ventana maximizada, con batería, con la pantalla bloqueada o con la pantalla apagada. Cada una se enciende o se apaga por separado, y vale para todos los monitores. Si tu equipo no avisa de la batería o del bloqueo, el panel lo dice.

Hay dos opciones más, apagadas al principio: **con una ventana que tape casi toda la pantalla** (una sola que cubra el 90 % o más) y **con cualquier ventana activa** (solo en el monitor de esa ventana). Con ellas el fondo se sigue viendo un poco, y parece quieto.

**Reglas por app** pausa los videos mientras usas una app que tú elijas, por ejemplo un juego:

1. En «Reglas por app», al final de «Pausar los videos», elige «Agregar».
2. Elige la app entre las que están abiertas. En Windows también puedes buscar su `.exe`; en Linux, escribir el nombre que le da tu escritorio.
3. Elige cuándo (está abierta, o está al frente), qué hacer (pausar, o seguir con una copia más liviana del video) y dónde (en todos los monitores, o solo donde está la app).

Una app minimizada o en otro escritorio virtual sigue abierta, pero no cuenta para «solo donde está la app». Una que solo está en la bandeja, sin ventana, no cuenta como abierta. La copia liviana se prepara con la app cerrada; hasta que esté lista, el video se pausa. Lo que tu escritorio no puede informar sale en gris, con el motivo ([detalles](daemon.md#reglas-por-app)).

## Listas

1. En «Listas», elige «Nueva lista» y ponle un nombre.
2. Con «Añadir fondos», marca los que quieres de tu biblioteca. También puedes hacerlo desde «Mi biblioteca», con «Añadir a una lista» en el panel derecho.
3. Ordénalos arrastrando las miniaturas o con las flechas que aparecen sobre cada una.
4. En el panel derecho elige cuándo cambia: cada cierto tiempo (de 1 minuto a 30 días) o [por hora del día](#por-hora-del-día). También si va en orden o al azar.
5. Al pie del panel elige un monitor o «Todos», y «Usar».

Lo que cambias en una lista en uso vale en el momento. El panel dice la hora del próximo cambio. Los cambios siguen con la ventana cerrada; con la pantalla bloqueada o apagada esperan ([detalles](daemon.md#listas)).

- Con «Todos», los monitores muestran el mismo fondo y cambian juntos.
- Si aplicas un fondo a mano en un monitor, ese monitor deja de seguir la lista.
- «Siguiente fondo» pasa al próximo sin esperar. Está en el panel de la lista y en el de cada monitor. Si el monitor sigue la lista de «Todos», avanzan juntos.
- Dejar de usar una lista, o borrarla, no quita el fondo que se ve ni borra fondos de tu biblioteca.
- Los fondos que ya no están o tienen problemas quedan marcados y se saltan.

### Por hora del día

Con «Por hora del día», la lista se divide en franjas: empieza con Mañana (6:00), Tarde (12:00) y Noche (19:00). Puedes cambiarles la hora y el nombre, borrarlas o añadir otras, hasta 24. Se escribe solo a qué hora empieza cada una; termina donde empieza la siguiente. Son iguales todos los días.

- Cada franja tiene sus fondos. Con uno, se queda hasta la siguiente. Con varios, cambian con el tiempo y el orden de la lista, y al día siguiente siguen donde quedaron.
- El mismo fondo puede estar en varias franjas. Si sigue en la próxima, el video no vuelve a empezar.
- Una franja vacía no cambia nada: sigue el fondo que ya estaba.
- «Siguiente fondo» no sale de la franja de ahora.
- Al pasar una lista a «Por hora del día», todos sus fondos quedan en la primera franja. Si la vuelves a «Cada cierto tiempo», se juntan todos y las franjas se recuerdan.

## Monitores

Arriba están tus pantallas, en la posición y el tamaño que tienen en el sistema, cada una con su fondo. Debajo hay una fila por monitor: qué muestra, qué lista usa, o por qué está en pausa. Si el sistema no dice dónde está cada pantalla, o están duplicadas, se dibujan en fila.

Al elegir una pantalla, o «Todos los monitores», el panel derecho permite:

- **Cambiar fondo:** abre Mi biblioteca con ese monitor ya elegido.
- **Cómo se acomoda:** «Rellenar» cubre la pantalla y recorta lo que sobra; «Ajustar» muestra el fondo entero y puede dejar bordes; «Estirar» la cubre sin recortar y puede deformarlo; «Centrar» lo deja a su tamaño real. No corta la lista que se esté usando. En un monitor que sigue la lista de todos, el cambio vale para todos los que la siguen.
- **Poner este fondo en todos** (o **Usar esta lista en todos**): los demás monitores pasan a mostrar lo mismo.
- **Quitar el fondo:** el monitor deja de mostrar un fondo de la app y deja su lista. No borra nada de tu biblioteca.
- **Volver a poner «…»:** en KDE, cuando pusiste [otro fondo desde Plasma](daemon.md#otro-fondo-puesto-desde-plasma) en ese monitor. Vuelve a lo que mostraba antes, o a su lista.

## Rendimiento

También se abre con un clic en las cifras de la [barra de estado](#barra-de-estado).

- **Ahora:** CPU, GPU y RAM, cada una con una línea de los últimos 10 minutos, su promedio y su máximo. Solo se mide con la ventana a la vista: el rato que estuvo minimizada queda como un hueco. Al cerrar la ventana se pierde.
- **Cada monitor:** si el video se reproduce o por qué está en pausa, y desde cuándo.
- **Cuánto se ahorró:** cuánto tiempo estuvo en pausa cada video, por motivo, desde que arrancó el daemon. Se cuenta también con la ventana cerrada, y vuelve a cero al reiniciar el daemon. No cuentan las imágenes, que no gastan al quedar quietas, ni el equipo suspendido, ni el rato en que Plasma estuvo cerrado.
- **En marcha y en pausa:** lo que gastan los videos en tu equipo, medido de las dos formas. Hace falta un minuto de cada una con la ventana a la vista. Para la segunda, pausa los fondos con «Pausar», en el [icono de la bandeja](daemon.md#icono-de-la-bandeja), o con `miraishin-ctl pause`. Si cambias el fondo, la velocidad, el brillo, el límite de cuadros o los monitores, empieza de nuevo.

No se muestran watts, dinero ni un porcentaje de ahorro: no se puede saber cuánta energía gasta un solo programa, y los porcentajes serían un invento.

En KDE Plasma, las pausas por una ventana encima las decide el complemento de fondo, que le avisa al daemon cuando empiezan y terminan. Hace falta Plasma 6.2 o más nuevo y, después de actualizar Mirai Shin, cerrar la sesión y volver a entrar una vez. Hasta entonces los videos se pausan igual, pero no se sabe cuánto duran esas pausas.

## Ajustes

Cada cambio vale en el momento. Menos el tema y el idioma, todo necesita el daemon encendido.

- **Tema e idioma:** el idioma también lo usa `miraishin-ctl`. Si lo cambias con el daemon apagado, se le avisa al encenderlo.
- **Poner los fondos al iniciar sesión:** arranca el daemon, no esta ventana. Viene apagado. Cómo se hace en cada sistema: [autoarranque](daemon.md#autoarranque).
- **Icono en la bandeja:** el [icono junto al reloj](daemon.md#icono-de-la-bandeja). Viene encendido. Si este escritorio no tiene dónde mostrarlo, se dice aquí.
- **Carpeta de fondos:** al elegir otra no se mueve ni se borra nada. Los fondos de la carpeta anterior dejan de verse en la app y vuelven si regresas a ella. Si un monitor mostraba un fondo que no está en la carpeta nueva, muestra un color liso y se explica. No se puede cambiar mientras se importa un archivo.
- **Usar una copia más liviana del video** y **cuadros por segundo, como mucho:** para gastar menos ([detalles](daemon.md#copias-compatibles-de-los-videos)). En KDE Plasma el límite de cuadros se hace con una copia de cada video, que la primera vez tarda un poco.
- **Registro:** cuánto anota el daemon, y un botón para abrir la carpeta de esos archivos. No se envían a nadie.

- **Ver la bienvenida otra vez:** abre de nuevo las pantallas de [la primera vez](#la-primera-vez). Sirve también para mirar qué funciona en tu equipo después de actualizarlo.

## Barra de estado

Abajo: qué muestra cada monitor, cuánto gasta Mirai Shin, tu escritorio y si el servicio está encendido. Un clic en las cifras abre [Rendimiento](#rendimiento).

- **Servicio** es la parte que pone los fondos y sigue trabajando cuando cierras la ventana, más los programas que abre para trabajar (como `ffmpeg`). Lo que gasta la ventana no está en la cuenta.
- **CPU** es un porcentaje de todo el equipo. **GPU** es el motor más ocupado de la tarjeta gráfica, como en el Administrador de tareas de Windows. **RAM** es la memoria que usa solo el servicio; en Linux, la que comparte con otros programas se reparte entre ellos.
- **En KDE hay un segundo grupo, Plasma**, porque es quien dibuja los videos. Incluye el panel y el resto del escritorio: el sistema no dice cuánto es solo del fondo. El Flatpak corre aislado y no puede leerlo.
- Lo que no se puede leer dice «no disponible», nunca cero. En la GPU es normal en una máquina virtual y con controladores que no dan el dato.

Se mide cada 2 segundos, y solo mientras la ventana está a la vista: cerrada o minimizada, no se mide nada.

## Importar archivos

Con «Importar archivos» o «Importar carpeta», o arrastrándolos a la ventana. Sirven videos `mp4`, `webm` y `mkv`, e imágenes `png`, `jpg`, `jpeg` y `webp`.

- El archivo **se copia** a tu carpeta de fondos: el original no se toca, y el fondo sigue aunque lo borres.
- **Una carpeta:** antes de copiar se muestra qué tiene, cuánto ocupa y qué no se puede usar. Ahí eliges si incluir sus subcarpetas y si poner su nombre como etiqueta, también a los fondos que ya tenías. Son hasta 1000 archivos por vez. Lo escondido y los enlaces no se miran, y una subcarpeta que ya es un [fondo armado](wallpaper-format.md) no se importa por partes.
- **Repetidos:** un archivo idéntico a uno de tu biblioteca no se copia otra vez, aunque tenga otro nombre.
- **Cancelar:** lo que ya se copió se queda, y no queda nada a medias.
- Un archivo dañado no se importa, y se dice por qué. Si a tu equipo le falta con qué leer un video, se importa igual, sin miniatura.
- La copia la hace el daemon: sigue aunque cierres la ventana.
- En Linux el selector de archivos es el de tu escritorio, por `xdg-desktop-portal`. Si no aparece, instala el portal de tu escritorio (por ejemplo `xdg-desktop-portal-gtk` en Sway) o arrastra el archivo.

## Quitar un fondo

El botón aparece al pasar por la miniatura, y siempre pregunta antes. Borra la carpeta de ese fondo con todo lo que tiene, y **no se puede deshacer**. Si estaba puesto en un monitor, ese monitor queda sin fondo.

Una carpeta sin `manifest.json` no se puede quitar desde la app: podría tener archivos tuyos y no un fondo.

## «El servicio de fondos está apagado»

No es un error: el daemon no está corriendo. «Encender el servicio» abre el `miraishin-daemon` que está en la misma carpeta que la app. Si lo enciendes de otra forma, la app se conecta sola.

## Una sola ventana

Si abres la app cuando ya está abierta, pasa al frente la ventana que ya tenías, también si estaba minimizada. En algunos escritorios de Linux, el sistema puede solo marcarla en la barra de tareas.

## Compilar

Hace falta Node.js 22 y Rust estable. En Linux, además, los archivos de desarrollo de WebKitGTK 4.1 (`libwebkit2gtk-4.1-dev` en Debian y Ubuntu, `webkit2gtk4.1-devel` en Fedora).

```
npm ci
npm run build:app
cd apps/app/src-tauri
cargo build
```

`npm run build:app` va primero porque la interfaz queda dentro del ejecutable. Para usar el botón de encender, copia `miraishin-daemon` junto a la app compilada, y `miraishin-tray` para tener el icono de la bandeja.

`npm run dev:app` abre solo la interfaz en `http://127.0.0.1:5194`, con datos de ejemplo.

### Paquete de prueba para Windows

```
npm run package:windows
```

Arma un zip en `dist/windows/` con la app, `miraishin-daemon`, `miraishin-tray`, `miraishin-ctl`, las DLL de video, `ffmpeg.exe`, las licencias y un `LEEME.txt` en español (`README.txt` en inglés). Corre en Windows de 64 bits; además de Node.js y Rust hace falta el SDK de Windows, que viene con las herramientas de compilación de Visual C++.

Antes, `packaging/windows/dist/` tiene que tener lo que deja [`build-libmpv.sh`](../../packaging/windows/build-libmpv.sh): las DLL, `ffmpeg.exe`, `licenses/` y `VERSIONES.txt`. Los textos de licencia del código que va dentro de esas DLL ya están en [`packaging/windows/licenses/`](../../packaging/windows/licenses/LEEME-README.txt). Cada archivo se compara con su SHA-256 en [`SHA256SUMS`](../../packaging/windows/SHA256SUMS); si falta uno, sobra o es otro, el comando lo dice y no arma nada. Si vuelves a compilar esas piezas, revisa los archivos nuevos y actualiza esa lista.

El comando también comprueba que cada DLL que pide un programa esté en el zip o sea de Windows, y que ninguna biblioteca quede sin su texto de licencia. Los programas del zip no necesitan el paquete de Visual C++. No van firmados: Windows avisa al abrirlos.
