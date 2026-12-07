mod artwork;
mod audio;
mod notifications;
mod service;
mod settings;
mod theme;

use gtk::{gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use serde::Deserialize;
use std::{
    cell::{Cell, RefCell},
    ffi::{OsStr, OsString},
    path::Path,
    rc::Rc,
    time::Duration,
};

type Command = Vec<OsString>;
const NAMESPACE: &str = "cristos-cc-rust";

thread_local! {
    static STACK: RefCell<Option<glib::WeakRef<gtk::Stack>>> = RefCell::new(None);
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct State {
    volume: u32,
    muted: bool,
    brightness: u32,
    brightness_max: u32,
    ddc_available: bool,
    mic_muted: bool,
    nightlight: bool,
    dnd: bool,
    network_connected: bool,
    network_type: String,
    network_name: String,
    network_ip: String,
    bt_powered: bool,
    bt_count: u32,
    bt_names: String,
}

fn argv(args: &[&str]) -> Command {
    args.iter().copied().map(OsString::from).collect()
}

fn script(config: &Path, name: &str, args: &[&str]) -> Command {
    let mut command = vec!["bash".into(), config.join(name).into_os_string()];
    command.extend(argv(args));
    command
}

fn process(
    command: &[OsString],
    flags: gio::SubprocessFlags,
) -> Result<gio::Subprocess, glib::Error> {
    let args: Vec<&OsStr> = command.iter().map(OsString::as_os_str).collect();
    gio::Subprocess::newv(&args, flags)
}

async fn run(command: Command) -> Result<String, String> {
    let child = process(
        &command,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    )
    .map_err(|error| error.to_string())?;
    let (out, err) = child
        .communicate_utf8_future(None)
        .await
        .map_err(|error| error.to_string())?;

    if child.is_successful() {
        return Ok(out.unwrap_or_default().into());
    }
    Err(err.unwrap_or_default().trim().to_owned())
}

fn report_error(status: &gtk::Label, context: &str, detail: &str) {
    status.set_text(context);
    status.set_visible(true);
    eprintln!("{context} {detail}");
}

fn box_area(orientation: gtk::Orientation, spacing: i32, class: &str) -> gtk::Box {
    let area = gtk::Box::new(orientation, spacing);
    if !class.is_empty() {
        area.add_css_class(class);
    }
    area
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    if !class.is_empty() {
        label.add_css_class(class);
    }
    label
}

fn left(text: &str, class: &str) -> gtk::Label {
    let label = label(text, class);
    label.set_xalign(0.0);
    label
}

fn icon(text: &str) -> gtk::Label {
    label(text, "glyph")
}

fn button(text: &str, class: &str) -> gtk::Button {
    let button = gtk::Button::with_label(text);
    button.add_css_class(class);
    button.set_cursor_from_name(Some("pointer"));
    button
}

fn tile(glyph: &str, title: &str) -> (gtk::Button, gtk::Label, gtk::Label) {
    let row = box_area(gtk::Orientation::Horizontal, 10, "");
    let glyph = icon(glyph);
    row.append(&glyph);
    let text = box_area(gtk::Orientation::Vertical, 1, "");
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    text.append(&left(title, "strong"));
    let subtitle = left("Consultando…", "muted");
    subtitle.set_ellipsize(gtk::pango::EllipsizeMode::End);
    subtitle.set_max_width_chars(14);
    text.append(&subtitle);
    row.append(&text);
    row.append(&label("›", "arrow"));

    let tile = button("", "tile");
    tile.set_child(Some(&row));
    (tile, glyph, subtitle)
}

fn link(glyph: &str, title: &str, tail: &str, class: &str) -> gtk::Button {
    let row = box_area(gtk::Orientation::Horizontal, 9, "");
    let icon = icon(glyph);
    icon.add_css_class("accent");
    row.append(&icon);
    let heading = left(title, "");
    heading.set_hexpand(true);
    row.append(&heading);
    row.append(&label(tail, "muted"));
    let link = button("", class);
    link.set_child(Some(&row));
    link.update_property(&[gtk::accessible::Property::Label(title)]);
    link
}

fn pill(glyph: &str, title: &str) -> (gtk::ToggleButton, gtk::Label) {
    let body = box_area(gtk::Orientation::Vertical, 2, "");
    body.set_valign(gtk::Align::Center);
    let glyph = icon(glyph);
    body.append(&glyph);
    body.append(&label(title, "muted"));
    let pill = gtk::ToggleButton::new();
    pill.add_css_class("pill");
    pill.set_cursor_from_name(Some("pointer"));
    pill.set_child(Some(&body));
    (pill, glyph)
}

fn scale(name: &str) -> gtk::Scale {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.set_draw_value(false);
    scale.set_round_digits(0);
    scale.set_cursor_from_name(Some("pointer"));
    scale.update_property(&[gtk::accessible::Property::Label(name)]);
    scale
}

fn slider_heading(glyph: &gtk::Label, title: &str, value: &gtk::Label) -> gtk::Box {
    let row = box_area(gtk::Orientation::Horizontal, 8, "");
    glyph.add_css_class("accent");
    row.append(glyph);
    let title = left(title, "");
    title.set_hexpand(true);
    row.append(&title);
    row.append(value);
    row
}

fn open_with(
    button: &gtk::Button,
    window: &gtk::ApplicationWindow,
    command: Command,
    status: &gtk::Label,
) {
    let window = window.downgrade();
    let status = status.clone();
    button.connect_clicked(move |_| {
        let flags = gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE;
        match process(&command, flags) {
            Ok(_) => {
                if let Some(window) = window.upgrade() {
                    window.close();
                }
            }
            Err(error) => {
                report_error(&status, "No se pudo abrir este acceso.", &error.to_string())
            }
        }
    });
}

fn connect_toggle(
    button: &gtk::ToggleButton,
    command: Command,
    status: &gtk::Label,
) -> glib::SignalHandlerId {
    let restoring = Rc::new(Cell::new(false));
    let status = status.clone();
    button.connect_toggled(move |button| {
        if restoring.get() {
            return;
        }
        let active = button.is_active();
        button.set_sensitive(false);
        let button = button.clone();
        let command = command.clone();
        let restoring = restoring.clone();
        let status = status.clone();
        glib::spawn_future_local(async move {
            match run(command).await {
                Ok(_) => status.set_visible(false),
                Err(error) => {
                    restoring.set(true);
                    button.set_active(!active);
                    restoring.set(false);
                    report_error(&status, "No se pudo cambiar este control.", &error);
                }
            }
            button.set_sensitive(true);
        });
    })
}

fn connect_slider(
    scale: &gtk::Scale,
    command: impl Fn(u32) -> Command + 'static,
    delay_ms: u64,
    status: &gtk::Label,
) -> Rc<Cell<bool>> {
    let pending = Rc::new(Cell::new(None));
    let sending = Rc::new(Cell::new(false));
    let busy = sending.clone();
    let command = Rc::new(command);
    let status = status.clone();
    scale.connect_change_value(move |_, _, requested| {
        pending.set(Some(requested.round().clamp(0.0, 100.0) as u32));
        if !sending.replace(true) {
            let pending = pending.clone();
            let sending = sending.clone();
            let command = command.clone();
            let status = status.clone();
            glib::spawn_future_local(async move {
                while let Some(mut value) = pending.take() {
                    loop {
                        glib::timeout_future(Duration::from_millis(delay_ms)).await;
                        let Some(next) = pending.take() else { break };
                        value = next;
                    }
                    match run(command(value)).await {
                        Ok(_) => status.set_visible(false),
                        Err(error) => report_error(&status, "No se pudo aplicar el valor.", &error),
                    }
                }
                sending.set(false);
            });
        }
        glib::Propagation::Proceed
    });
    busy
}

fn build_panel(window: &gtk::ApplicationWindow, config: &Path) -> gtk::Box {
    use gtk::Orientation::{Horizontal, Vertical};

    let panel = box_area(Vertical, 14, "cristos-panel");
    panel.set_halign(gtk::Align::End);
    panel.set_valign(gtk::Align::Start);
    panel.set_margin_top(52);
    panel.set_margin_end(12);
    panel.set_size_request(430, 510);

    let header = box_area(Horizontal, 8, "");
    let heading = box_area(Vertical, 2, "");
    heading.set_hexpand(true);
    let title = left("Centro de control", "title");
    let subtitle = left("Tu espacio, a tu manera", "muted");
    heading.append(&title);
    heading.append(&subtitle);
    header.append(&heading);
    let close = button("✕", "close");
    close.set_valign(gtk::Align::Center);
    close.set_tooltip_text(Some("Cerrar (Esc)"));
    let weak = window.downgrade();
    close.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });
    header.append(&close);
    panel.append(&header);

    let status = left("", "notice");
    status.set_wrap(true);
    status.set_visible(false);
    let tabs = box_area(Horizontal, 4, "cc-tabs");
    tabs.set_homogeneous(true);
    let current_tab = button("Controles", "tab");
    current_tab.add_css_class("active");
    tabs.append(&current_tab);
    let audio_tab = button("Audio", "tab");
    tabs.append(&audio_tab);
    let notifications_tab = button("Notificaciones", "tab");
    tabs.append(&notifications_tab);
    panel.append(&tabs);

    let pages = gtk::Stack::builder()
        .hhomogeneous(false)
        .vhomogeneous(false)
        .vexpand(true)
        .build();
    let audio_page = audio::MixerPage::new(config);
    let notification_page = Rc::new(notifications::NotificationsPage::new(window));
    window.connect_close_request({
        let notification_page = notification_page.clone();
        move |_| {
            notification_page.set_active(false);
            glib::Propagation::Proceed
        }
    });

    let controls = box_area(Vertical, 12, "");
    let network = box_area(Horizontal, 10, "");
    network.set_homogeneous(true);
    let (wifi, wifi_icon, wifi_status) = tile("󰖪", "Red");
    let (bluetooth, bt_icon, bt_status) = tile("󰂲", "Bluetooth");
    open_with(
        &wifi,
        window,
        script(config, "rofi/wifi/wifi.sh", &[]),
        &status,
    );
    open_with(
        &bluetooth,
        window,
        script(config, "rofi/settings/bluetooth.sh", &[]),
        &status,
    );
    network.append(&wifi);
    network.append(&bluetooth);
    controls.append(&network);

    let sliders = box_area(Vertical, 4, "cc-sliders");
    let volume = scale("Volumen");
    let volume_value = label("—", "muted");
    let volume_icon = icon("󰕾");
    let audio_row = slider_heading(&volume_icon, "Volumen", &volume_value);
    let muted_label = label("Silenciado", "muted");
    muted_label.set_visible(false);
    audio_row.append(&muted_label);
    let mute = gtk::ToggleButton::new();
    mute.add_css_class("mute");
    mute.set_child(Some(&icon("󰝟")));
    mute.set_tooltip_text(Some("Silenciar la salida"));
    mute.set_cursor_from_name(Some("pointer"));
    audio_row.append(&mute);
    sliders.append(&audio_row);
    sliders.append(&volume);

    let mixer = link("󰕾", "Mezclador por aplicación", "›", "mixer-link");
    sliders.append(&mixer);

    let brightness = scale("Brillo");
    let brightness_value = label("—", "muted");
    let br_row = slider_heading(&icon("󰃠"), "Brillo", &brightness_value);
    br_row.set_margin_top(8);
    sliders.append(&br_row);
    sliders.append(&brightness);
    controls.append(&sliders);

    let toggles = box_area(Horizontal, 8, "");
    toggles.set_homogeneous(true);
    let (mic, mic_icon) = pill("󰍬", "Micrófono");
    let (nightlight, _) = pill("󰖔", "Luz nocturna");
    let (dnd, _) = pill("󰂛", "No molestar");
    for toggle in [&mic, &nightlight, &dnd] {
        toggles.append(toggle);
    }
    controls.append(&toggles);

    let settings = link("󰒓", "Todos los ajustes", "Super + I  ›", "settings-link");
    settings.connect_clicked({
        let window = window.downgrade();
        move |_| {
            if let Some(app) = window.upgrade().and_then(|window| window.application()) {
                open_tab(&app, "settings");
            }
        }
    });
    controls.append(&settings);
    controls.append(&status);
    pages.add_named(&controls, Some("controls"));
    pages.add_named(audio_page.widget(), Some("audio"));
    pages.add_named(notification_page.widget(), Some("notifications"));
    STACK.with(|stack| *stack.borrow_mut() = Some(pages.downgrade()));
    for (tab, page) in [
        (&current_tab, "controls"),
        (&audio_tab, "audio"),
        (&notifications_tab, "notifications"),
        (&mixer, "audio"),
    ] {
        let pages = pages.downgrade();
        tab.connect_clicked(move |_| {
            if let Some(pages) = pages.upgrade() {
                pages.set_visible_child_name(page);
            }
        });
    }
    let mute_handler = Rc::new(connect_toggle(
        &mute,
        argv(&["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
        &status,
    ));
    let volume_writing = connect_slider(
        &volume,
        |v| {
            argv(&[
                "wpctl",
                "set-volume",
                "@DEFAULT_AUDIO_SINK@",
                &format!("{v}%"),
            ])
        },
        110,
        &status,
    );
    pages.connect_visible_child_name_notify({
        let volume = volume.clone();
        let mute = mute.clone();
        let mute_handler = mute_handler.clone();
        let generation = Rc::new(Cell::new(0u64));
        move |pages| {
            let request = generation.get().wrapping_add(1);
            generation.set(request);
            if pages.visible_child_name().as_deref() != Some("controls") || !volume.is_sensitive() {
                return;
            }
            let pages = pages.downgrade();
            let volume = volume.clone();
            let mute = mute.clone();
            let mute_handler = mute_handler.clone();
            let volume_writing = volume_writing.clone();
            let generation = generation.clone();
            glib::spawn_future_local(async move {
                if let Some((value, muted)) = audio::master_volume().await
                    && generation.get() == request
                    && pages
                        .upgrade()
                        .is_some_and(|p| p.visible_child_name().as_deref() == Some("controls"))
                {
                    if !volume_writing.get() {
                        volume.set_value(value);
                    }
                    if mute.is_sensitive() {
                        mute.block_signal(&mute_handler);
                        mute.set_active(muted);
                        mute.unblock_signal(&mute_handler);
                    }
                }
            });
        }
    });
    let panel_ref = panel.downgrade();
    pages.connect_visible_child_name_notify(move |pages| {
        let visible = pages.visible_child_name();
        let current = visible.as_deref().unwrap_or("controls");
        for (tab, name) in [
            (&current_tab, "controls"),
            (&audio_tab, "audio"),
            (&notifications_tab, "notifications"),
        ] {
            if current == name {
                tab.add_css_class("active");
            } else {
                tab.remove_css_class("active");
            }
        }
        if let Some(panel) = panel_ref.upgrade() {
            panel.set_size_request(430, if current == "controls" { 510 } else { 690 });
        }
        let (heading, description) = match current {
            "audio" => ("Mezclador de audio", "Control por aplicación"),
            "notifications" => ("Notificaciones", "Actividad de esta sesión"),
            _ => ("Centro de control", "Tu espacio, a tu manera"),
        };
        title.set_text(heading);
        subtitle.set_text(description);
        audio_page.set_active(current == "audio");
        notification_page.set_active(current == "notifications");
    });
    panel.append(&pages);

    mute.connect_toggled({
        let volume_value = volume_value.clone();
        move |mute| {
            let active = mute.is_active();
            volume_icon.set_text(if active { "󰖁" } else { "󰕾" });
            muted_label.set_visible(active);
            volume_value.set_visible(!active);
        }
    });
    mic.connect_toggled(move |mic| {
        mic_icon.set_text(if mic.is_active() { "󰍭" } else { "󰍬" });
    });
    volume.connect_value_changed({
        let volume_value = volume_value.clone();
        move |scale| volume_value.set_text(&format!("{:.0}%", scale.value()))
    });
    brightness.connect_value_changed({
        let brightness_value = brightness_value.clone();
        move |scale| brightness_value.set_text(&format!("{:.0}%", scale.value()))
    });

    let adjustable: [&gtk::Widget; 6] = [
        volume.upcast_ref(),
        brightness.upcast_ref(),
        mute.upcast_ref(),
        mic.upcast_ref(),
        nightlight.upcast_ref(),
        dnd.upcast_ref(),
    ];
    for widget in adjustable {
        widget.set_sensitive(false);
    }
    let config = config.to_owned();
    glib::spawn_future_local(async move {
        let state = match run(script(&config, "hypr/scripts/control-center-state.sh", &[]))
            .await
            .and_then(|out| serde_json::from_str::<State>(&out).map_err(|error| error.to_string()))
        {
            Ok(state) => state,
            Err(error) => {
                report_error(
                    &status,
                    "No se pudo consultar el estado del equipo.",
                    &error,
                );
                wifi_status.set_text("No disponible");
                bt_status.set_text("No disponible");
                return;
            }
        };

        let wifi_text = if !state.network_connected {
            "Desconectado"
        } else if !state.network_name.is_empty() {
            &state.network_name
        } else if !state.network_ip.is_empty() {
            &state.network_ip
        } else {
            "Conectado"
        };
        wifi_status.set_text(wifi_text);
        wifi_status.set_tooltip_text(Some(wifi_text));
        wifi_icon.set_text(
            match (state.network_connected, state.network_type.as_str()) {
                (true, "wifi") => "󰖩",
                (true, _) => "󰈀",
                _ => "󰖪",
            },
        );
        let bt_text = match (state.bt_powered, state.bt_count) {
            (false, _) => "Desactivado".to_owned(),
            (true, 0) => "Sin dispositivos".to_owned(),
            (true, count) if state.bt_names.is_empty() => format!("{count} conectado(s)"),
            _ => state.bt_names,
        };
        bt_status.set_text(&bt_text);
        bt_status.set_tooltip_text(Some(&bt_text));
        bt_icon.set_text(if state.bt_powered { "󰂯" } else { "󰂲" });

        volume.set_value(f64::from(state.volume));
        volume_value.set_text(&format!("{}%", state.volume));
        mute.block_signal(&mute_handler);
        mute.set_active(state.muted);
        mute.unblock_signal(&mute_handler);
        mic.set_active(state.mic_muted);
        nightlight.set_active(state.nightlight);
        dnd.set_active(state.dnd);

        let max = state.brightness_max.max(1);
        let percent = (100.0 * f64::from(state.brightness) / f64::from(max)).round();
        brightness.set_value(percent);
        brightness_value.set_text(&if state.ddc_available {
            format!("{percent:.0}%")
        } else {
            "No disponible".into()
        });

        connect_toggle(
            &mic,
            argv(&["wpctl", "set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"]),
            &status,
        );
        connect_toggle(
            &nightlight,
            script(&config, "hypr/scripts/nightlight.sh", &["toggle"]),
            &status,
        );
        connect_toggle(
            &dnd,
            script(&config, "hypr/scripts/notifications.sh", &["toggle"]),
            &status,
        );
        connect_slider(
            &brightness,
            move |v| {
                let hardware_value = (f64::from(v) * f64::from(max) / 100.0).round() as u32;
                argv(&[
                    "timeout",
                    "4",
                    "ddcutil",
                    "setvcp",
                    "10",
                    &hardware_value.to_string(),
                ])
            },
            300,
            &status,
        );

        volume.set_sensitive(true);
        brightness.set_sensitive(state.ddc_available);
        for button in [&mute, &mic, &nightlight, &dnd] {
            button.set_sensitive(true);
        }
    });
    panel
}

fn overlay_window(
    app: &gtk::Application,
    namespace: &str,
    title: &str,
) -> Option<(gtk::ApplicationWindow, gtk::Overlay)> {
    if !gtk4_layer_shell::is_supported() {
        eprintln!("Este escritorio no ofrece el protocolo de capas Wayland.");
        return None;
    }
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .decorated(false)
        .title(title)
        .build();
    window.add_css_class("cristos-window");
    window.init_layer_shell();
    window.set_namespace(Some(namespace));
    window.set_layer(Layer::Overlay);
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(edge, true);
    }

    theme::install(
        &window,
        &glib::home_dir().join(".config/cristos/theme/colors.json"),
    );

    let overlay = gtk::Overlay::new();
    let backdrop = gtk::Button::new();
    backdrop.add_css_class("dismiss-area");
    backdrop.set_focusable(false);
    let weak = window.downgrade();
    backdrop.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });
    overlay.set_child(Some(&backdrop));
    window.set_child(Some(&overlay));

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(window) = weak.upgrade() {
                window.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(keys);
    Some((window, overlay))
}

fn open_tab(app: &gtk::Application, tab: &str) {
    let settings = tab == "settings";
    let _hold = app.hold();
    if let Some(window) = app.active_window() {
        if window.has_css_class("settings-window") == settings {
            if !settings {
                select_tab(tab);
            }
            window.present();
            return;
        }
        window.close();
    }

    let (namespace, title) = if settings {
        ("cristos-settings", "Ajustes · CristOS")
    } else {
        (NAMESPACE, "Centro de control · Rust")
    };
    let Some((window, overlay)) = overlay_window(app, namespace, title) else {
        return;
    };
    let config = glib::home_dir().join(".config");
    if settings {
        window.add_css_class("settings-window");
        overlay.add_overlay(&settings::build(&window, &config));
    } else {
        overlay.add_overlay(&build_panel(&window, &config));
        select_tab(tab);
    }
    window.present();
}

fn parse_tab(arguments: &[String]) -> Option<&'static str> {
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index].as_str();
        let candidate = if argument == "--tab" {
            index += 1;
            arguments.get(index).map(String::as_str)
        } else if let Some(value) = argument.strip_prefix("--tab=") {
            Some(value)
        } else {
            None
        };
        if let Some(candidate) = candidate {
            return match candidate {
                "controls" => Some("controls"),
                "audio" => Some("audio"),
                "notifications" => Some("notifications"),
                "settings" => Some("settings"),
                _ => None,
            };
        }
        index += 1;
    }
    None
}

fn select_tab(tab: &str) {
    STACK.with(|stack| {
        if let Some(stack) = stack.borrow().as_ref().and_then(|stack| stack.upgrade()) {
            stack.set_visible_child_name(tab);
        }
    });
}

fn command_line(
    app: &gtk::Application,
    command_line: &gio::ApplicationCommandLine,
) -> glib::ExitCode {
    let arguments: Vec<String> = command_line
        .arguments()
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let toggle_settings = arguments.iter().any(|argument| argument == "--settings");
    if let Some(tab) = parse_tab(&arguments) {
        open_tab(app, tab);
    } else if let Some(window) = app
        .active_window()
        .filter(|window| window.has_css_class("settings-window") == toggle_settings)
    {
        window.close();
    } else {
        open_tab(
            app,
            if toggle_settings {
                "settings"
            } else {
                "controls"
            },
        );
    }
    glib::ExitCode::SUCCESS
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.cristos.ControlCenterRust")
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.connect_command_line(command_line);
    app.connect_activate(|app| open_tab(app, "controls"));
    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_tab_accepts_known_tabs_only() {
        assert_eq!(
            parse_tab(&["--tab".into(), "notifications".into()]),
            Some("notifications")
        );
        assert_eq!(parse_tab(&["--tab=audio".into()]), Some("audio"));
        assert_eq!(parse_tab(&["--tab".into(), "otra".into()]), None);
        assert_eq!(parse_tab(&[]), None);
    }
}
