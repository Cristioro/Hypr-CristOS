use crate::{Command, box_area, button, label, left, open_tab, open_with, report_error, run};
use gtk::{glib, prelude::*};
use serde::Deserialize;
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    mode: String,
    scheme: String,
    dnd: String,
    volume: String,
    caffeine: String,
    wall_name: String,
    bar_theme: String,
    bar_mode: String,
    cursor_theme: String,
    cursor_size: u32,
    clock_label: String,
    nightlight: String,
    transparency_waybar: u32,
    transparency_rofi: u32,
    network_state: String,
    hostname: String,
    kernel: String,
    bar_themes: Vec<String>,
}

impl State {
    fn volume_percent(&self) -> Option<u32> {
        let raw = self.volume.split_whitespace().next()?.parse::<f64>().ok()?;
        raw.is_finite().then(|| (raw * 100.0).round() as u32)
    }
}

type StateBinding = Box<dyn Fn(&State)>;
type Options = Vec<(String, String)>;

struct Page {
    core: PathBuf,
    window: glib::WeakRef<gtk::ApplicationWindow>,
    pages: gtk::Stack,
    status: gtk::Label,
    bindings: RefCell<Vec<StateBinding>>,
    reading: Cell<bool>,
    writing: Cell<bool>,
    revision: Cell<u64>,
    updating: Cell<bool>,
}

impl Page {
    fn command(&self, args: &[&str]) -> Command {
        let mut command = vec!["bash".into(), self.core.clone().into_os_string()];
        command.extend(crate::argv(args));
        command
    }

    fn update(self: &Rc<Self>, command: Option<Command>) {
        let writing = command.is_some();
        if writing {
            if self.writing.replace(true) {
                return;
            }
            self.revision.set(self.revision.get().wrapping_add(1));
            self.pages.set_sensitive(false);
        } else if self.writing.get() || self.reading.replace(true) {
            return;
        }

        let revision = self.revision.get();
        let page = self.clone();
        glib::spawn_future_local(async move {
            let failure = if let Some(command) = command {
                run(command).await.err()
            } else {
                None
            };
            if page.window.upgrade().is_none() {
                return;
            }
            let snapshot = run(page.command(&["json"])).await.and_then(|json| {
                serde_json::from_str::<State>(&json).map_err(|error| error.to_string())
            });
            if writing {
                page.writing.set(false);
                page.pages.set_sensitive(true);
            } else {
                page.reading.set(false);
            }
            // A read started before a write may have captured stale values.
            if revision != page.revision.get() {
                return;
            }
            match snapshot {
                Ok(snapshot) => {
                    page.updating.set(true);
                    for bind in &*page.bindings.borrow() {
                        bind(&snapshot);
                    }
                    page.updating.set(false);
                    page.status.set_visible(false);
                }
                Err(error) => report_error(
                    &page.status,
                    "No se pudo consultar el estado. Pulsa «Actualizar» para reintentar.",
                    &error,
                ),
            }
            if let Some(error) = failure {
                report_error(&page.status, "No se pudo aplicar el cambio.", &error);
            }
        });
    }

    fn bind(&self, binding: impl Fn(&State) + 'static) {
        self.bindings.borrow_mut().push(Box::new(binding));
    }

    fn action(self: &Rc<Self>, section: &gtk::Box, name: &str, args: &[&str]) {
        let row = action_button(name);
        self.connect_action(&row, self.command(args));
        section.append(&row);
    }

    fn connect_action(self: &Rc<Self>, button: &gtk::Button, command: Command) {
        let page = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            if let Some(page) = page.upgrade() {
                page.update(Some(command.clone()));
            }
        });
    }

    fn external(&self, section: &gtk::Box, name: &str, args: &[&str]) {
        let row = action_button(name);
        if let Some(window) = self.window.upgrade() {
            open_with(&row, &window, self.command(args), &self.status);
        }
        section.append(&row);
    }

    fn navigate(&self, section: &gtk::Box, name: &str, tab: &'static str) {
        let row = action_button(name);
        let window = self.window.clone();
        row.connect_clicked(move |_| {
            if let Some(app) = window.upgrade().and_then(|window| window.application()) {
                open_tab(&app, tab);
            }
        });
        section.append(&row);
    }

    fn confirm(self: &Rc<Self>, section: &gtk::Box, name: &str, question: &str, action: &str) {
        let stack = gtk::Stack::new();
        stack.set_vhomogeneous(false);
        let request = action_button(name);
        let prompt = box_area(gtk::Orientation::Horizontal, 8, "settings-confirm");
        let question = left(question, "strong");
        question.set_hexpand(true);
        prompt.append(&question);
        let cancel = button("Cancelar", "settings-button");
        let confirm = button("Confirmar", "settings-button");
        confirm.add_css_class("setting-danger");
        prompt.append(&cancel);
        prompt.append(&confirm);

        stack.add_named(&request, Some("action"));
        stack.add_named(&prompt, Some("confirm"));
        request.connect_clicked(glib::clone!(
            #[weak]
            stack,
            #[weak]
            cancel,
            move |_| {
                stack.set_visible_child_name("confirm");
                cancel.grab_focus();
            }
        ));
        for control in [&cancel, &confirm] {
            control.connect_clicked(glib::clone!(
                #[weak]
                stack,
                move |_| stack.set_visible_child_name("action")
            ));
        }
        self.connect_action(&confirm, self.command(&["session", action]));
        section.append(&stack);
    }

    fn readout(&self, section: &gtk::Box, name: &str, value: impl Fn(&State) -> String + 'static) {
        let display = right_readout();
        attach_row(section, name, &display);
        self.bind(move |state| display.set_text(&value(state)));
    }

    fn toggle(
        self: &Rc<Self>,
        section: &gtk::Box,
        name: &str,
        args: &[&str],
        active: impl Fn(&State) -> bool + 'static,
    ) {
        let toggle = gtk::Switch::new();
        toggle.set_sensitive(false);
        toggle.update_property(&[gtk::accessible::Property::Label(name)]);
        attach_row(section, name, &toggle);
        let page = Rc::downgrade(self);
        let command = self.command(args);
        toggle.connect_active_notify(move |_| {
            if let Some(page) = page.upgrade()
                && !page.updating.get()
            {
                page.update(Some(command.clone()));
            }
        });
        self.bind(move |state| {
            toggle.set_active(active(state));
            toggle.set_sensitive(true);
        });
    }

    fn choice(
        self: &Rc<Self>,
        section: &gtk::Box,
        name: &str,
        args: &[&str],
        values: impl Fn(&State) -> Options + 'static,
        current: impl Fn(&State) -> &str + 'static,
    ) {
        let model = gtk::StringList::new(&[]);
        let chooser = gtk::DropDown::new(Some(model.clone()), None::<gtk::Expression>);
        chooser.set_sensitive(false);
        chooser.update_property(&[gtk::accessible::Property::Label(name)]);
        chooser.add_css_class("settings-select");
        attach_row(section, name, &chooser);
        let options = Rc::new(RefCell::new(Options::new()));
        let command = self.command(args);
        let page = Rc::downgrade(self);
        chooser.connect_selected_notify({
            let options = options.clone();
            move |chooser| {
                if let Some(page) = page.upgrade()
                    && !page.updating.get()
                    && let Some((_, value)) = options.borrow().get(chooser.selected() as usize)
                {
                    let mut command = command.clone();
                    command.push(value.into());
                    page.update(Some(command));
                }
            }
        });
        self.bind(move |state| {
            let new_options = values(state);
            if *options.borrow() != new_options {
                let names: Vec<_> = new_options.iter().map(|(name, _)| name.as_str()).collect();
                model.splice(0, model.n_items(), &names);
                options.replace(new_options);
            }
            let options = options.borrow();
            chooser.set_selected(
                options
                    .iter()
                    .position(|(name, value)| name == current(state) || value == current(state))
                    .map_or(gtk::INVALID_LIST_POSITION, |index| index as u32),
            );
            chooser.set_sensitive(!options.is_empty());
        });
    }

    fn number(
        self: &Rc<Self>,
        section: &gtk::Box,
        name: &str,
        range: (u32, u32, u32),
        args: &[&str],
        current: impl Fn(&State) -> Option<u32> + 'static,
    ) {
        let (minimum, maximum, step) = range;
        let input = gtk::SpinButton::with_range(minimum.into(), maximum.into(), step.into());
        input.update_property(&[gtk::accessible::Property::Label(name)]);
        let apply = button("Aplicar", "settings-button");
        apply.update_property(&[gtk::accessible::Property::Label(&format!("Aplicar {name}"))]);
        let group = box_area(gtk::Orientation::Horizontal, 6, "");
        group.set_sensitive(false);
        group.append(&input);
        group.append(&apply);
        attach_row(section, name, &group);
        let command = self.command(args);
        let page = Rc::downgrade(self);
        apply.connect_clicked(glib::clone!(
            #[weak]
            input,
            move |_| {
                if let Some(page) = page.upgrade() {
                    input.update();
                    let mut command = command.clone();
                    command.push(input.value_as_int().to_string().into());
                    page.update(Some(command));
                }
            }
        ));
        let last = Cell::new(None);
        self.bind(move |state| {
            let value = current(state);
            if last.replace(value) != value
                && let Some(value) = value
            {
                input.set_value(value.into());
            }
            group.set_sensitive(value.is_some());
        });
    }
}

fn right_readout() -> gtk::Label {
    let value = label("—", "muted");
    value.set_ellipsize(gtk::pango::EllipsizeMode::End);
    value.set_max_width_chars(27);
    value
}

fn action_button(name: &str) -> gtk::Button {
    let row = crate::link("", name, "›", "settings-action");
    row.update_property(&[gtk::accessible::Property::Label(name)]);
    row
}

fn attach_row(section: &gtk::Box, name: &str, widget: &impl IsA<gtk::Widget>) {
    let row = box_area(gtk::Orientation::Horizontal, 12, "settings-row");
    let title = left(name, "");
    title.set_wrap(true);
    title.set_hexpand(true);
    row.append(&title);
    row.append(widget);
    section.append(&row);
}

fn section(page: &gtk::Box, title: &str) -> gtk::Box {
    let section = box_area(gtk::Orientation::Vertical, 3, "settings-card");
    section.append(&left(title, "settings-section-title"));
    page.append(&section);
    section
}

fn choices(values: &[(&str, &str)]) -> Options {
    values
        .iter()
        .map(|(name, value)| ((*name).into(), (*value).into()))
        .collect()
}

fn named_choices<'a>(values: impl IntoIterator<Item = &'a str>) -> Options {
    values
        .into_iter()
        .map(|value| (value.into(), value.into()))
        .collect()
}

fn appearance(page: &Rc<Page>, body: &gtk::Box) {
    let card = section(body, "Tu fondo");
    page.readout(&card, "Fondo actual", |state| state.wall_name.clone());
    page.external(&card, "Cambiar fondo de pantalla", &["wallpaper", "picker"]);

    let card = section(body, "Colores y estilo");
    page.choice(
        &card,
        "Modo",
        &["theme", "mode"],
        |_| choices(&[("Oscuro", "dark"), ("Claro", "light")]),
        |state| &state.mode,
    );
    page.choice(
        &card,
        "Esquema de color",
        &["theme", "scheme"],
        |_| {
            named_choices([
                "tonal-spot",
                "vibrant",
                "expressive",
                "fidelity",
                "content",
                "neutral",
                "monochrome",
                "rainbow",
                "fruit-salad",
                "smart",
            ])
        },
        |state| &state.scheme,
    );
    page.action(
        &card,
        "Regenerar tema desde el fondo",
        &["theme", "regenerate"],
    );

    let card = section(body, "Barra y reloj");
    page.choice(
        &card,
        "Tema de barra",
        &["bar", "theme"],
        |state| named_choices(state.bar_themes.iter().map(String::as_str)),
        |state| &state.bar_theme,
    );
    page.toggle(&card, "Barra modular (islas)", &["bar", "mode"], |state| {
        state.bar_mode == "modular"
    });
    page.choice(
        &card,
        "Formato del reloj",
        &["clock", "preset"],
        |_| {
            choices(&[
                ("24 h", "24h"),
                ("24 h con segundos", "24h-seg"),
                ("12 h", "12h"),
                ("12 h con segundos", "12h-seg"),
                ("fecha y hora", "fecha-hora"),
                ("solo fecha", "fecha"),
            ])
        },
        |state| &state.clock_label,
    );
    page.action(&card, "Reiniciar Waybar", &["bar", "reload"]);

    let card = section(body, "Puntero");
    page.readout(&card, "Tema de cursor", |state| state.cursor_theme.clone());
    page.external(&card, "Cambiar tema de cursor", &["cursor", "picker"]);
    page.number(
        &card,
        "Tamaño del cursor",
        (16, 48, 2),
        &["cursor", "size"],
        |state| Some(state.cursor_size),
    );

    let card = section(body, "Transparencia");
    page.number(
        &card,
        "Barra (%)",
        (0, 85, 5),
        &["transparency", "waybar"],
        |state| Some(state.transparency_waybar),
    );
    page.number(
        &card,
        "Rofi (%)",
        (0, 85, 5),
        &["transparency", "rofi"],
        |state| Some(state.transparency_rofi),
    );
    page.action(&card, "Recargar Hyprland", &["reload"]);
}

fn display(page: &Rc<Page>, body: &gtk::Box) {
    let card = section(body, "Brillo");
    page.action(&card, "Subir brillo 5%", &["display", "brightness-up"]);
    page.action(&card, "Bajar brillo 5%", &["display", "brightness-down"]);

    let card = section(body, "Pantalla");
    page.toggle(&card, "Luz nocturna", &["display", "nightlight"], |state| {
        state.nightlight == "on"
    });
    page.toggle(
        &card,
        "Cafeína (evitar suspensión)",
        &["display", "caffeine"],
        |state| state.caffeine == "Activada",
    );
    page.external(
        &card,
        "Resolución y escala (nwg-displays)",
        &["display", "displays"],
    );
    page.action(&card, "Recargar monitores", &["display", "reload"]);
}

fn network(page: &Rc<Page>, body: &gtk::Box) {
    let card = section(body, "Conexiones");
    page.readout(&card, "Estado de red", |state| state.network_state.clone());
    page.external(&card, "Wi-Fi", &["network", "wifi"]);
    page.external(&card, "Bluetooth", &["network", "bluetooth"]);
    page.external(&card, "Editor de conexiones", &["network", "editor"]);
}

fn audio(page: &Rc<Page>, body: &gtk::Box) {
    let card = section(body, "Salida");
    page.navigate(&card, "Cambiar dispositivo de salida", "audio");
    page.readout(&card, "Volumen actual", |state| {
        let Some(value) = state.volume_percent() else {
            return "No disponible".into();
        };
        let suffix = if state.volume.contains("MUTED") {
            " · silenciado"
        } else {
            ""
        };
        format!("{value}%{suffix}")
    });
    page.number(
        &card,
        "Volumen (%)",
        (0, 100, 1),
        &["audio", "set"],
        State::volume_percent,
    );
    page.action(&card, "Subir 5%", &["audio", "up"]);
    page.action(&card, "Bajar 5%", &["audio", "down"]);
    page.action(&card, "Silenciar salida", &["audio", "mute"]);

    let card = section(body, "Micrófono y mezclador");
    page.action(&card, "Silenciar micrófono", &["audio", "mic-mute"]);
    page.external(&card, "Abrir pavucontrol", &["audio", "mixer"]);
}

fn notifications(page: &Rc<Page>, body: &gtk::Box) {
    let card = section(body, "Modo y acciones");
    page.toggle(&card, "No molestar", &["notifications", "dnd"], |state| {
        state.dnd == "Sí"
    });
    page.action(&card, "Descartar todas", &["notifications", "dismiss-all"]);
    page.navigate(&card, "Ver historial de notificaciones", "notifications");
    page.action(
        &card,
        "Reiniciar servidor de notificaciones",
        &["notifications", "restart"],
    );
}

fn system(page: &Rc<Page>, body: &gtk::Box) {
    let card = section(body, "Sistema");
    page.readout(&card, "Equipo", |state| state.hostname.clone());
    page.readout(&card, "Kernel", |state| state.kernel.clone());

    let card = section(body, "Teclado");
    page.action(&card, "Español (Latam)", &["keyboard", "es"]);
    page.action(&card, "English (US)", &["keyboard", "us"]);

    let card = section(body, "Herramientas");
    page.external(&card, "Ver atajos de teclado", &["system", "keybinds"]);
    page.external(
        &card,
        "Información del sistema (fastfetch)",
        &["system", "fastfetch"],
    );
    page.external(&card, "Monitor de recursos (btop)", &["system", "btop"]);
    page.external(&card, "Actualizar sistema", &["system", "update"]);
    page.action(
        &card,
        "Reconstruir miniaturas de fondos",
        &["system", "thumbs"],
    );
}

fn session(page: &Rc<Page>, body: &gtk::Box) {
    let card = section(body, "Acciones");
    page.external(&card, "Bloquear pantalla", &["session", "lock"]);
    page.confirm(&card, "Suspender", "¿Suspender el equipo?", "suspend");
    page.confirm(
        &card,
        "Cerrar sesión",
        "¿Cerrar la sesión de Hyprland?",
        "logout",
    );
    page.confirm(&card, "Reiniciar", "¿Reiniciar el equipo?", "reboot");
    page.confirm(&card, "Apagar", "¿Apagar el equipo?", "poweroff");
}

type SectionBuilder = fn(&Rc<Page>, &gtk::Box);

const PAGES: [(&str, &str, &str, SectionBuilder); 7] = [
    (
        "󰏘",
        "Apariencia",
        "Haz que tu espacio se sienta tuyo.",
        appearance,
    ),
    (
        "󰍹",
        "Pantalla",
        "Brillo, pantallas y bienestar visual.",
        display,
    ),
    (
        "󰖩",
        "Red y Bluetooth",
        "Tus conexiones, en un solo lugar.",
        network,
    ),
    ("󰕾", "Audio", "Controla el sonido y el micrófono.", audio),
    (
        "󰂚",
        "Notificaciones",
        "Decide cuándo quieres recibir avisos.",
        notifications,
    ),
    (
        "󰘕",
        "Atajos y sistema",
        "Teclado, herramientas e información.",
        system,
    ),
    (
        "󰐥",
        "Sesión y energía",
        "Controla tu sesión de forma segura.",
        session,
    ),
];

pub fn build(window: &gtk::ApplicationWindow, config: &Path) -> gtk::Box {
    let panel = box_area(gtk::Orientation::Horizontal, 20, "cristos-panel");
    panel.add_css_class("settings-panel");
    panel.set_halign(gtk::Align::Center);
    panel.set_valign(gtk::Align::Center);
    panel.set_size_request(900, 620);

    let sidebar = box_area(gtk::Orientation::Vertical, 6, "settings-sidebar");
    sidebar.set_size_request(182, -1);
    sidebar.append(&left("CristOS", "title"));
    sidebar.append(&left("AJUSTES", "settings-kicker"));
    panel.append(&sidebar);

    let content = box_area(gtk::Orientation::Vertical, 12, "settings-content");
    content.set_hexpand(true);
    panel.append(&content);
    let tools = box_area(gtk::Orientation::Horizontal, 8, "");
    let heading = left("", "title");
    heading.set_hexpand(true);
    tools.append(&heading);
    let refresh = button("Actualizar", "settings-button");
    tools.append(&refresh);
    let close = button("×", "close");
    close.update_property(&[gtk::accessible::Property::Label("Cerrar ajustes")]);
    close.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| window.close()
    ));
    tools.append(&close);
    content.append(&tools);
    let description = left("", "muted");
    content.append(&description);
    let status = left("Consultando el estado…", "notice");
    status.set_wrap(true);
    content.append(&status);

    let pages = gtk::Stack::builder()
        .hhomogeneous(false)
        .vhomogeneous(false)
        .vexpand(true)
        .build();
    content.append(&pages);
    let page = Rc::new(Page {
        core: std::env::var_os("CRISTOS_SETTINGS_CORE")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| config.join("hypr/scripts/settings-core.sh")),
        window: window.downgrade(),
        pages,
        status,
        bindings: RefCell::new(Vec::new()),
        reading: Cell::new(false),
        writing: Cell::new(false),
        revision: Cell::new(0),
        updating: Cell::new(false),
    });
    let mut tabs: Vec<gtk::ToggleButton> = Vec::new();
    for (glyph, name, subtitle, builder) in PAGES {
        let tab = gtk::ToggleButton::new();
        tab.add_css_class("settings-nav");
        let row = box_area(gtk::Orientation::Horizontal, 10, "");
        let icon = crate::icon(glyph);
        icon.add_css_class("accent");
        row.append(&icon);
        row.append(&left(name, ""));
        tab.set_child(Some(&row));
        tab.update_property(&[gtk::accessible::Property::Label(name)]);
        if let Some(first) = tabs.first() {
            tab.set_group(Some(first));
        }
        sidebar.append(&tab);

        let body = box_area(gtk::Orientation::Vertical, 10, "settings-sections");
        builder(&page, &body);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&body)
            .build();
        page.pages.add_named(&scroll, Some(name));
        tab.connect_toggled(glib::clone!(
            #[weak(rename_to = pages)]
            page.pages,
            #[weak]
            heading,
            #[weak]
            description,
            move |tab| {
                if tab.is_active() {
                    pages.set_visible_child_name(name);
                    heading.set_text(name);
                    description.set_text(subtitle);
                }
            }
        ));
        tabs.push(tab);
    }
    let initial = std::env::var("CRISTOS_SETTINGS_PAGE")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0)
        .min(tabs.len() - 1);
    tabs[initial].set_active(true);

    let guide = left("Esc · cerrar", "muted");
    guide.set_vexpand(true);
    guide.set_valign(gtk::Align::End);
    sidebar.append(&guide);

    let weak = Rc::downgrade(&page);
    refresh.connect_clicked(move |_| {
        if let Some(page) = weak.upgrade() {
            page.update(None);
        }
    });
    let weak = Rc::downgrade(&page);
    glib::timeout_add_local(Duration::from_secs(4), move || {
        let Some(page) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        page.update(None);
        glib::ControlFlow::Continue
    });
    page.update(None);
    window.connect_destroy(move |_| {
        let _keep_alive = &page;
    });
    panel
}
