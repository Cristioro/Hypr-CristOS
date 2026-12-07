# CristOS: Audio y Notificaciones en el panel de Rust

## Objetivo

Completar la interfaz que se abre con `Super + Shift + I`. Las tres pestañas
comparten una ventana Rust/GTK4 y conservan el aspecto del panel que ya se
probó: paleta de Matugen, tipografía, desenfoque, esquinas y tarjetas.
Cambiar de pestaña no cierra la ventana ni abre otro panel.

## Enfoques considerados

- **Migrar las pestañas primero, el servicio después** (elegido). Audio
  reutiliza el mezclador existente y Notificaciones usa un puente al
  Quickshell que ya recibe los avisos. Las pantallas se pueden comparar
  antes de cambiar el servicio de escritorio.
- **Migrar interfaz y servicio a la vez.** Quita la dependencia de
  Quickshell del centro de control en una sola entrega, pero acopla la
  réplica visual al cambio de servidor de notificaciones, los emergentes
  y su integración con Waybar.

## Primera parte

- **Audio:** reproducir la tarjeta de volumen general y el selector de
  salida, más las tarjetas por aplicación con volumen, silencio y cambio
  de salida. Usar `wpctl` para el volumen general y
  `cristos-cc/audio-mixer.py` para las salidas y los flujos. Cargar sin
  bloquear la ventana y actualizar mientras la pestaña está visible.
  Conservar las tarjetas por identificador de flujo para que un refresco
  no interrumpa el ajuste de volumen.
- **Notificaciones:** reproducir la lista agrupada por aplicación, el
  estado vacío, los botones de acción, descartar un aviso y limpiar el
  historial. Mostrar nombre de la aplicación, hora, título, cuerpo e
  imagen o icono. GTK resolverá iconos de tema y archivos locales
  compatibles; si una imagen solo es accesible dentro de Qt, usará el
  icono de la aplicación o uno genérico. Tratar títulos y cuerpos como
  texto plano.
- **Navegación:** usar las mismas pestañas, el acceso «Mezclador por
  aplicación», el botón de cierre y Escape. Cargar cada vista al abrirla
  y detener el refresco al salir de ella. Mostrar estados de carga,
  lista vacía y error dentro de la pestaña correspondiente.

### Puente de notificaciones

Esta parte incluye ampliar `~/.config/quickshell/cristos-cc/shell.qml`
con un IPC adicional. El puente expone una vista de las tarjetas y
delega las acciones al servidor actual por ID de aviso e identificador
de acción. Los métodos públicos de Quickshell y Waybar conservan su
comportamiento. Si el puente no está disponible, el panel Rust muestra
un acceso a la vista original.

La lista refleja altas, ediciones y cierres mientras la pestaña está
abierta, conservando la posición de lectura. Abrirla pone a cero los
no leídos. Mientras esté visible, los avisos nuevos aparecen en la
lista y no generan burbuja ni incrementan el contador de Waybar, igual
que en la vista original. Rust renueva una señal de visibilidad de
corta duración: salir de la pestaña la cancela y, si Rust se cierra de
forma abrupta, caduca sola para que vuelvan los avisos emergentes.

## Activación y comprobación

El historial actual vive en memoria y la configuración de Quickshell usa
`keepOnReload: false`. Probar el puente con un bus de sesión aislado y
una copia temporal de la configuración con el mismo nombre, en sus propios
directorios XDG. Así el Rust de producción se puede probar sin descubrir
la instancia real ni requerir una opción especial. Activar ambas pestañas
en la sesión actual tras las pruebas aisladas. El usuario aceptó perder
el historial de hoy al recargar Quickshell. El servicio y sus avisos
emergentes mantienen sus puntos de entrada, igual que el panel original
y Waybar.

Comprobar en Hyprland que se puede alternar entre las tres pestañas sin
abrir otra ventana; usar audio de prueba para comprobar lectura y acciones
del mezclador y avisos de prueba para comprobar historial, acciones,
descartes, lectura y reanudación de emergentes al cerrar la pestaña o
perder la conexión. Verificar que la sesión real sigue usando su
servidor de notificaciones y que el panel de Rust cierra como antes.

## Segunda parte

Una vez probadas las dos pestañas, sustituir el servicio de notificaciones
de Quickshell. Esa parte tendrá su propio diseño: recepción de avisos,
emergentes, acciones, «No molestar», indicador de Waybar, arranque de sesión
y recuperación si falla el nuevo servidor.
