# Audio y Notificaciones en Rust — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Integrar el mezclador y el historial de avisos en el panel `Super + Shift + I`.

**Architecture:** Un `gtk::Stack` presenta las tres vistas sin cerrar la ventana. Audio usa los comandos existentes; Notificaciones consume un puente IPC nuevo, con una señal de visibilidad temporal para conservar la semántica actual de lectura.

**Tech Stack:** Rust, GTK4, gtk4-layer-shell, GTK CSS y Matugen; `wpctl` y `audio-mixer.py`; Quickshell IPC y D-Bus durante esta etapa.

**Spec:** [Primera parte](../specs/2026-12-01-audio-notificaciones-design.md).

## Global Constraints

- «Las tres pestañas comparten una ventana Rust/GTK4 y conservan el aspecto del panel que ya se probó: paleta de Matugen, tipografía, desenfoque, esquinas y tarjetas».
- «Cambiar de pestaña no cierra la ventana ni abre otro panel».
- Cargar y refrescar cada vista solo mientras esté activa. Conservar su posición de lectura y el control del deslizador durante el uso.
- «Los métodos públicos de Quickshell y Waybar conservan su comportamiento».
- «Tratar títulos y cuerpos como texto plano».
- «Activar ambas pestañas en la sesión actual tras las pruebas aisladas».
- El directorio de trabajo no es un repositorio Git. Hacer la entrega local y respaldar los archivos vivos antes de activarla.

## Review Focus

1. Un flujo desaparece o cambia de volumen durante un arrastre: se conserva el ajuste que aún está en edición y se retira la tarjeta del flujo que terminó. Tarea 1.
2. Hay cero flujos, ninguna salida válida o un fallo del servicio de audio: mostrar el estado correcto y deshabilitar las acciones indisponibles. Tarea 1.
3. El cliente Rust desaparece sin cerrar su pestaña: el servidor vuelve a emitir avisos emergentes cuando vence la señal de visibilidad. Tarea 2.
4. Una aplicación actualiza el aviso y cambia el orden de sus acciones: cada botón apunta al identificador de acción original y una acción retirada no se ejecuta. Tarea 2.
5. El puente no responde o una imagen solo existe en Qt: dejar accesible el historial original y usar un icono compatible en las tarjetas que sí se reciban. Tarea 3.

---

## Tarea 1: navegación y mezclador nativo

**Archivos:** crear `src/audio.rs`; modificar `src/main.rs` y `src/panel.css`.

**Interfaces:**
- Entrada: `python3 ~/.config/quickshell/cristos-cc/audio-mixer.py` devuelve `{ok,sinks,routes,streams}`. Las acciones son `default <nombre> [puerto]`, `volume <streamId> <0-100>`, `mute <streamId>` y `move <streamId> <sinkIndex>`. `wpctl get-volume @DEFAULT_AUDIO_SINK@` devuelve el volumen general y `[MUTED]` cuando aplica.
- Salida: `audio::MixerPage::new(config: &Path) -> MixerPage`, `MixerPage::widget(&self) -> &gtk::ScrolledWindow` y `MixerPage::set_active(&self, active: bool)`. En `build_panel`, las dos entradas a Audio seleccionan la página `audio` del `gtk::Stack`; `controls` sigue siendo la inicial.

- [ ] Escribir las pruebas enfocadas en `src/audio.rs`: `flow_keeps_its_widget_during_refresh` aplica instantáneas con IDs `[7,8]` y `[8,9]`, pide conservar la edición local del flujo `8` de 42 % ante un valor entrante de 37 % y comprueba que el widget `8` se conserva, que `7` sale y que `9` entra. `distinguishes_empty_audio_from_unavailable_audio` comprueba que `ok:true` con listas vacías muestra el estado vacío y deshabilita el selector, y que `ok:false` muestra un error.
- [ ] Ejecutar `CARGO_TARGET_DIR="$HOME/.cache/cristos-cc-rust/target" cargo test --locked --release audio::tests`. Esperar fallo por ausencia del mezclador o de la reconciliación, no por un JSON inválido.
- [ ] Implementar `MixerPage` con tarjetas por ID, volumen y silencio general, selector de salida predeterminada y volumen, silencio y salida por aplicación. Reutilizar los controles y la ejecución asíncrona de `main.rs`. Refrescar al activar, después de una acción y a intervalos mientras se ve Audio; descartar resultados tardíos al salir. No escribir volúmenes ni salidas al aplicar una instantánea.
- [ ] En `build_panel`, añadir el `gtk::Stack`, conservar la clase activa de los botones y conectar el acceso «Mezclador por aplicación» con la vista Audio. Mantener accesible Notificaciones desde el botón original mientras se añade su vista.
- [ ] Repetir `CARGO_TARGET_DIR="$HOME/.cache/cristos-cc-rust/target" cargo test --locked --release audio::tests`. Esperar que todos los casos de Audio pasen.
- [ ] Probar en Hyprland el cambio de página, Escape y una tarjeta de audio en un flujo de prueba dirigido a una salida nula temporal. Verificar que el volumen y la ruta predeterminada reales no cambian durante la prueba.

## Tarea 2: puente de Quickshell aislado

**Archivos:** preparar una copia temporal de `~/.config/quickshell/cristos-cc/`; el único cambio para trasladar luego a la configuración viva es `shell.qml`.

**Interfaces:**
- Entrada: `shell.history`, `shell.unread`, `shell.dnd` y las acciones de `NotificationServer` que ya usa la vista original.
- Salida en el `IpcHandler` `notifications`: `rustViewSnapshot(): string`, que devuelve `{dnd,entries}` y mantiene la vista activa; `rustEndView(): void`; `rustAction(id: int, identifier: string): bool`. Cada entrada contiene `id`, `app`, `icon`, `image`, `title`, `body`, `time` y `actions: [{identifier,text}]`. Reutilizar `dismiss(id)` y `clear()`.

- [ ] Preparar una prueba de integración en `/tmp/opencode` con un `dbus-run-session`, una copia temporal de la configuración con el mismo nombre y directorios XDG de prueba. Lanzar Quickshell con la ruta de prueba y seleccionar su IPC explícitamente cuando se compruebe el puente. No usar el servicio systemd real en la prueba. Inyectar avisos de prueba y comprobar:
  - `rustViewSnapshot()` devuelve entradas ordenadas como el historial, pone `unread` en `0` y evita incrementos o emergentes durante la lectura.
  - Actualizar un mismo ID cambia el cuerpo que devuelve la instantánea. `rustAction(id, "open")` devuelve `true` e invoca `open` aun si las acciones vienen reordenadas; devuelve `false` cuando la acción ya no existe.
  - Tras `rustEndView()` y tras caducar una señal no renovada, los avisos nuevos vuelven a sumar no leídos y pueden producir emergentes.
  - `dismiss` y `clear` actualizan la instantánea, y `json()` conserva `{dnd,count,unread}`.
- [ ] Ejecutar la prueba con la copia anterior al cambio. Esperar que el servidor aislado funcione y que falle solo al llamar al primer método `rust*` ausente.
- [ ] Implementar en la copia `rustViewSnapshot`, `rustEndView` y `rustAction`. Usar una señal que venza tras 3,5 s sin renovación y un estado visible compartido con la vista original. Al entrar, marcar leídos y ocultar el emergente activo; en cada aviso, aplicar la política de la vista original si cualquiera de las dos vistas está abierta.
- [ ] Repetir la prueba en la copia; verificar que todas las consultas y efectos corresponden solo a esa instancia y que el dueño del bus real sigue siendo el mismo proceso.

## Tarea 3: historial nativo y activación

**Archivos:** crear `src/notifications.rs`; modificar `src/main.rs` y `src/panel.css`; activar el cambio validado de `~/.config/quickshell/cristos-cc/shell.qml`.

**Interfaces:**
- Entrada: métodos y JSON de la Tarea 2; `quickshell ipc -c cristos-cc call notifications openNotifications` como acceso alternativo.
- Salida: `notifications::NotificationsPage::new(window: &gtk::ApplicationWindow) -> NotificationsPage`, `NotificationsPage::widget(&self) -> &gtk::ScrolledWindow` y `NotificationsPage::set_active(&self, active: bool)`. Nombre de página `notifications` en el `gtk::Stack`.

- [ ] Escribir casos `bridge_failure_offers_original_view` y `unsupported_image_uses_application_icon` en `src/notifications.rs`: diferenciar error de una lista vacía; resolver `image://quickshell/...` con el icono local `dialog-information` de la entrada o, si falta, con uno genérico. Agregar un caso con `<b>Aviso</b>` que se muestre literalmente.
- [ ] Ejecutar `CARGO_TARGET_DIR="$HOME/.cache/cristos-cc-rust/target" cargo test --locked --release notifications::tests`. Esperar fallo porque falta la página o sus manejadores.
- [ ] Implementar `NotificationsPage`: instantánea al entrar y cada segundo mientras se ve; combinar por ID y agrupar por aplicación, conservar el scroll y refrescar tras descartar, limpiar o invocar. Serializar renovación y fin de vista para que no quede una renovación tardía al salir. Ante falta del puente, ofrecer «Abrir historial original».
- [ ] Conectar la página al `gtk::Stack` y finalizar su señal de lectura al volver a Controles, pasar a Audio o cerrar la ventana. Mantener los atajos y el cambio de paleta de Matugen.
- [ ] Ejecutar `cargo fmt --check`, `CARGO_TARGET_DIR="$HOME/.cache/cristos-cc-rust/target" cargo test --locked --release` y `CARGO_TARGET_DIR="$HOME/.cache/cristos-cc-rust/target" cargo build --locked --release`. Los tres comandos deben terminar con código cero.
- [ ] En el bus aislado, abrir el GTK contra la copia temporal. Comprobar que la lista se actualiza con el scroll estable y que un aviso posterior al cierre vuelve a contarse como no leído.
- [ ] Respaldar el `shell.qml` actual y el binario del prototipo en un directorio temporal de `/tmp/opencode`. Verificar que el parche probado coincide con la versión viva y aplicarlo mediante `patch`. Esperar la recarga de Quickshell; si no expone los métodos nuevos, reiniciar una vez `cristos-notifications.service` y confirmar que recupera `org.freedesktop.Notifications`. Si el servicio no recupera su estado, restaurar el respaldo antes de continuar.
- [ ] Instalar el binario de release en `~/.local/bin/cristos-cc-rust`. Confirmar que Hyprland conserva `Super + Shift + I`, que se abren las tres pestañas dentro de la misma capa y que la capa se cierra. Comprobar con un aviso de prueba que Quickshell sigue siendo el servidor y que `notifications.sh` y Waybar responden; retirar solo los avisos de prueba, sin limpiar otros avisos recién llegados.

## Revisión del plan

- [x] Cobertura del diseño y límites de la primera parte.
- [x] Pasos concretos con resultados comprobables.
- [x] Nombres y contratos consistentes entre tareas.
- [x] Los cinco casos de revisión tienen un paso de prueba.
- [x] Extensión proporcionada y sin implementación prematura.
