# App de escritorio

> En desarrollo: todavía no se publica. Por ahora muestra tu biblioteca, tus monitores y el estado del daemon. Elegir fondos, importar archivos y las listas llegan en próximas versiones; mientras tanto se usa [`miraishin-ctl`](daemon.md).

La app es solo una ventana. El fondo lo pone el [daemon](daemon.md), que sigue trabajando cuando la cierras. La app no lee la base ni los archivos: todo se lo pide al daemon.

## Qué hay

- **Mi biblioteca:** los fondos que hay en tu carpeta, cuáles están en uso y cuáles tienen problemas. El buscador de arriba filtra por nombre. «Volver a leer la carpeta» busca fondos nuevos.
- **Monitores:** cada monitor a escala, el fondo que tiene, si está en pausa y por qué, y qué hacer si el fondo no se pudo mostrar.
- **Ajustes:** tema (oscuro, claro o como el sistema), idioma (español, inglés o como el sistema) y los datos del daemon.
- **Explorar** y **Listas:** llegan en próximas versiones.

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
