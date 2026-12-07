# Iconos de notificaciones: plan de implementación

> **Para quien ejecuta:** usar `superpowers:executing-plans` (ejecución
> nativa) tarea por tarea. Los pasos van con casillas.

**Objetivo:** burbuja e historial muestran el icono real de la app, a 24 px.

**Arquitectura:** un módulo `icon`/`artwork` por crate resuelve archivo
local, nombre del tema, id de escritorio y respaldo. La resolución ocurre
al dibujar; no se migran datos.

**Stack:** Rust 2024, gtk4 0.11, glib `KeyFile`, serde.

**Spec:** `docs/superpowers/specs/2026-12-06-iconos-notificaciones-design.md`

## Restricciones globales

- Sin dependencias nuevas; `Cargo.lock` no cambia.
- Nada de `image-data` ni iconos de acciones.
- Mantener el español en UI, comentarios y mensajes.
- Los crates siguen siendo binarios independientes: el panel duplica el
  resolvedor, no depende del demonio.
- Icono visible: 24 px; sin icono: no se crea widget.
- Respaldo genérico: `application-x-executable-symbolic` solo si había
  datos de icono sin resolver.

## Revisión

- `app_icon` vacío + `desktop-entry` (Vesktop) → icono del `.desktop`.
- Nombre ausente del tema pero id válido de escritorio → icono del `.desktop`.
- Aviso sin ningún hint → sin icono, no engranaje.
- `image-path` con `file://` o ruta absoluta → archivo.
- Tema sin el icono genérico o entorno sin tema → sin pánico, texto alineado.

---

### Tarea 1: Búsqueda de icono en archivos .desktop (demonio)

**Archivos:**
- Crear: `~/.config/cristos-notifyd/src/icon.rs`
- Modificar: `~/.config/cristos-notifyd/src/lib.rs` (añadir `pub mod icon;`)

**Interfaces:**
- Produce: `pub fn desktop_icon_in(app_dirs: &[PathBuf], desktop_id: &str) -> Option<String>`
- Produce: `pub fn desktop_icon(desktop_id: &str) -> Option<String>`

- [ ] **Paso 1: escribir las pruebas que fallan**

En `icon.rs`, módulo `tests`:

```rust
#[test]
fn desktop_icon_in_reads_icon_key_from_first_match() {
    let root = temp_dir("desktop-uno");
    let apps = root.join("applications");
    fs::create_dir_all(&apps).unwrap();
    fs::write(
        apps.join("foo.desktop"),
        "[Desktop Entry]\nName=Foo\nIcon=foo-real\n",
    )
    .unwrap();
    assert_eq!(
        desktop_icon_in(&[apps.clone()], "foo").as_deref(),
        Some("foo-real")
    );
    assert_eq!(
        desktop_icon_in(&[apps], "foo.desktop").as_deref(),
        Some("foo-real")
    );
    assert_eq!(desktop_icon_in(&[], "foo"), None);
    assert_eq!(
        desktop_icon_in(&[root.join("applications")], "no-existe"),
        None
    );
}
```

(El helper `temp_dir(nombre)` sigue el patrón de `model.rs` y borra el
directorio antes de crearlo.)

- [ ] **Paso 2: ejecutar y ver el fallo**

Run: `cd ~/.config/cristos-notifyd && cargo test --locked --offline --release icon:: -- --nocapture`
Expected: FAIL, `desktop_icon_in` no existe.

- [ ] **Paso 3: implementar**

`desktop_icon_in` recorre `app_dirs`, prueba `<dir>/<id>.desktop` (con el
sufijo quitado) y devuelve el primer `Icon=` no vacío. La lectura usa:

```rust
let key = glib::KeyFile::new();
key.load_from_file(path, glib::KeyFileFlags::NONE).ok()?;
let icon = key.string("Desktop Entry", "Icon").ok()?;
let icon = icon.trim();
(!icon.is_empty()).then(|| icon.to_owned())
```

`desktop_icon(id)` acepta primero una ruta existente terminada en
`.desktop` (absoluta o con `/`) y, si no, construye los directorios:
`$XDG_DATA_HOME` o `~/.local/share`, más cada `$XDG_DATA_DIRS`
(por defecto `/usr/local/share` y `/usr/share`), añadiendo
`applications` a cada raíz.

- [ ] **Paso 4: ejecutar y ver pasar**

Run: `cd ~/.config/cristos-notifyd && cargo test --locked --offline --release icon::`
Expected: PASS.

- [ ] **Paso 5: commit**

```bash
cd ~/Projects/Hypr-CristOS && ./sync.sh && git add -A
git commit -m "feat(notificaciones): resolver iconos desde entradas .desktop"
```

---

### Tarea 2: Resolvedor de iconos (demonio)

**Archivos:**
- Modificar: `~/.config/cristos-notifyd/src/icon.rs`

**Interfaces:**
- Consume: `desktop_icon` de la tarea 1.
- Produce: `pub enum Artwork { File(PathBuf), Icon(String) }`
- Produce: `pub fn resolve(image: &str, icon: &str, desktop_entry: &str, theme: &gtk::IconTheme) -> Option<Artwork>`
- Produce: `fn resolve_with(image: &str, icon: &str, desktop_entry: &str, theme: &gtk::IconTheme, lookup: impl Fn(&str) -> Option<String>) -> Option<Artwork>`

- [ ] **Paso 1: escribir las pruebas que fallan**

Con `#[gtk::test]` y `gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap())`:

```rust
#[gtk::test]
fn resolve_prefers_file_then_image_then_icon() {
    let theme = test_theme();
    let file = temp_file("icono.png");
    assert_eq!(resolve(&file.to_string_lossy(), "", "", &theme), Some(Artwork::File(file.clone())));
    assert_eq!(resolve(&format!("file://{}", file.display()), "", "", &theme), Some(Artwork::File(file)));
    assert_eq!(resolve("application-x-executable-symbolic", "otro", "", &theme),
        Some(Artwork::Icon("application-x-executable-symbolic".into())));
}

#[gtk::test]
fn resolve_uses_desktop_entry_as_fallback() {
    let theme = test_theme();
    let lookup = |id: &str| (id == "vesktop").then(|| "application-x-executable-symbolic".to_owned());
    assert_eq!(resolve_with("", "vesktop", "", &theme, lookup),
        Some(Artwork::Icon("application-x-executable-symbolic".into())));
    assert_eq!(resolve_with("", "", "vesktop", &theme, lookup),
        Some(Artwork::Icon("application-x-executable-symbolic".into())));
}

#[gtk::test]
fn resolve_hides_icon_only_when_there_were_no_hints() {
    let theme = test_theme();
    assert_eq!(resolve("", "", "", &theme), None);
    assert_eq!(resolve("https://example.invalid/x.png", "", "", &theme),
        Some(Artwork::Icon("application-x-executable-symbolic".into())));
}
```

- [ ] **Paso 2: ejecutar y ver el fallo**

Run: `cd ~/.config/cristos-notifyd && cargo test --locked --offline --release icon::`
Expected: FAIL, `resolve`/`resolve_with`/`Artwork` no existen.

- [ ] **Paso 3: implementar**

Orden exacto: archivo `image`; archivo `icon`; `image` en el tema; `icon`
sin `.desktop` en el tema; `icon` por `lookup`; `desktop_entry` por
`lookup`; si alguno venía informado, `Artwork::Icon(GENERIC.into())`; si
no, `None`. Para cada valor devuelto por `lookup`, decidir archivo si es
ruta absoluta existente o nombre si el tema lo tiene; si no, seguir.

`local_file` se mueve desde `toast.rs` a este módulo reutilizando
`gio::File::for_uri` y `path.is_absolute() && path.is_file()`.

- [ ] **Paso 4: ejecutar y ver pasar**

Run: `cd ~/.config/cristos-notifyd && cargo test --locked --offline --release icon::`
Expected: PASS.

- [ ] **Paso 5: commit**

```bash
cd ~/Projects/Hypr-CristOS && ./sync.sh && git add -A
git commit -m "feat(notificaciones): resolver archivo, tema y escritorio en cascada"
```

---

### Tarea 3: Conectar el demonio y la burbuja

**Archivos:**
- Modificar: `~/.config/cristos-notifyd/src/model.rs` (`Entry`, `Incoming`)
- Modificar: `~/.config/cristos-notifyd/src/main.rs` (`notify`)
- Modificar: `~/.config/cristos-notifyd/src/toast.rs` (`icon_for`, `build_card`, tests)
- Modificar: `~/.config/cristos-notifyd/src/style.css` (`.app-icon`)

**Interfaces:**
- Consume: `icon::resolve`.
- Produce: campos `pub desktop_entry: String` en `Entry`/`Incoming`, con
  `#[serde(default)]` en `Entry`.

- [ ] **Paso 1: escribir las pruebas que fallan**

En `model.rs`, ampliar el round-trip:

```rust
assert_eq!(loaded.entries()[0].desktop_entry, "");
```

y un aviso que lo lleve:

```rust
let mut input = incoming("con escritorio");
input.desktop_entry = "vesktop".into();
store.notify(input);
store.save().unwrap();
assert_eq!(Store::load(dir).entries()[0].desktop_entry, "vesktop");
```

En `toast.rs`:

```rust
#[gtk::test]
fn card_omits_the_image_when_the_notice_has_no_icon() {
    let card = build_card(&entry("sin icono"), Rc::new(|_, _| {}), Rc::new(|_| {}), &test_theme());
    assert!(find_image(&card).is_none());
}

#[gtk::test]
fn card_draws_the_resolved_icon_at_twenty_four_pixels() {
    let mut con_icono = entry("con icono");
    con_icono.icon = "application-x-executable-symbolic".into();
    let card = build_card(&con_icono, Rc::new(|_, _| {}), Rc::new(|_| {}), &test_theme());
    let image = find_image(&card).expect("icono");
    assert_eq!(image.pixel_size(), 24);
}
```

`find_image` recorre el árbol como `find_label` (buscando un
`gtk::Image`), y `test_theme` devuelve
`gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap())`.

- [ ] **Paso 2: ejecutar y ver el fallo**

Run: `cd ~/.config/cristos-notifyd && cargo test --locked --offline --release`
Expected: FAIL por el campo y las funciones nuevas.

- [ ] **Paso 3: implementar**

- `Entry`: añadir `#[serde(default)] pub desktop_entry: String`.
- `Incoming`: añadir `pub desktop_entry: String`.
- `Store::notify`: copiar el campo al `Entry`.
- `main.rs`: `desktop_entry` desde `hints`, y quitar el bloque que
  copiaba `desktop_entry` en `icon` cuando `icon` estaba vacío.
- `toast.rs`: `icon_for` devuelve `Option<gtk::Image>` usando
  `icon::resolve`; en `build_card`, si hay imagen, añadir clase y
  `set_pixel_size(24)`, si no, no añadirla al header.
- `style.css`: `.app-icon` queda sin `padding` ni `background`; conservar
  el tamaño que fija el código.

- [ ] **Paso 4: ejecutar y ver pasar**

Run: `cd ~/.config/cristos-notifyd && cargo test --locked --offline --release`
Expected: PASS (las 24 pruebas actuales más las nuevas).

- [ ] **Paso 5: commit**

```bash
cd ~/Projects/Hypr-CristOS && ./sync.sh && git add -A
git commit -m "feat(notificaciones): icono real a 24 px en la burbuja"
```

---

### Tarea 4: Historial del panel

**Archivos:**
- Crear: `~/.config/cristos-cc-rust/src/artwork.rs`
- Modificar: `~/.config/cristos-cc-rust/src/main.rs` (añadir `mod artwork;`)
- Modificar: `~/.config/cristos-cc-rust/src/service.rs` (`Entry`)
- Modificar: `~/.config/cristos-cc-rust/src/notifications.rs` (`card`, tests)

**Interfaces:**
- Produce: `pub enum Artwork { File(PathBuf), Icon(String) }`
- Produce: `pub fn resolve(image: &str, icon: &str, desktop_entry: &str, theme: &gtk::IconTheme) -> Option<Artwork>`

- [ ] **Paso 1: escribir las pruebas que fallan**

En `artwork.rs`, copiar las pruebas de la tarea 2 (misma semántica) más
una de integración en `notifications.rs`. El helper `test_theme()` vive
en el módulo de pruebas y devuelve
`gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap())`:

```rust
#[gtk::test]
fn card_uses_the_desktop_entry_for_legacy_entries() {
    let entry = Entry {
        icon: "vesktop".into(),
        ..Entry::default()
    };
    assert!(matches!(
        artwork::resolve(&entry.image, &entry.icon, &entry.desktop_entry, &test_theme()),
        Some(Artwork::Icon(ref n)) if !n.is_empty()
    ));
}
```

y deserialización en `service.rs`:

```rust
let entry: Entry = serde_json::from_str(r#"{"id":1,"icon":"vesktop","desktop_entry":"vesktop"}"#).unwrap();
assert_eq!(entry.desktop_entry, "vesktop");
```

- [ ] **Paso 2: ejecutar y ver el fallo**

Run: `cd ~/.config/cristos-cc-rust && cargo test --locked --offline --release`
Expected: FAIL.

- [ ] **Paso 3: implementar**

- Copiar `icon.rs` del demonio como `artwork.rs` (mismo contenido y
  pruebas; `pub enum Artwork` con `PartialEq`/`Debug`).
- `service::Entry`: `#[serde(default)] pub desktop_entry: String`.
- Actualizar el literal `entry_with_action()` de las pruebas con
  `desktop_entry: String::new()`.
- `notifications.rs`: borrar `local_file`/`artwork` locales y usar
  `crate::artwork::{resolve, Artwork}`; en `card`, si `resolve` da
  `None`, no añadir imagen al header; si da `Some`, fijar 24 px.
- `main.rs`: `mod artwork;`.

- [ ] **Paso 4: ejecutar y ver pasar**

Run: `cd ~/.config/cristos-cc-rust && cargo test --locked --offline --release`
Expected: PASS.

- [ ] **Paso 5: commit**

```bash
cd ~/Projects/Hypr-CristOS && ./sync.sh && git add -A
git commit -m "feat(panel): resolver el icono real también en el historial"
```

---

### Tarea 5: compilar, desplegar y verificar en vivo

**Archivos:**
- Binarios: `~/.local/bin/cristos-notifyd`, `~/.local/bin/cristos-cc-rust`
- Respaldo: `/tmp/opencode/cristos-iconos.work/backup/`

- [ ] **Paso 1: compilar y probar ambos crates**

```bash
cd ~/.config/cristos-notifyd && cargo build --locked --offline --release && cargo test --locked --offline --release
cd ~/.config/cristos-cc-rust && cargo build --locked --offline --release && cargo test --locked --offline --release
```

Expected: compilación limpia y todas las pruebas en verde.

- [ ] **Paso 2: respaldar binarios y estado**

```bash
work=/tmp/opencode/cristos-iconos.work
mkdir -p "$work/backup"
cp -a ~/.local/bin/cristos-notifyd ~/.local/bin/cristos-cc-rust "$work/backup/"
sha256sum ~/.local/bin/cristos-notifyd ~/.local/bin/cristos-cc-rust > "$work/baseline.sha256"
```

- [ ] **Paso 3: reiniciar el servicio de forma controlada**

Detener `cristos-notifications.service`, comprobar que
`org.freedesktop.Notifications` no tiene dueño ajeno, instalar el binario
de forma atómica (temporal + `cmp` + `mv -fT`), iniciar la unidad y
esperar a que el PID del nombre estándar y del privado coincidan con el
hijo. Si algo falla, restaurar desde `backup/` y reiniciar.

- [ ] **Paso 4: verificación visual**

```bash
notify-send -a Firefox -i firefox -t 6000 "Icono de Firefox" "Debe verse el zorro"
notify-send -a vesktop -h string:desktop-entry:vesktop -t 6000 "Icono de Vesktop" "Debe verse vesktop-bin"
notify-send -a CristOS -t 6000 "Sin icono" "No debe aparecer engranaje"
grim /tmp/opencode/cristos-iconos-firefox.png
```

Abrir el historial del panel y capturar. Revisar: Firefox y Vesktop con
su icono a 24 px, el tercero sin icono, sin recortes ni desalineación.
Para Vesktop, además, comprobar que el aviso real de Vesktop en el
historial ya persistido deja de mostrar el engranaje.

- [ ] **Paso 5: ensayo de vuelta atrás**

Restaurar los dos binarios del respaldo, reiniciar la unidad, comprobar
que el dueño vuelve a ser `cristos-notifyd`, y luego reinstalar la versión
nueva. Dejar constancia en `progress.md`.

- [ ] **Paso 6: commit final**

```bash
cd ~/Projects/Hypr-CristOS && ./sync.sh && git add -A
git commit -m "docs(notificaciones): diseño y verificación de iconos reales"
```
