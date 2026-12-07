# Iconos de notificaciones: diseño

**Objetivo:** que la burbuja y el historial muestren el icono real de la
aplicación que envía el aviso, a 24 px, como hacía la versión Qt.

## Problema

El demonio Rust solo acepta rutas absolutas en `image-path` y usa
`desktop-entry` como nombre literal de icono. Por eso:

- `notify-send -i firefox` guarda `image="firefox"` y muestra el icono
  genérico.
- Vesktop guarda `icon="vesktop"`, que no existe en el tema; su archivo
  `/usr/share/applications/vesktop.desktop` declara `Icon=vesktop-bin`,
  que sí existe en `hicolor`.

## Orden de resolución

Para cada aviso, el primero que acierte gana:

1. `image` como archivo local (`file://` o ruta absoluta existente).
2. `icon` como archivo local.
3. `image` como nombre del tema de iconos.
4. `icon` como nombre del tema (sin sufijo `.desktop`).

Ambos archivos locales se comprueban antes que cualquier nombre del tema,
de modo que una ruta de `icon` gana a un `image` que solo sea nombre del
tema.
5. `icon` como id de entrada de escritorio: se busca `<id>.desktop` en
   `$XDG_DATA_HOME/applications` y en cada `$XDG_DATA_DIRS/applications`,
   se lee su `[Desktop Entry] Icon=` y se resuelve como archivo o nombre.
6. `desktop_entry` (hint) con el mismo procedimiento que el paso 5.
7. Si alguno de los tres datos venía informado pero nada se resolvió,
   icono genérico `application-x-executable-symbolic`.
8. Si no venía ningún dato, no se muestra icono.

`~/.local/share/applications` se usa por defecto si `XDG_DATA_HOME` no
está definido; `/usr/local/share` y `/usr/share` si no lo está
`XDG_DATA_DIRS`. Las entradas absolutas terminadas en `.desktop` también
se aceptan. La lectura usa `glib::KeyFile`; no se añaden dependencias.

## Datos

- `Entry` e `Incoming` del demonio y `Entry` del panel ganan
  `desktop_entry: String` con `#[serde(default)]` para leer estados
  antiguos.
- `main.rs` deja de copiar `desktop-entry` dentro de `icon`: conserva
  `icon` como `app_icon` y guarda el hint en `desktop_entry`.
- Los avisos ya persistidos con `icon="vesktop"` se arreglan con el paso
  5, sin migración.
- El snapshot D-Bus gana ese campo; un panel viejo lo ignora.

## Presentación

- Burbuja: icono de 24 px, sin la pastilla de fondo que hoy lo envuelve
  (Qt no la tenía). Si no hay icono, no se crea el widget y el nombre de
  la app queda alineado a la izquierda.
- Historial: 24 px y se omite el widget cuando no hay icono.
- El respaldo genérico solo aparece cuando el aviso traía datos de icono
  pero no se pudieron resolver.

## Fuera de alcance

Hints `image-data`/`image_data` (píxeles crudos), iconos de acciones,
iconos animados y miniaturas del cuerpo del aviso.
