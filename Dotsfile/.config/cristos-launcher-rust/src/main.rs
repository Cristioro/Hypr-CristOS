mod catalog;
mod layout;
mod theme;

use gio_unix::DesktopAppInfo;
use gtk::{gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use layout::Dimensions;
use serde::Deserialize;
use std::{
    cell::{Cell, RefCell},
    process::Command,
    rc::Rc,
};

const NAMESPACE: &str = "cristos-launcher";

#[derive(Deserialize)]
struct HyprMonitor {
    name: String,
    focused: bool,
}

fn focused_monitor(display: &gdk::Display) -> Option<gdk::Monitor> {
    let monitors = display.monitors();
    if monitors.n_items() == 1 {
        return monitors.item(0)?.downcast::<gdk::Monitor>().ok();
    }
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let output = Command::new("hyprctl")
        .args(["monitors", "-j"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let name = serde_json::from_slice::<Vec<HyprMonitor>>(&output.stdout)
        .ok()?
        .into_iter()
        .find(|monitor| monitor.focused)?
        .name;
    monitors
        .iter::<gdk::Monitor>()
        .filter_map(Result::ok)
        .find(|monitor| monitor.connector().as_deref() == Some(name.as_str()))
}

fn text(content: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(content));
    label.add_css_class(class);
    label
}

fn factory(display: &gdk::Display) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        let item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("grid list item");
        let tile = gtk::Box::new(gtk::Orientation::Vertical, 0);
        tile.add_css_class("launcher-tile");
        tile.set_cursor_from_name(Some("pointer"));
        // GridView's one-click mode also selects on hover. Keep pointer hover
        // independent of the keyboard selection, as in the original launcher.
        let click = gtk::GestureClick::new();
        click.set_button(gdk::BUTTON_PRIMARY);
        click.connect_released(glib::clone!(
            #[weak]
            item,
            #[weak]
            tile,
            move |gesture, presses, x, y| {
                if presses == 1 && tile.contains(x, y) {
                    let position = item.position();
                    if position != gtk::INVALID_LIST_POSITION {
                        gesture.set_state(gtk::EventSequenceState::Claimed);
                        let _ = tile.activate_action(
                            "list.activate-item",
                            Some(&glib::Variant::from(position)),
                        );
                    }
                }
            }
        ));
        tile.add_controller(click);
        let center = gtk::Box::new(gtk::Orientation::Vertical, 8);
        center.set_valign(gtk::Align::Center);
        center.set_vexpand(true);
        let icon = gtk::Image::new();
        icon.set_pixel_size(48);
        center.append(&icon);
        let name = text("", "launcher-app-name");
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        center.append(&name);
        tile.append(&center);
        item.set_child(Some(&tile));
    });
    let icons = gtk::IconTheme::for_display(display);
    let fallback = gio::ThemedIcon::new("application-x-executable");
    factory.connect_bind(move |_, object| {
        let item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("grid list item");
        let Some(app) = item.item().and_downcast::<DesktopAppInfo>() else {
            return;
        };
        let center = item
            .child()
            .and_then(|tile| tile.first_child())
            .expect("tile content");
        let icon = center
            .first_child()
            .and_downcast::<gtk::Image>()
            .expect("tile icon");
        let name = center
            .last_child()
            .and_downcast::<gtk::Label>()
            .expect("tile name");
        let app_name = app.name();
        name.set_label(&app_name);
        name.set_tooltip_text(Some(&app_name));
        let icon_data = app.icon().filter(|icon_data| {
            if let Some(file_icon) = icon_data.downcast_ref::<gio::FileIcon>() {
                file_icon.file().path().is_some_and(|path| path.is_file())
            } else {
                icons.has_gicon(icon_data)
            }
        });
        if let Some(icon_data) = icon_data {
            icon.set_from_gicon(&icon_data);
        } else {
            icon.set_from_gicon(&fallback);
        }
    });
    factory
}

fn launch(
    window: &gtk::ApplicationWindow,
    entries: &gio::ListStore,
    footer: &gtk::Label,
    index: u32,
) {
    let Some(app) = entries.item(index).and_downcast::<DesktopAppInfo>() else {
        return;
    };
    let context = WidgetExt::display(window).app_launch_context();
    match app.launch(&[], Some(&context)) {
        Ok(()) => window.close(),
        Err(error) => {
            footer.set_text(&format!("No se pudo abrir «{}».", app.name()));
            eprintln!("cristos-launcher-rust: {error}");
        }
    }
}

fn show(app: &gtk::Application) {
    if let Some(window) = app.active_window() {
        window.close();
        return;
    }
    if !gtk4_layer_shell::is_supported() {
        eprintln!("Este escritorio no ofrece el protocolo de capas Wayland.");
        return;
    }
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let monitor = focused_monitor(&display);
    let dimensions = monitor
        .as_ref()
        .map(|monitor| {
            let geometry = monitor.geometry();
            Dimensions::for_monitor(geometry.width(), geometry.height())
        })
        .unwrap_or_else(|| Dimensions::for_monitor(792, 632));
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .decorated(false)
        .title("Aplicaciones · CristOS")
        .build();
    window.add_css_class("launcher-window");
    window.init_layer_shell();
    window.set_namespace(Some(NAMESPACE));
    window.set_monitor(monitor.as_ref());
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.set_exclusive_zone(-1);
    for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
        window.set_anchor(edge, true);
    }
    theme::install(&window);

    let overlay = gtk::Overlay::new();
    let backdrop = gtk::Button::new();
    backdrop.add_css_class("launcher-backdrop");
    backdrop.set_focusable(false);
    backdrop.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| window.close()
    ));
    overlay.set_child(Some(&backdrop));
    window.set_child(Some(&overlay));

    let panel = gtk::Box::new(gtk::Orientation::Vertical, 16);
    panel.add_css_class("launcher-panel");
    panel.set_size_request(dimensions.width, dimensions.height);
    let fade = gtk::Revealer::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .transition_duration(180)
        .child(&panel)
        .build();
    overlay.add_overlay(&fade);

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let title = text("Aplicaciones", "launcher-title");
    title.set_halign(gtk::Align::Start);
    title.set_hexpand(true);
    header.append(&title);
    header.append(&text("ESC  cerrar", "launcher-hint"));
    panel.append(&header);

    let searchbar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    searchbar.add_css_class("launcher-searchbar");
    searchbar.append(&text("⌕", "launcher-magnifier"));
    let search = gtk::Entry::builder()
        .hexpand(true)
        .width_chars(1)
        .placeholder_text("Buscar aplicaciones…")
        .build();
    searchbar.append(&search);
    panel.append(&searchbar);

    let entries = gio::ListStore::new::<DesktopAppInfo>();
    let selection = gtk::SingleSelection::new(Some(entries.clone()));
    let grid = gtk::GridView::builder()
        .factory(&factory(&display))
        .model(&selection)
        .min_columns(dimensions.columns)
        .max_columns(dimensions.columns)
        .build();
    grid.add_css_class("launcher-grid");
    let grid_width = (dimensions.width - 48).min(dimensions.columns as i32 * layout::TILE_WIDTH);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&grid)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .width_request(grid_width.max(1))
        .build();
    scroll.set_halign(gtk::Align::Start);
    let page = gtk::Stack::builder()
        .vexpand(true)
        .vhomogeneous(false)
        .build();
    page.add_named(&scroll, Some("results"));
    page.add_named(
        &text("No se encontraron aplicaciones", "launcher-empty"),
        Some("empty"),
    );
    panel.append(&page);
    let footer = text("", "launcher-hint");
    footer.set_halign(gtk::Align::Start);
    panel.append(&footer);

    let apps = Rc::new(RefCell::new(catalog::list()));
    let refresh = Rc::new({
        let apps = apps.clone();
        let entries = entries.clone();
        let selection = selection.clone();
        let scroll = scroll.clone();
        let page = page.clone();
        let footer = footer.clone();
        move |query: &str| {
            let matches = catalog::matching(&apps.borrow(), query);
            entries.splice(0, entries.n_items(), &matches);
            let count = entries.n_items();
            page.set_visible_child_name(if count == 0 { "empty" } else { "results" });
            if count > 0 {
                selection.set_selected(0);
            }
            scroll.vadjustment().set_value(0.0);
            footer.set_text(&format!(
                "{count} {}",
                if count == 1 {
                    "aplicación"
                } else {
                    "aplicaciones"
                },
            ));
        }
    });
    refresh("");
    search.connect_changed({
        let refresh = refresh.clone();
        move |search| refresh(&search.text())
    });
    let app_monitor = gio::AppInfoMonitor::get();
    let update = app_monitor.connect_changed(glib::clone!(
        #[weak]
        search,
        move |_| {
            *apps.borrow_mut() = catalog::list();
            refresh(&search.text());
        }
    ));
    window.connect_destroy({
        let disconnect = Cell::new(Some(update));
        move |_| {
            if let Some(handler) = disconnect.take() {
                app_monitor.disconnect(handler);
            }
        }
    });
    grid.connect_activate(glib::clone!(
        #[weak]
        window,
        #[weak]
        entries,
        #[weak]
        footer,
        move |_, index| launch(&window, &entries, &footer, index)
    ));
    search.connect_activate(glib::clone!(
        #[weak]
        window,
        #[weak]
        entries,
        #[weak]
        footer,
        #[weak]
        selection,
        move |_| launch(&window, &entries, &footer, selection.selected())
    ));

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let columns = dimensions.columns as i32;
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        window,
        #[weak]
        grid,
        #[weak]
        selection,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, state| {
            if key == gdk::Key::Escape {
                window.close();
                return glib::Propagation::Stop;
            }
            if state.intersects(
                gdk::ModifierType::CONTROL_MASK
                    | gdk::ModifierType::ALT_MASK
                    | gdk::ModifierType::SUPER_MASK
                    | gdk::ModifierType::SHIFT_MASK,
            ) {
                return glib::Propagation::Proceed;
            }
            let delta = match key {
                gdk::Key::Left | gdk::Key::KP_Left => -1,
                gdk::Key::Right | gdk::Key::KP_Right => 1,
                gdk::Key::Up | gdk::Key::KP_Up => -columns,
                gdk::Key::Down | gdk::Key::KP_Down => columns,
                _ => return glib::Propagation::Proceed,
            };
            if let Some(index) =
                layout::destination(selection.selected(), selection.n_items(), delta)
            {
                selection.set_selected(index);
                grid.scroll_to(index, gtk::ListScrollFlags::empty(), None);
            }
            glib::Propagation::Stop
        }
    ));
    window.add_controller(keys);
    fade.add_tick_callback(move |fade, _| {
        fade.set_reveal_child(true);
        search.grab_focus();
        glib::ControlFlow::Break
    });
    window.present();
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.cristos.LauncherRust")
        .build();
    app.connect_activate(show);
    app.run()
}
