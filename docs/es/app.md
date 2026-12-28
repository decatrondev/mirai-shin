# App de escritorio

> En desarrollo: todavía no se publica. Por ahora maneja tu biblioteca (importar, ver y quitar fondos), pone un fondo en cada monitor o el mismo en todos, arma listas de fondos que cambian solos y cambia la velocidad, el brillo y las pausas de los videos. Lo demás (el límite de cuadros) se hace con [`miraishin-ctl`](daemon.md).

La app es solo una ventana. El fondo lo pone el [daemon](daemon.md), que sigue trabajando cuando la cierras. La app no lee la base ni los archivos: todo se lo pide al daemon.

## Qué hay

- **Mi biblioteca:** una miniatura de cada fondo, con su tipo, su tamaño y en qué monitor está puesto. Se filtra por video o imágenes, y el buscador de arriba, por nombre. Los fondos con problemas van aparte, cada uno con su motivo. «Volver a leer la carpeta» busca fondos nuevos.
- **Listas:** grupos de fondos que cambian solos cada cierto tiempo ([más abajo](#listas)).
- **Monitores:** tus pantallas dibujadas en su lugar real, con el fondo de cada una ([más abajo](#monitores)).
- **Ajustes:** tema (oscuro, claro o como el sistema), idioma (español, inglés o como el sistema) y los datos del daemon.
- **Explorar:** llega en una próxima versión.

## Poner un fondo

Al elegir una miniatura, el panel de la derecha muestra ese fondo dentro del monitor elegido, con la forma real del monitor, y su tipo, su resolución y su peso. Es una imagen quieta, no el video en movimiento.

1. En «Aplicar en», al pie del panel, elige el monitor, o «Todos». Las miniaturas de la biblioteca toman su forma: se recortan como va a quedar.
2. Haz clic en «Aplicar fondo». Si el video necesita una [copia compatible](daemon.md#copias-compatibles-de-los-videos), el botón muestra cuánto falta y mientras tanto sigue el fondo de antes.

El fondo se acomoda como esté elegido en ese monitor; al principio, llena la pantalla y se recorta lo que sobra. Se cambia en [Monitores](#monitores). Con «Todos», un monitor que conectes después también lo recibe. Si no se pudo mostrar, el panel dice por qué y el botón pasa a «Intentar otra vez». Si en tu escritorio todavía no se pueden mostrar los fondos, lo que elijas se guarda para todos los monitores.

**Velocidad y brillo** valen para los videos de todos los monitores; las imágenes no cambian. «Volver a lo normal» deja los dos como al principio.

**Pausar los videos** ahorra energía: con una app en pantalla completa, con una ventana maximizada, con batería, con la pantalla bloqueada o con la pantalla apagada. Cada una se enciende o se apaga por separado, y vale para todos los monitores. Si tu equipo no avisa de la batería o del bloqueo, el panel lo dice.

## Listas

1. En «Listas», elige «Nueva lista» y ponle un nombre.
2. Con «Añadir fondos», marca los que quieres de tu biblioteca. También puedes hacerlo desde «Mi biblioteca», con «Añadir a una lista» en el panel derecho.
3. Ordénalos arrastrando las miniaturas o con las flechas que aparecen sobre cada una.
4. En el panel derecho elige cada cuánto cambia (de 1 minuto a 30 días) y si va en orden o al azar.
5. Al pie del panel elige un monitor o «Todos», y «Usar».

Lo que cambias en una lista en uso vale en el momento. El panel dice la hora del próximo cambio. Los cambios siguen con la ventana cerrada; con la pantalla bloqueada o apagada esperan ([detalles](daemon.md#listas)).

- Con «Todos», los monitores muestran el mismo fondo y cambian juntos.
- Si aplicas un fondo a mano en un monitor, ese monitor deja de seguir la lista.
- Dejar de usar una lista, o borrarla, no quita el fondo que se ve ni borra fondos de tu biblioteca.
- Los fondos que ya no están o tienen problemas quedan marcados y se saltan.

## Monitores

Arriba están tus pantallas, en la posición y el tamaño que tienen en el sistema, cada una con su fondo. Debajo hay una fila por monitor: qué muestra, qué lista usa, o por qué está en pausa. Si el sistema no dice dónde está cada pantalla, o están duplicadas, se dibujan en fila.

Al elegir una pantalla, o «Todos los monitores», el panel derecho permite:

- **Cambiar fondo:** abre Mi biblioteca con ese monitor ya elegido.
- **Cómo se acomoda:** «Rellenar» cubre la pantalla y recorta lo que sobra; «Ajustar» muestra el fondo entero y puede dejar bordes; «Estirar» la cubre sin recortar y puede deformarlo; «Centrar» lo deja a su tamaño real. No corta la lista que se esté usando. En un monitor que sigue la lista de todos, el cambio vale para todos los que la siguen.
- **Poner este fondo en todos** (o **Usar esta lista en todos**): los demás monitores pasan a mostrar lo mismo.
- **Quitar el fondo:** el monitor deja de mostrar un fondo de la app y deja su lista. No borra nada de tu biblioteca.

## Importar un archivo

Con «Importar archivo», o arrastrando uno o varios archivos a la ventana. Sirven videos `mp4`, `webm` y `mkv`, e imágenes `png`, `jpg`, `jpeg` y `webp`.

- El archivo **se copia** a tu carpeta de fondos: el original no se toca, y el fondo sigue aunque lo borres.
- Un archivo dañado no se importa, y se dice por qué. Si a tu equipo le falta con qué leer un video, se importa igual, sin miniatura.
- La copia la hace el daemon: sigue aunque cierres la ventana.
- En Linux el selector de archivos es el de tu escritorio, por `xdg-desktop-portal`. Si no aparece, instala el portal de tu escritorio (por ejemplo `xdg-desktop-portal-gtk` en Sway) o arrastra el archivo.

## Quitar un fondo

El botón aparece al pasar por la miniatura, y siempre pregunta antes. Borra la carpeta de ese fondo con todo lo que tiene, y **no se puede deshacer**. Si estaba puesto en un monitor, ese monitor queda sin fondo.

Una carpeta sin `manifest.json` no se puede quitar desde la app: podría tener archivos tuyos y no un fondo.

## «El servicio de fondos está apagado»

No es un error: el daemon no está corriendo. «Encender el servicio» abre el `miraishin-daemon` que está en la misma carpeta que la app. Si lo enciendes de otra forma, la app se conecta sola.

## Compilar

Hace falta Node.js 22 y Rust estable. En Linux, además, los archivos de desarrollo de WebKitGTK 4.1 (`libwebkit2gtk-4.1-dev` en Debian y Ubuntu, `webkit2gtk4.1-devel` en Fedora).

```
npm ci
npm run build:app
cd apps/app/src-tauri
cargo build
```

`npm run build:app` va primero porque la interfaz queda dentro del ejecutable. Para usar el botón de encender, copia `miraishin-daemon` junto a la app compilada.

`npm run dev:app` abre solo la interfaz en `http://127.0.0.1:5194`, con datos de ejemplo.
