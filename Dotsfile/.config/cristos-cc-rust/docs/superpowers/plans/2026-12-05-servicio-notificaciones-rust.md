# Servicio de notificaciones en Rust — Plan de implementación

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Sustituir Quickshell por `cristos-notifyd`, un servicio Rust que recibe avisos, dibuja burbujas con estilo CristOS y alimenta al panel y a Waybar.

**Architecture:** Un binario residente (crate nuevo en `~/.config/cristos-notifyd`) es dueño de `org.freedesktop.Notifications`, guarda el historial en JSON y expone una interfaz privada D-Bus. El panel deja de invocar `quickshell ipc` y consume esa interfaz; Waybar lee un `status.json` derivado.

**Tech Stack:** Rust 2024, GTK4 0.11 + gtk4-layer-shell 0.9, gio/glib, serde/serde_json, D-Bus de sesión, Bash, systemd user.

**Spec:** `~/.config/cristos-cc-rust/docs/superpowers/specs/2026-12-05-servicio-notificaciones-rust-design.md`

## Global Constraints

- No hay repositorio Git. Cada tarea termina con `cargo fmt --check`, sus pruebas y una entrada en el libro de hashes de `/tmp/opencode/cristos-notifyd.<rand>/checkpoints.sha256`; no hay commits.
- Nada de tocar el servicio real, `notifications.sh`, el envoltorio ni el panel instalado antes de la tarea 9. Todo se prueba con `dbus-run-session` y `CRISTOS_STATE_DIR` temporal.
- Copia de interfaz en español; títulos y cuerpos siempre texto plano.
- Historial máximo 100; `state.json` y `status.json` con permisos 600 dentro de un directorio 700.
- El contrato con Waybar es exacto: `{"dnd":bool,"count":int,"unread":int}` en `status.json`.
- No se editan `~/.config/waybar/config.jsonc` ni `style.css`; los módulos ya llaman a `notifications.sh`.
- `Super+Shift+I` sigue abriendo Controles sin argumentos.
- El panel no vuelve a llamar a Quickshell. Destino privado fijo: `org.cristos.Notifications`, ruta `/org/cristos/Notifications`.
- Nunca se roba el nombre `org.freedesktop.Notifications` si otro proceso lo posee.

## Review Focus

Cada línea tiene su prueba en la tarea indicada.

1. Llega un `replaces_id` mientras la burbuja está visible: mismo id, sin duplicado, temporizador reiniciado. (Tarea 1: `replacing_updates_id_and_moves_entry_to_the_front`; tarea 6: guion de burbuja con reemplazo.)
2. `expire_timeout=0`: la burbuja no caduca, ni con el ratón encima. (Tarea 6: `expiry_delay_is_none_for_persistent_notifications` y caso en `verify-toast.sh`.)
3. Entradas D-Bus raras: lista de acciones impar, hints ausentes, cuerpo de 5 000 caracteres. (Tarea 4: `ignores_malformed_action_pairs`, `truncates_long_text`.)
4. El servicio está caído o se reinicia: el panel muestra reintento y el historial sobrevive. (Tarea 7: `snapshot_failure_offers_retry`; tarea 5: reinicio sin perder entradas.)
5. El nombre ya pertenece a Quickshell o Mako: el servicio nuevo se niega y no mata al dueño. (Tarea 8: `wrapper_refuses_occupied_name`.)

---

## Estructura de archivos

**Crate nuevo `~/.config/cristos-notifyd/`**

- `Cargo.toml` — paquete `cristos-notifyd`, lib + bin.
- `src/lib.rs` — exporta `model`, `dbus`, `theme`, `toast`.
- `src/model.rs` — `Entry`, `Action`, `Incoming`, `Store`: ids, historial, DND, no leídos, arriendo, persistencia.
- `src/dbus.rs` — XML, parseo de hints/acciones, textos saneados.
- `src/main.rs` — binario: bus, nombre, señales, carga de estado, wiring con burbuja.
- `src/theme.rs` — paleta Matugen + CSS, copiado del panel.
- `src/style.css` — estilos de la burbuja equivalentes a `.notification-card`.
- `scripts/notifications.sh` — reemplazo staged del puente de Waybar.
- `scripts/cristos-notifications-service.sh` — envoltorio staged con respaldo Mako.
- `scripts/verify-dbus.sh`, `scripts/verify-toast.sh`, `scripts/verify-scripts.sh`, `scripts/verify-wrapper.sh` — pruebas aisladas.

**Panel existente `~/.config/cristos-cc-rust/`**

- `src/service.rs` — cliente D-Bus y tipos `Snapshot`/`Entry`/`Action`.
- `src/notifications.rs` — usa el cliente, arriendo, reintento, acciones vivas y píldora DND.
- `src/main.rs` — `--tab` con `GApplication`.
- `src/panel.css` — estilo de la píldora DND de notificaciones.

---

### Task 1: Modelo del historial

**Files:**
- Create: `~/.config/cristos-notifyd/Cargo.toml`
- Create: `~/.config/cristos-notifyd/src/lib.rs`
- Create: `~/.config/cristos-notifyd/src/model.rs`
- Test: módulo `#[cfg(test)]` en `src/model.rs`

**Interfaces:**
- Consumes: nada.
- Produces: `Action { identifier, text }`; `Entry { id, app, icon, image, title, body, time, actions, live, transient }`; `Incoming { app, icon, image, title, body, time, actions, replaces_id, transient }`; `Accepted { id, replaced, transient, entry, evicted: Vec<u32> }`; `Store::{new, notify, close, dismiss, clear, action, entries, entry}`.

- [ ] **Step 1: Escribir las pruebas que fallan**

En `src/model.rs`, con `Store::new()` y un helper `incoming(title)`:

```rust
#[test]
fn new_notification_gets_sequential_ids_and_newest_first() {
    let mut store = Store::new();
    assert_eq!(store.notify(incoming("uno")).id, 1);
    assert_eq!(store.notify(incoming("dos")).id, 2);
    assert_eq!(store.entries()[0].title, "dos");
    assert_eq!(store.entries()[1].title, "uno");
}

#[test]
fn replacing_updates_id_and_moves_entry_to_the_front() {
    let mut store = Store::new();
    let first = store.notify(incoming("uno"));
    store.notify(incoming("dos"));
    let mut replacement = incoming("uno actualizado");
    replacement.replaces_id = first.id;
    let accepted = store.notify(replacement);
    assert_eq!(accepted.id, first.id);
    assert!(accepted.replaced);
    assert_eq!(store.entries().len(), 2);
    assert_eq!(store.entries()[0].title, "uno actualizado");
    assert_eq!(store.entries()[0].id, first.id);
}

#[test]
fn history_is_bounded_to_one_hundred_and_reports_evicted_live() {
    let mut store = Store::new();
    for index in 0..101 {
        store.notify(incoming(&format!("aviso {index}")));
    }
    assert_eq!(store.entries().len(), 100);
    assert_eq!(store.entries()[0].id, 101);
    assert!(store.entries().iter().all(|entry| entry.id != 1));
}

#[test]
fn closing_keeps_entry_but_disables_actions() {
    let mut store = Store::new();
    let mut input = incoming("con acción");
    input.actions = vec![Action { identifier: "abrir".into(), text: "Abrir".into() }];
    let id = store.notify(input).id;
    assert!(store.close(id));
    assert!(!store.entry(id).unwrap().live);
    assert!(!store.action(id, "abrir"));
}

#[test]
fn dismissing_removes_the_entry() {
    let mut store = Store::new();
    let id = store.notify(incoming("fuera")).id;
    assert!(store.dismiss(id));
    assert!(store.entry(id).is_none());
}

#[test]
fn clearing_returns_only_live_ids() {
    let mut store = Store::new();
    let live = store.notify(incoming("vivo")).id;
    let closed = store.notify(incoming("cerrado")).id;
    store.close(closed);
    assert_eq!(store.clear(), vec![live]);
    assert!(store.entries().is_empty());
}

#[test]
fn transient_entries_are_marked_for_memory_only() {
    let mut store = Store::new();
    let mut input = incoming("efímero");
    input.transient = true;
    let accepted = store.notify(input);
    assert!(accepted.transient);
    assert!(store.entry(accepted.id).unwrap().transient);
}
```

- [ ] **Step 2: Ejecutar y ver el fallo**

Run: `cargo test --lib`
Expected: errores de compilación porque `Store`/`Action` aún no existen.

- [ ] **Step 3: Implementar el modelo mínimo**

`Store` guarda `entries: Vec<Entry>` (más reciente primero), `next_id: u32`. `notify` reutiliza un `replaces_id` existente moviendo la entrada al frente, o crea id `next_id += 1`; recorta a 100 y devuelve en `evicted` los ids que todavía estaban `live`; `close` marca `live=false` y devuelve si estaba vivo; `dismiss` elimina y devuelve si estaba vivo; `clear` devuelve ids vivos y vacía; `action` exige `live` y un identificador existente.

`Cargo.toml` incluye desde ya `gtk` (con `v4_12`), `gtk4-layer-shell`, `serde` (derive) y `serde_json`; `profile.release.strip = "symbols"`.

- [ ] **Step 4: Verificar**

Run: `cargo fmt --check && cargo test --lib`
Expected: 7 pruebas pasan; 0 fallos.

- [ ] **Step 5: Checkpoint**

Run: `mkdir -p /tmp/opencode/cristos-notifyd.work && sha256sum Cargo.toml src/*.rs | tee -a /tmp/opencode/cristos-notifyd.work/checkpoints.sha256`
Expected: hashes listados, sin errores.

---

### Task 2: Persistencia y estado para Waybar

**Files:**
- Modify: `~/.config/cristos-notifyd/src/model.rs`
- Test: módulo de pruebas de `src/model.rs`

**Interfaces:**
- Consumes: `Store` y `Entry` de la tarea 1.
- Produces: `Store::load(dir: PathBuf) -> Store`; `Store::save(&self) -> io::Result<()>`; `Store::status_json(&self) -> String`; campos `pub dnd: bool`, `pub unread: u32`; `StateFile` interno `{version, dnd, unread, entries}`.

- [ ] **Step 1: Escribir las pruebas que fallan**

```rust
#[test]
fn state_round_trip_keeps_history_dnd_and_unread_without_live_actions() {
    let dir = temp_dir("roundtrip");
    let mut store = Store::new();
    store.notify(incoming("persistente"));
    store.dnd = true;
    store.unread = 3;
    store.save().unwrap();
    let loaded = Store::load(dir.clone());
    assert_eq!(loaded.entries().len(), 1);
    assert_eq!(loaded.entries()[0].title, "persistente");
    assert!(loaded.dnd);
    assert_eq!(loaded.unread, 3);
    assert!(!loaded.entries()[0].live);
    assert_eq!(loaded.next_id(), 2);
}

#[test]
fn transient_entries_are_not_written_to_disk() {
    let dir = temp_dir("transient");
    let mut store = Store::new();
    let mut input = incoming("efímero");
    input.transient = true;
    store.notify(input);
    store.notify(incoming("fijo"));
    store.save().unwrap();
    let loaded = Store::load(dir);
    assert_eq!(loaded.entries().len(), 1);
    assert_eq!(loaded.entries()[0].title, "fijo");
}

#[test]
fn corrupt_state_is_set_aside_and_replaced_by_empty_state() {
    let dir = temp_dir("corrupt");
    fs::write(dir.join("state.json"), b"{no es json").unwrap();
    let store = Store::load(dir.clone());
    assert!(store.entries().is_empty());
    assert!(dir.join("state.json.bad").is_file());
}

#[test]
fn status_json_matches_the_waybar_contract() {
    let mut store = Store::new();
    store.notify(incoming("uno"));
    store.dnd = true;
    store.unread = 2;
    let value: Value = serde_json::from_str(&store.status_json()).unwrap();
    assert_eq!(value["dnd"], true);
    assert_eq!(value["count"], 1);
    assert_eq!(value["unread"], 2);
}

#[test]
fn saved_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir("perms");
    Store::new().save().unwrap();
    assert_eq!(fs::metadata(dir.join("state.json")).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::metadata(dir.join("status.json")).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
}
```

`temp_dir(name)` crea `std::env::temp_dir().join(format!("cristos-notifyd-{name}-{}", std::process::id()))`, borra si existe, crea el directorio y devuelve la ruta.

- [ ] **Step 2: Ejecutar y ver el fallo**

Run: `cargo test --lib persistence`
Expected: FAIL porque `load`, `save`, `status_json` y `next_id` no existen.

- [ ] **Step 3: Implementar carga y escritura atómicas**

`load` lee `state.json`; si falta, devuelve vacío; si no parsea, renombra a `state.json.bad` y devuelve vacío. Al cargar fuerza `live=false` y `transient=false`, recorta a 100 y calcula `next_id = max(id)+1` (mínimo 1). `save` crea el directorio con 700, escribe `state.json` (solo entradas no transitorias) y `status.json` mediante archivo temporal con 600 + `rename`, y añade `pub fn next_id(&self) -> u32`.

- [ ] **Step 4: Verificar**

Run: `cargo fmt --check && cargo test --lib`
Expected: 12 pruebas pasan.

- [ ] **Step 5: Checkpoint**

Run: `sha256sum src/model.rs | tee -a /tmp/opencode/cristos-notifyd.work/checkpoints.sha256`

---

### Task 3: Lectura, No molestar y Snapshot

**Files:**
- Modify: `~/.config/cristos-notifyd/src/model.rs`
- Test: módulo de pruebas de `src/model.rs`

**Interfaces:**
- Consumes: `Store`, `Entry`, `Action` de tareas 1–2.
- Produces: `Store::toggle_dnd(&mut self) -> bool`; `Store::watching(&self) -> bool`; `Store::snapshot(&mut self, lease_ms: u64) -> String` con `{dnd, entries:[{id,app,icon,image,title,body,time,actions,live}]}`.

- [ ] **Step 1: Escribir las pruebas que fallan**

```rust
#[test]
fn unread_counts_only_when_nobody_is_reading() {
    let mut store = Store::new();
    store.notify(incoming("primero"));
    assert_eq!(store.unread, 1);
    store.snapshot(5_000);
    assert_eq!(store.unread, 0);
    store.notify(incoming("segundo"));
    assert_eq!(store.unread, 0);
    store.snapshot(0);
    store.notify(incoming("tercero"));
    assert_eq!(store.unread, 1);
}

#[test]
fn replacing_does_not_increase_unread() {
    let mut store = Store::new();
    let mut input = incoming("uno");
    let id = store.notify(input.clone()).id;
    store.snapshot(0);
    input.replaces_id = id;
    store.notify(input);
    assert_eq!(store.unread, 0);
}

#[test]
fn toggling_dnd_flips_and_persists() {
    let dir = temp_dir("dnd");
    let mut store = Store::load(dir.clone());
    assert!(store.toggle_dnd());
    store.save().unwrap();
    assert!(Store::load(dir).dnd);
}

#[test]
fn snapshot_carries_live_actions_and_flags() {
    let mut store = Store::new();
    let mut input = incoming("con acción");
    input.actions = vec![Action { identifier: "abrir".into(), text: "Abrir".into() }];
    let id = store.notify(input).id;
    let value: Value = serde_json::from_str(&store.snapshot(3_000)).unwrap();
    let entry = &value["entries"][0];
    assert_eq!(entry["id"], id);
    assert_eq!(entry["live"], true);
    assert_eq!(entry["actions"][0]["identifier"], "abrir");
}
```

- [ ] **Step 2: Ejecutar y ver el fallo**

Run: `cargo test --lib unread`
Expected: FAIL porque `watching`/`snapshot` no existen.

- [ ] **Step 3: Implementar el arriendo de lectura**

`watching_until: Option<Instant>`. `snapshot(lease_ms)`: con `lease_ms > 0` fija `watching_until = now + lease` y pone `unread = 0`; con 0 lo limpia. `notify` incrementa `unread` (tope 100) solo si no está reemplazando y `!watching()`. `toggle_dnd` invierte y devuelve el nuevo valor. Serializa el snapshot con serde.

- [ ] **Step 4: Verificar**

Run: `cargo fmt --check && cargo test --lib`
Expected: 16 pruebas pasan.

- [ ] **Step 5: Checkpoint**

Run: `sha256sum src/model.rs | tee -a /tmp/opencode/cristos-notifyd.work/checkpoints.sha256`

---

### Task 4: Adaptador D-Bus y binario residente

**Files:**
- Create: `~/.config/cristos-notifyd/src/dbus.rs`
- Create: `~/.config/cristos-notifyd/src/main.rs`
- Modify: `~/.config/cristos-notifyd/src/lib.rs`
- Test: módulo de pruebas de `src/dbus.rs`

**Interfaces:**
- Consumes: `Store`, `Incoming`, `Action`.
- Produces: `dbus::xml() -> &'static str`; `dbus::Hints { image_path: Option<String>, desktop_entry: Option<String>, transient: bool, urgency: u8 }`; `dbus::parse_hints(&Variant) -> Hints`; `dbus::parse_actions(&Variant) -> Vec<Action>`; `dbus::clean_text(&str, usize) -> String`; `dbus::timeout_ms(raw: i32) -> u64`.

- [ ] **Step 1: Escribir las pruebas que fallan**

```rust
#[test]
fn missing_hints_use_safe_defaults() {
    let hints = glib::Variant::from(("x", 1u32));
    let parsed = dbus::parse_hints(&hints);
    assert_eq!(parsed.image_path, None);
    assert!(!parsed.transient);
    assert_eq!(parsed.urgency, 1);
}

#[test]
fn image_path_and_transient_are_read() {
    let mut dict = glib::VariantDict::new(None);
    dict.insert("image-path", "/tmp/foto.png");
    dict.insert("transient", true);
    dict.insert("urgency", 2u8);
    let parsed = dbus::parse_hints(&dict.end());
    assert_eq!(parsed.image_path.as_deref(), Some("/tmp/foto.png"));
    assert!(parsed.transient);
    assert_eq!(parsed.urgency, 2);
}

#[test]
fn ignores_malformed_action_pairs() {
    let variant = glib::Variant::from(&["abrir", "Abrir", "suelta"][..]);
    assert_eq!(
        dbus::parse_actions(&variant),
        vec![Action { identifier: "abrir".into(), text: "Abrir".into() }]
    );
}

#[test]
fn truncates_long_text() {
    assert_eq!(dbus::clean_text(&"á".repeat(5_000), 4_000).chars().count(), 4_000);
}

#[test]
fn maps_expire_timeouts_like_quickshell() {
    assert_eq!(dbus::timeout_ms(-1), 5_000);
    assert_eq!(dbus::timeout_ms(0), 0);
    assert_eq!(dbus::timeout_ms(4_500), 4_500);
}
```

- [ ] **Step 2: Ejecutar y ver el fallo**

Run: `cargo test --lib dbus`
Expected: FAIL porque el módulo `dbus` no existe.

- [ ] **Step 3: Implementar adaptador y binario**

`dbus::xml()` declara las interfaces estándar y privada del diseño. `parse_hints` acepta `a{sv}`; si el variant no es diccionario devuelve defaults (`urgency=1`). `parse_actions` recorre pares y descarta identificadores vacíos y pares incompletos. `clean_text` recorta por caracteres y elimina caracteres de control. `timeout_ms` mapea negativo a 5 000, cero a 0 y positivo tal cual.

`main.rs`: obtiene el bus de sesión, registra `/org/freedesktop/Notifications` y `/org/cristos/Notifications`, carga `Store::load` desde `CRISTOS_STATE_DIR` o `glib::user_state_dir()/cristos-notifications`, pide el nombre con flags 4 y falla si la respuesta no es 1. Cada método muta el store, guarda y emite señales (`NotificationClosed` en close/dismiss/clear/caducidad; `ActionInvoked` y cierre razón 2 al ejecutar una acción). `Notify` compone `Incoming` con la hora local `%H:%M`, llama `store.notify` y emite cierres de `evicted`. Sin burbuja todavía.

- [ ] **Step 4: Verificar**

Run: `cargo fmt --check && cargo test --lib && cargo build --release`
Expected: 21 pruebas pasan y el binario `target/release/cristos-notifyd` existe.

- [ ] **Step 5: Checkpoint**

Run: `sha256sum src/dbus.rs src/main.rs | tee -a /tmp/opencode/cristos-notifyd.work/checkpoints.sha256`

---

### Task 5: Integración D-Bus aislada

**Files:**
- Create: `~/.config/cristos-notifyd/scripts/verify-dbus.sh`
- Test: ejecución del propio guion

**Interfaces:**
- Consumes: binario de tarea 4; `GetCapabilities`, `GetServerInformation`, `Notify`, `CloseNotification`, `Snapshot`, `Action`, `Dismiss`, `Clear`.
- Produces: evidencia de integración; no código nuevo.

- [ ] **Step 1: Escribir el guion de verificación**

Debe crear un bus privado con `bus.conf` bajo `/tmp/opencode/cristos-notifyd.*`, un `CRISTOS_STATE_DIR` temporal, arrancar el binario, esperar `GetServerInformation` (30 × 0,1 s) y comprobar:

1. `GetServerInformation` contiene `CristOS` y el PID dueño del nombre es el del binario.
2. `notify-send --print-id` devuelve un id > 0; `Snapshot` incluye título y cuerpo; existe `state.json`.
3. `notify-send -A "next:Siguiente"` permite ejecutar `gdbus call ... Action <id> next`; `gdbus monitor` captura `ActionInvoked`; la entrada queda `live:false`.
4. `CloseNotification` sobre otro aviso emite `NotificationClosed` con razón 3 y deja la entrada en el historial con `live:false`.
5. `Clear` vacía el historial y emite cierres de los vivos.
6. Reiniciar el binario conserva las entradas persistidas (sin `live`) y el `status.json` mantiene `count`.
7. `ToggleDnd` cambia `status.json` a `dnd:true`.

Cada comprobación con `python3 -c` sobre la salida de `gdbus` (formato GVariant) y `jq` para los JSON.

- [ ] **Step 2: Ejecutarlo y ver el fallo**

Run: `bash scripts/verify-dbus.sh`
Expected: FAIL en la primera comprobación mientras falte algún método o la persistencia.

- [ ] **Step 3: Corregir el binario hasta que pase**

Sin tocar la sesión real: el guion solo exporta `DBUS_SESSION_BUS_ADDRESS` al bus privado.

- [ ] **Step 4: Verificar**

Run: `bash scripts/verify-dbus.sh`
Expected: imprime `OK: D-Bus aislado` y termina con código 0; `busctl --user status org.freedesktop.Notifications` sigue mostrando Quickshell.

- [ ] **Step 5: Checkpoint**

Run: `sha256sum scripts/verify-dbus.sh | tee -a /tmp/opencode/cristos-notifyd.work/checkpoints.sha256`

---

### Task 6: Burbuja GTK y conexión con el servicio

**Files:**
- Create: `~/.config/cristos-notifyd/src/theme.rs`
- Create: `~/.config/cristos-notifyd/src/style.css`
- Create: `~/.config/cristos-notifyd/src/toast.rs`
- Modify: `~/.config/cristos-notifyd/src/lib.rs`, `src/main.rs`
- Test: módulo `#[cfg(test)]` de `src/toast.rs` y `scripts/verify-toast.sh`

**Interfaces:**
- Consumes: `Entry`, `Action`, `Store`; paleta `~/.config/quickshell/cristos-cc/colors.json`.
- Produces: `theme::install(&gtk::Window, &Path)`; `Toast::new(palette, on_action: Rc<dyn Fn(u32, &str)>, on_close: Rc<dyn Fn(u32)>) -> Result<Toast, glib::Error>`; `Toast::show(&self, entry: &Entry, timeout_ms: u64)`; `Toast::hide(&self)`; `toast::expiry_delay(ms: u64) -> Option<Duration>`; `toast::visible_actions(entry: &Entry) -> Vec<&Action>`; `toast::build_card(entry: &Entry, on_action: Rc<dyn Fn(u32, &str)>, on_close: Rc<dyn Fn(u32)>, theme: &gtk::IconTheme) -> gtk::Box`.

- [ ] **Step 1: Escribir las pruebas que fallan**

```rust
#[gtk::test]
fn card_keeps_titles_as_plain_text() {
    let entry = entry("<b>Aviso</b>");
    let card = toast::build_card(
        &entry,
        Rc::new(|_, _| {}),
        Rc::new(|_| {}),
        &gtk::IconTheme::new(),
    );
    let label = find_label(&card, "title").unwrap();
    assert_eq!(label.text(), "<b>Aviso</b>");
    assert!(!label.uses_markup());
}

#[test]
fn card_shows_at_most_two_non_default_actions() {
    let mut entry = entry("con acciones");
    entry.actions = vec![
        action("default", "Abrir"),
        action("uno", "Uno"),
        action("dos", "Dos"),
        action("tres", "Tres"),
    ];
    let shown: Vec<_> = toast::visible_actions(&entry).iter().map(|a| a.identifier.as_str()).collect();
    assert_eq!(shown, vec!["uno", "dos"]);
}

#[test]
fn expiry_delay_is_none_for_persistent_notifications() {
    assert_eq!(toast::expiry_delay(0), None);
    assert_eq!(toast::expiry_delay(4_500), Some(Duration::from_millis(4_500)));
}
```

`build_card`, `find_label` y los constructores de prueba viven en el módulo de pruebas o como helpers `pub(crate)`.

- [ ] **Step 2: Ejecutar y ver el fallo**

Run: `cargo test --lib toast`
Expected: FAIL porque `toast` no existe.

- [ ] **Step 3: Implementar la burbuja**

Copia `theme.rs` del panel y cambia la firma a `&gtk::Window`; copia los valores de `.notification-card`, `.accent`, `.muted`, `.strong`, `.notification-body`, `.notification-dismiss` y `.notification-action` a `style.css` con el prefijo `.cristos-toast`. Ventana layer `overlay`, namespace `cristos-toasts`, ancho 390, anclada arriba-derecha con margen 52/12, sin teclado. Cabecera con icono (archivo local o icono de tema, respaldo `dialog-information-symbolic`), app, hora y ✕; título, cuerpo y hasta dos acciones. Clic en cuerpo: acción `default` si existe, si no cierra. Temporizador con `expiry_delay`; al entrar el ratón se quita y al salir se reanuda con el tiempo restante. Una burbuja a la vez.

`main.rs`: por cada `Accepted` (incluidos los transitorios) que no esté suprimido (`dnd` o `watching`), llama `Toast::show` con el timeout mapeado por `dbus::timeout_ms`; las acciones ejecutan `Store::action`, emiten `ActionInvoked`, cierran razón 2 y guardan; ✕ cierra razón 2. `CRISTOS_HEADLESS=1` omite GTK para las pruebas D-Bus.

- [ ] **Step 4: Verificar**

Run: `cargo fmt --check && cargo test --lib && cargo build --release`
Expected: 24 pruebas pasan.

- [ ] **Step 5: Prueba visual aislada**

`scripts/verify-toast.sh` arranca bus privado + binario con UI y estado temporal, envía un aviso y comprueba: capa `cristos-toasts` de 390 px, captura tras 0,5 s con píxel central oscuro, cierre por `CloseNotification` elimina la capa, `expire_timeout=800` desaparece solo, `expire_timeout=0` sigue visible tras 1,5 s, y con DND activo no aparece capa pero `Snapshot` lista la entrada.

Run: `bash scripts/verify-toast.sh`
Expected: `OK: burbuja aislada`; Quickshell sigue siendo el dueño real.

- [ ] **Step 6: Checkpoint**

Run: `sha256sum src/theme.rs src/style.css src/toast.rs src/main.rs | tee -a /tmp/opencode/cristos-notifyd.work/checkpoints.sha256`

---

### Task 7: Panel conectado por D-Bus y `--tab`

**Files:**
- Create: `~/.config/cristos-cc-rust/src/service.rs`
- Modify: `~/.config/cristos-cc-rust/src/notifications.rs`
- Modify: `~/.config/cristos-cc-rust/src/main.rs`
- Modify: `~/.config/cristos-cc-rust/src/panel.css`
- Test: módulos de `service.rs`, `notifications.rs`, `main.rs`; `scripts/verify-panel.sh` staged en `/tmp/opencode/cristos-notifyd.work/`

**Interfaces:**
- Consumes: `Snapshot(lease_ms)`, `ToggleDnd`, `Clear`, `Dismiss(id)`, `Action(id, identifier)` del servicio.
- Produces: `Client::new() -> Result<Client, String>`; `Client::{snapshot(lease_ms), toggle_dnd, clear, dismiss(id), action(id, identifier)}` asíncronos; `Snapshot { dnd, entries }`, `Entry { …, live }`, `Action { identifier, text }`; `main::parse_tab(&[String]) -> Option<&'static str>`.

- [ ] **Step 1: Escribir las pruebas que fallan**

```rust
#[test]
fn snapshot_parses_the_service_payload() {
    let json = r#"{"dnd":true,"entries":[{"id":4,"app":"A","icon":"","image":"","title":"T","body":"B","time":"20:24","actions":[{"identifier":"abrir","text":"Abrir"}],"live":true}]}"#;
    let snapshot: Snapshot = serde_json::from_str(json).unwrap();
    assert!(snapshot.dnd);
    assert_eq!(snapshot.entries[0].id, 4);
    assert!(snapshot.entries[0].live);
}

#[test]
fn actions_are_hidden_for_closed_entries() {
    let mut entry = entry_with_action();
    entry.live = false;
    assert!(notifications::visible_actions(&entry).is_empty());
}

#[gtk::test]
fn snapshot_failure_offers_retry() {
    let window = gtk::ApplicationWindow::builder().build();
    let view = NotificationsPage::new(&window);
    view.0.apply(Err("sin servicio".into()));
    assert!(view.0.fallback.is_visible());
    assert_eq!(view.0.fallback.label().as_deref(), Some("Reintentar"));
    view.0.apply(Ok(Snapshot { dnd: false, entries: vec![] }));
    assert!(!view.0.fallback.is_visible());
}

#[test]
fn parse_tab_accepts_known_tabs_only() {
    assert_eq!(parse_tab(&["--tab".into(), "notifications".into()]), Some("notifications"));
    assert_eq!(parse_tab(&["--tab=audio".into()]), Some("audio"));
    assert_eq!(parse_tab(&["--tab".into(), "otra".into()]), None);
    assert_eq!(parse_tab(&[]), None);
}
```

- [ ] **Step 2: Ejecutar y ver el fallo**

Run: `cargo test --locked --release`
Expected: FAIL por `service`/`visible_actions`/`parse_tab` inexistentes.

- [ ] **Step 3: Implementar el cliente y la pestaña**

`service.rs` usa `gio::bus_get_sync` y `call_future` con destino `org.cristos.Notifications`, ruta `/org/cristos/Notifications`, timeout 2 000 ms; `snapshot` extrae la cadena `(s,)` y deserializa. En `notifications.rs`: `NotificationsPage` guarda el `Client`; `refresh()` llama `snapshot(3_000)` y conserva el bucle `busy/pending`; elimina `rustViewSnapshot`/`rustEndView`; el botón de respaldo pasa a «Reintentar» y reintenta; añade píldora «No molestar» en la cabecera conectada a `toggle_dnd`; las acciones solo se dibujan si `entry.live`. `panel.css` estiliza `.notification-dnd` y su estado activo con las variables existentes.

`main.rs`: `gtk::Application` con `ApplicationFlags::HANDLES_COMMAND_LINE`; `parse_tab` acepta `--tab X` y `--tab=X`; el `Stack` se guarda en un `thread_local` débil al construir el panel; si ya hay ventana y llega `--tab`, se cambia de pestaña y se presenta en vez de cerrar; sin `--tab` se mantiene el comportamiento de alternar.

- [ ] **Step 4: Verificar**

Run: `cargo fmt --check && cargo test --locked --release && cargo build --locked --release`
Expected: 9 pruebas pasan (la de respaldo existente se renombra y amplía; 3 nuevas).

- [ ] **Step 5: Prueba de panel aislada**

`verify-panel.sh`: bus privado + servicio headless + estado temporal + `notify-send`; lanzar el panel con `--tab notifications`; por AT-SPI encontrar el título y el botón de acción, capturar, comprobar que una segunda invocación con `--tab audio` cambia la pestaña activa y que al cerrar el panel el arriendo caduca (nueva notificación vuelve a ser visible para el servicio). Cerrar todo; el servidor real no cambia.

Run: `bash /tmp/opencode/cristos-notifyd.work/verify-panel.sh <panel-bin> <notifyd-bin>`
Expected: `OK: panel aislado`.

- [ ] **Step 6: Checkpoint**

Run: `sha256sum src/service.rs src/notifications.rs src/main.rs src/panel.css | tee -a /tmp/opencode/cristos-notifyd.work/checkpoints.sha256`

---

### Task 8: Waybar, envoltorio y respaldo

**Files:**
- Create: `~/.config/cristos-notifyd/scripts/notifications.sh`
- Create: `~/.config/cristos-notifyd/scripts/cristos-notifications-service.sh`
- Create: `~/.config/cristos-notifyd/scripts/verify-scripts.sh`
- Create: `~/.config/cristos-notifyd/scripts/verify-wrapper.sh`

**Interfaces:**
- Consumes: `status.json`, `ToggleDnd`, `Clear`, servicio y binario del panel.
- Produces: mismos subcomandos que el script actual (`status`, `toggle`, `clear`, `controls`, `notifications`, `show`, `json`, `waybar`); envoltorio que lanza `cristos-notifyd` con respaldo Mako.

- [ ] **Step 1: Escribir las pruebas que fallan**

`verify-scripts.sh`:

- Sin `status.json`: `waybar` devuelve `{"text":"󰂚","tooltip":"0 notificaciones · clic para ver","class":"idle"}`; `status` → `off`; `json` → `{"dnd":false,"count":0,"unread":0}`.
- Con `status.json` `{dnd:true,count:3,unread:2}`: icono `󰂛`, clase `dnd`, tooltip con 3.
- Con servicio headless en bus privado y `XDG_STATE_HOME` temporal: `toggle` deja `dnd=true`; `clear` deja `count=0`.
- `CRISTOS_NOTIFICATIONS_DRY_RUN=1 controls` imprime `controls`; `notifications` imprime `notifications`.
- `shellcheck` sin avisos en ambos guiones.

`verify-wrapper.sh`:

- Con un dueño ocupando `org.freedesktop.Notifications`: el envoltorio sale con código 1 y el PID dueño no cambia (`wrapper_refuses_occupied_name`).
- Con el nombre libre: arranca con `CRISTOS_HEADLESS=1`, el dueño pasa a ser `cristos-notifyd`; al enviar TERM al envoltorio, el nombre queda libre y no se lanza Mako.

- [ ] **Step 2: Ejecutar y ver el fallo**

Run: `bash scripts/verify-scripts.sh && bash scripts/verify-wrapper.sh`
Expected: FAIL porque los guiones staged aún no existen.

- [ ] **Step 3: Implementar los guiones**

`notifications.sh` lee `status.json` con `jq`, usa `gdbus call --session --dest org.cristos.Notifications --object-path /org/cristos/Notifications --method org.cristos.Notifications.<Método>`, y lanza el panel con `setsid --fork "$HOME/.local/bin/cristos-cc-rust" --tab <tab>`; el modo `DRY_RUN` solo imprime la pestaña. El envoltorio conserva la estructura actual: comprueba dueño, se niega si no es Mako o no hay nombre libre, lanza `cristos-notifyd`, espera a que sea dueño y, si muere, lanza Mako fuera del cgroup. Sin sincronización de DND por IPC de Quickshell.

- [ ] **Step 4: Verificar**

Run: `bash scripts/verify-scripts.sh && bash scripts/verify-wrapper.sh`
Expected: ambos imprimen `OK`; el dueño real de la sesión sigue siendo Quickshell.

- [ ] **Step 5: Checkpoint**

Run: `sha256sum scripts/notifications.sh scripts/cristos-notifications-service.sh | tee -a /tmp/opencode/cristos-notifyd.work/checkpoints.sha256`

---

### Task 9: Activación en la sesión y vuelta atrás

**Files:**
- Create: `/tmp/opencode/cristos-notifyd.work/activate.sh`
- Create: `/tmp/opencode/cristos-notifyd.work/rollback.sh`
- Modify (live): `~/.local/bin/cristos-notifyd`, `~/.local/bin/cristos-cc-rust`
- Modify (live): `~/.config/hypr/scripts/notifications.sh`, `~/.config/hypr/scripts/cristos-notifications-service.sh`
- Modify (live): `~/.config/cristos-cc-rust/src/{service.rs,notifications.rs,main.rs,panel.css}`
- Backups: `/tmp/opencode/cristos-notifyd.work/backup/`

**Interfaces:**
- Consumes: todo lo anterior; `cristos-notifications.service` existente.
- Produces: sesión usando `cristos-notifyd`; rollback probado.

- [ ] **Step 1: Preparar copias y hashes**

Copiar a `backup/`: binarios actuales, los cuatro archivos del panel, los dos guiones de Hypr y la unidad. Guardar `baseline.sha256` de las versiones live.

- [ ] **Step 2: Compilar y verificar fuera de línea**

Run: `cargo fmt --check && cargo test --locked --release && cargo build --locked --release` en ambos proyectos; `shellcheck` en los guiones; `sha256sum --check baseline.sha256`.
Expected: todo en verde y los archivos live aún intactos.

- [ ] **Step 3: Instalar y relevar**

Con `trap rollback EXIT`: instalar binarios y archivos por temporal + `mv`; `systemctl --user stop cristos-notifications.service`; confirmar que el nombre queda libre; `systemctl --user start cristos-notifications.service`; esperar hasta 50 × 0,1 s a que el PID dueño sea el del binario nuevo; verificar `Comm=cristos-notifyd`.

- [ ] **Step 4: Verificación en vivo**

1. `notify-send -a CristOS "Prueba de relevo" "El servicio nuevo está activo"` → burbuja visible; captura.
2. `cristos-cc-rust --tab notifications` → la pestaña muestra el aviso; captura; cerrar.
3. `notifications.sh waybar` → JSON con `count>=1`; `notifications.sh toggle` → `dnd=true` y el icono de Waybar cambia; volver a alternar.
4. `systemctl --user restart cristos-notifications.service` → el historial persiste (`Snapshot` mantiene el aviso).
5. `notify-send -A "next:Siguiente"` + `gdbus call Action` + `gdbus monitor` → `ActionInvoked` y cierre.
6. Confirmar que `Super+Shift+I` abre Controles y que `control-center.sh` abre Controles.

- [ ] **Step 5: Ensayo de vuelta atrás y reactivación**

Ejecutar `rollback.sh`: detener el servicio nuevo, restaurar archivos y binarios, arrancar Quickshell y verificar dueño + aviso de prueba. Después volver a ejecutar `activate.sh` y repetir la comprobación mínima (dueño nuevo + aviso). Terminar con el servicio nuevo activo.

- [ ] **Step 6: Checkpoint final**

Run: `sha256sum ~/.local/bin/cristos-notifyd ~/.config/cristos-cc-rust/src/{service.rs,notifications.rs,main.rs} ~/.config/hypr/scripts/{notifications.sh,cristos-notifications-service.sh} | tee -a /tmp/opencode/cristos-notifyd.work/checkpoints.sha256`
Expected: hashes finales registrados; `busctl --user status org.freedesktop.Notifications` muestra `Comm=cristos-notifyd`.
