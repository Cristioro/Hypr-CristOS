# Servicio de notificaciones en Rust

Fecha: 2026-12-05
Estado: propuesto (pendiente de aprobación)
Sustituye a: Quickshell (`cristos-notifications.service`)

## Objetivo

Reemplazar el servidor de notificaciones de Quickshell por un servicio
propio en Rust que conserve la experiencia actual: burbujas con estilo
CristOS, historial, acciones, «No molestar», indicador y contador de
Waybar, y arranque con la sesión. El panel de control en Rust pasa a leer
el historial directamente del servicio, sin Quickshell de por medio.

Decisiones ya tomadas con el usuario:

- El historial **persiste** en disco y sobrevive reinicios.
- Las burbujas muestran **botones de acción** (hasta dos) y el cuerpo
  ejecuta la acción por defecto si existe.

## Arquitectura

Un único proceso residente, `cristos-notifyd`, dueño de
`org.freedesktop.Notifications` y de una interfaz privada
`org.cristos.Notifications`. El mismo proceso dibuja las burbujas con
GTK4 + layer-shell, igual que el panel.

```
apps ──D-Bus──▶ cristos-notifyd ──▶ burbuja GTK (layer overlay)
                        │
                        ├──▶ historial.json / status.json (estado)
                        ├──D-Bus──▶ panel cristos-cc-rust
                        └──archivos──▶ Waybar (cada 2 s)
```

- Proyecto independiente en `~/.config/cristos-notifyd/`, con su propio
  `Cargo.toml`, pruebas y binario `~/.local/bin/cristos-notifyd`. No se
  refactoriza el panel para no arriesgar lo que ya funciona.
- Se reutiliza la estética copiando el cargador de paleta de Matugen y
  los estilos de tarjeta de notificación del panel; la paleta se recarga
  en vivo desde `~/.config/quickshell/cristos-cc/colors.json`.
- El panel no depende de Quickshell: habla por D-Bus con el servicio.

## Interfaz estándar

Ruta `/org/freedesktop/Notifications`:

| Método / señal | Comportamiento |
| --- | --- |
| `GetCapabilities` | `["body", "actions", "icon-static"]`. Sin markup. |
| `GetServerInformation` | `("CristOS", "CristOS", "1.0", "1.2")`. |
| `Notify` | Registra el aviso, devuelve id, muestra burbuja salvo DND o lectura activa. |
| `CloseNotification` | Cierra el aviso vivo y emite `NotificationClosed(id, 3)`. |
| `NotificationClosed(u,u)` | Razones: 1 caducado, 2 descartado por el usuario, 3 cierre por D-Bus. |
| `ActionInvoked(u,s)` | Al pulsar un botón o la acción por defecto. |

Detalles de `Notify`:

- `replaces_id` distinto de 0 y existente actualiza la entrada y conserva
  el id; no emite cierre ni suma no leídos.
- `expire_timeout < 0` usa 5 s (igual que hoy); `0` deja la burbuja fija
  hasta cerrarla; un valor positivo se respeta.
- Hints soportados: `urgency`, `image-path`/archivo local, `desktop-entry`
  como respaldo del icono, `transient` (se muestra y queda solo en
  memoria durante la sesión; nunca se escribe en disco). `image-data` se
  ignora en esta versión y se usa el icono de la aplicación.
- Título y cuerpo se tratan como texto plano (sin Pango markup), igual
  que el panel actual. Se recortan a 4 000 caracteres.
- Las acciones se guardan con `identifier` y `text`; el identificador
  `default` se ejecuta al pulsar el cuerpo. Las acciones solo son válidas
  mientras la notificación está viva, como exige el protocolo.

## Interfaz privada

Ruta `/org/cristos/Notifications`, interfaz `org.cristos.Notifications`:

| Método | Retorno | Uso |
| --- | --- | --- |
| `Snapshot(lease_ms)` | `s` JSON | Historial + DND; renueva el arriendo de lectura. |
| `ToggleDnd` | — | Alterna «No molestar»; persiste el estado. |
| `Clear` | — | Vacía el historial y cierra los avisos vivos con razón 2. |
| `Dismiss(id)` | — | Descarta un aviso concreto con razón 2. |
| `Action(id, identifier)` | `b` | Ejecuta una acción viva; `false` si ya no existe. |

`Snapshot` devuelve el mismo JSON que consumía el panel:

```json
{
  "dnd": false,
  "entries": [{
    "id": 7, "app": "Spotify", "icon": "spotify", "image": "",
    "title": "Reproduciendo", "body": "…", "time": "20:24",
    "actions": [{"identifier": "next", "text": "Siguiente"}],
    "live": true
  }]
}
```

El panel llama `Snapshot(3000)` cada segundo mientras la pestaña está
visible. El arriendo evita burbujas mientras el panel está abierto y
caduca solo si el panel muere. `Snapshot` con arriendo activo pone los no
leídos a cero.

## Burbujas

- Ventana layer-shell `overlay`, ancho 390, arriba a la derecha bajo
  Waybar, sin foco de teclado; namespace `cristos-toasts` para que
  Hyprland aplique el mismo blur.
- Una sola burbuja a la vez, como hoy: un aviso nuevo reemplaza el
  anterior y reinicia el temporizador.
- Cabecera con icono, aplicación, hora y botón ✕; título, cuerpo y hasta
  dos botones de acción. El cuerpo es clicable si hay acción `default`.
- El temporizador se pausa al pasar el ratón y se reanuda al salir.
- Con «No molestar» o lectura activa no se muestra burbuja, pero el aviso
  sí entra al historial.
- Monitor: el primario. Con un solo monitor no hay diferencia; el
  soporte multi-monitor queda fuera de esta versión.

## Estado y persistencia

Directorio `$XDG_STATE_HOME/cristos-notifications` (por defecto
`~/.local/state/...`), permisos 700; archivos 600:

- `state.json`: `{version, dnd, unread, entries[]}` con máximo 100
  entradas. Escritura atómica (temporal + rename) y `fsync` diferido.
- `status.json`: `{dnd, count, unread}` derivado, reescrito en cada
  cambio. Es lo que lee Waybar; si falta, la barra muestra estado inactivo.

Al arrancar se carga el estado; si el archivo está corrupto se aparta como
`state.json.bad` y se empieza vacío sin perder la sesión.

## Integración con Waybar y scripts

`~/.config/hypr/scripts/notifications.sh` se reescribe:

- `status|json|waybar`: leen `status.json` con respaldo inactivo.
- `toggle`: `gdbus` → `ToggleDnd`.
- `clear`: `gdbus` → `Clear`.
- `controls`: abre el panel en «Controles».
- `notifications|show`: abre el panel en «Notificaciones».

El panel gana `--tab <controls|audio|notifications>` manejado con
`GApplication` (`HANDLES_COMMAND_LINE`), de modo que una segunda
invocación cambia de pestaña en la ventana existente. El atajo
`Super+Shift+I` sigue abriendo Controles. La pestaña Notificaciones
conserva la píldora «No molestar» que ofrecía la vista de Quickshell,
ahora conectada por D-Bus.

`glassy-system.sh`, `control-center-state.sh`, `settings-core.sh` y el
indicador de Waybar siguen usando los mismos subcomandos, así que no
cambian.

## Arranque, relevo y vuelta atrás

- La unidad mantiene su envoltorio actual
  (`cristos-notifications-service.sh`), que pasa a lanzar
  `cristos-notifyd` y espera a que sea el dueño del nombre. Si el binario
  muere, el envoltorio lanza Mako fuera del cgroup como respaldo, igual
  que hoy. La unidad sigue con `Restart=no`: el respaldo lo gestiona el
  envoltorio y reiniciar pelearía con Mako.
- Si el nombre ya pertenece a otro proceso, el servicio no lo roba: sale
  con error y lo registra.

Secuencia de activación:

1. Detener `cristos-notifications.service` y confirmar que el nombre
   quedó libre.
2. Instalar binario, fuente y unidad con hash verificado; `daemon-reload`.
3. Arrancar el servicio y comprobar que el PID dueño es `cristos-notifyd`.
4. `notify-send` real: burbuja, historial, Waybar, panel y DND.
5. Reiniciar el servicio y comprobar que el historial sobrevive.

Vuelta atrás: detener el servicio nuevo, restaurar unidad y lanzador de
Quickshell desde la copia, arrancar y verificar que el dueño vuelve a ser
Quickshell y que un aviso de prueba aparece.

## Pruebas

1. **Unitarias** (sin pantalla): reemplazo por id, límite de 100,
   transitorios, no leídos, DND, caducidad 0/negativa/positiva,
   serialización y recuperación de un `state.json` corrupto.
2. **Integración D-Bus aislada** con `dbus-run-session` y
   `CRISTOS_STATE_DIR` temporal: `Notify`/`notify-send`, `Snapshot`,
   `CloseNotification`, señales y persistencia. El servicio admite un
   modo sin burbuja solo para esta prueba.
3. **Burbuja en Hyprland aislada** (bus privado): geometría de la capa,
   captura tras la transición, cierre por ✕ y por caducidad.
4. **Panel**: pestaña Notificaciones contra el servicio real, botones de
   acción, DND y cambio de pestaña por `--tab`.
5. **Waybar**: `notifications.sh waybar` devuelve JSON válido en estado
   inactivo, con avisos, no leídos y DND; `shellcheck` limpio.
6. **Sesión real**: relevo completo con aviso de prueba, reinicio del
   servicio, persistencia y ensayo de vuelta atrás.

## Fuera de alcance

- Sonido de notificación.
- Decodificar `image-data` incrustado.
- Varios monitores y agrupación/colapso de avisos apilados.
- Markup en títulos o cuerpos.
