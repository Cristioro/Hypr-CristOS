mod appearance;
mod state;

use gtk::{gdk, gio, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use serde::Deserialize;
use state::{Action, Effect, Input, Menu, View};
use std::{cell::RefCell, ffi::OsStr, path::PathBuf, process::Command, rc::Rc};

const NAMESPACE: &str = "cristos-power";
const LOGIN1: &str = "org.freedesktop.login1";
const GRID_HINT: &str = "← ↑ ↓ → navegar  ·  Enter seleccionar  ·  Esc cerrar";
const CONFIRM_HINT: &str = "← → seleccionar  ·  Enter aceptar  ·  Esc cancelar";

#[derive(Deserialize)]
struct HyprMonitor {
    name: String,
    focused: bool,
}

fn focused_monitor(display: &gdk::Display) -> Option<gdk::Monitor> {
    let monitors = display.monitors();
    if monitors.n_items() == 1 {
        return monitors.item(0)?.downcast().ok();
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

async fn can_hibernate() -> bool {
    let Ok(bus) = gio::bus_get_future(gio::BusType::System).await else {
        return false;
    };
    bus.call_future(
        Some(LOGIN1),
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
        "CanHibernate",
        None,
        None,
        gio::DBusCallFlags::NONE,
        1800,
    )
    .await
    .ok()
    .and_then(|reply| reply.get::<(String,)>())
    .is_some_and(|(answer,)| matches!(answer.as_str(), "yes" | "challenge"))
}

fn text(content: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(content));
    label.add_css_class(class);
    label
}

struct PowerUi {
    state: RefCell<Menu>,
    window: glib::WeakRef<gtk::ApplicationWindow>,
    deck: gtk::Stack,
    cards: Vec<(gtk::Button, gtk::Label)>,
    question: gtk::Label,
    cancel: gtk::Button,
    approve: gtk::Button,
    hint: gtk::Label,
    backend: PathBuf,
}

impl PowerUi {
    fn refresh(&self) {
        let state = self.state.borrow();
        for (action, (button, detail)) in Action::ALL.into_iter().zip(&self.cards) {
            let available = state.available(action);
            button.set_sensitive(available);
            if state.selected == Some(action) {
                button.add_css_class("selected");
            } else {
                button.remove_css_class("selected");
            }
            detail.set_text(if available {
                action.card().detail
            } else {
                "No disponible"
            });
        }
        match state.view {
            View::Grid => {
                self.deck.set_visible_child_name("grid");
                self.hint.set_text(GRID_HINT);
            }
            View::Confirm { action, approving } => {
                self.question
                    .set_text(&format!("¿{}?", action.card().title));
                if approving {
                    self.approve.add_css_class("selected");
                    self.cancel.remove_css_class("selected");
                } else {
                    self.cancel.add_css_class("selected");
                    self.approve.remove_css_class("selected");
                }
                self.deck.set_visible_child_name("confirmation");
                self.hint.set_text(CONFIRM_HINT);
            }
            View::Closed => {}
        }
    }

    fn send(&self, input: Input) {
        let effect = self.state.borrow_mut().handle(input);
        match effect {
            Effect::None => self.refresh(),
            Effect::Close => self.close(),
            Effect::Execute(action) => {
                let command = [
                    OsStr::new("bash"),
                    self.backend.as_os_str(),
                    OsStr::new(action.card().argument),
                ];
                let result = self
                    .backend
                    .is_file()
                    .then(|| gio::Subprocess::newv(&command, gio::SubprocessFlags::NONE));
                match result {
                    Some(Ok(_)) => self.close(),
                    error => {
                        if let Some(Err(error)) = error {
                            eprintln!("cristos-power-rust: {error}");
                        } else {
                            eprintln!("cristos-power-rust: falta {}", self.backend.display());
                        }
                        let mut state = self.state.borrow_mut();
                        state.view = View::Grid;
                        state.selected = None;
                        drop(state);
                        self.refresh();
                        self.hint.set_text("No se pudo ejecutar la acción.");
                    }
                }
            }
        }
    }

    fn close(&self) {
        if let Some(window) = self.window.upgrade() {
            window.close();
        }
    }
}

fn build(window: &gtk::ApplicationWindow, overlay: &gtk::Overlay, width: i32, height: i32) {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 14);
    panel.add_css_class("power-panel");
    panel.set_size_request(width, height);
    let fade = gtk::Revealer::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .transition_duration(180)
        .child(&panel)
        .build();
    overlay.add_overlay(&fade);

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let header_text = gtk::Box::new(gtk::Orientation::Vertical, 3);
    let title = text("Energía y sesión", "power-title");
    title.set_xalign(0.0);
    header_text.append(&title);
    let subtitle = text("Elige qué quieres hacer", "power-subtitle");
    subtitle.set_xalign(0.0);
    header_text.append(&subtitle);
    header.append(&header_text);
    header.append(&text("ESC  cerrar", "power-close-hint"));
    panel.append(&header);

    let grid = gtk::Grid::builder()
        .row_homogeneous(true)
        .column_homogeneous(true)
        .row_spacing(10)
        .column_spacing(10)
        .build();
    let mut cards = Vec::with_capacity(Action::ALL.len());
    for action in Action::ALL {
        let card = action.card();
        let button = gtk::Button::new();
        button.add_css_class("power-card");
        button.update_property(&[gtk::accessible::Property::Label(card.title)]);
        let body = gtk::Box::new(gtk::Orientation::Vertical, 5);
        body.set_valign(gtk::Align::Center);
        let icon = text(card.icon, "power-icon");
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        body.append(&icon);
        let title = text(card.title, "power-action");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        body.append(&title);
        let detail = text(card.detail, "power-detail");
        detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
        body.append(&detail);
        button.set_child(Some(&body));
        let index = action as i32;
        grid.attach(&button, index % 3, index / 3, 1, 1);
        cards.push((button, detail));
    }
    let confirmation = gtk::Box::new(gtk::Orientation::Vertical, 18);
    confirmation.set_valign(gtk::Align::Center);
    confirmation.set_halign(gtk::Align::Start);
    confirmation.append(&text("󰀪", "power-warning"));
    let question = text("", "power-question");
    confirmation.append(&question);
    confirmation.append(&text(
        "Guarda tu trabajo antes de continuar.",
        "power-subtitle",
    ));
    let choices = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    choices.set_halign(gtk::Align::Center);
    let cancel = gtk::Button::with_label("Cancelar");
    let approve = gtk::Button::with_label("Confirmar");
    for choice in [&cancel, &approve] {
        choice.add_css_class("power-choice");
        choice.set_size_request(145, 48);
        choices.append(choice);
    }
    confirmation.append(&choices);

    let deck = gtk::Stack::builder().vexpand(true).build();
    deck.add_named(&grid, Some("grid"));
    deck.add_named(&confirmation, Some("confirmation"));
    panel.append(&deck);
    let hint = text("", "power-hint");
    hint.set_ellipsize(gtk::pango::EllipsizeMode::End);
    panel.append(&hint);

    let ui = Rc::new(PowerUi {
        state: RefCell::new(Menu::default()),
        window: window.downgrade(),
        deck,
        cards,
        question,
        cancel,
        approve,
        hint,
        backend: std::env::var_os("CRISTOS_POWER_ACTIONS")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| glib::home_dir().join(".config/hypr/scripts/power-actions.sh")),
    });
    for (action, (button, _)) in Action::ALL.into_iter().zip(&ui.cards) {
        let weak = Rc::downgrade(&ui);
        button.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.send(Input::Choose(action));
            }
        });
    }
    for (button, approve) in [(&ui.cancel, false), (&ui.approve, true)] {
        let weak = Rc::downgrade(&ui);
        button.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.send(Input::Decide(approve));
            }
        });
    }

    let backdrop = gtk::Button::new();
    backdrop.add_css_class("power-backdrop");
    backdrop.set_focusable(false);
    backdrop.set_accessible_role(gtk::AccessibleRole::Presentation);
    let weak = Rc::downgrade(&ui);
    backdrop.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.send(Input::Cancel);
        }
    });
    overlay.set_child(Some(&backdrop));

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = Rc::downgrade(&ui);
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        let Some(ui) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        let input = match key {
            gdk::Key::Escape => Input::Cancel,
            gdk::Key::Left | gdk::Key::ISO_Left_Tab => Input::Move(-1),
            gdk::Key::Tab if modifiers.contains(gdk::ModifierType::SHIFT_MASK) => Input::Move(-1),
            gdk::Key::Right | gdk::Key::Tab => Input::Move(1),
            gdk::Key::Up => Input::Move(-3),
            gdk::Key::Down => Input::Move(3),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::space => Input::Activate,
            _ => return glib::Propagation::Proceed,
        };
        ui.send(input);
        glib::Propagation::Stop
    });
    window.add_controller(keys);

    ui.refresh();
    let weak = Rc::downgrade(&ui);
    glib::spawn_future_local(async move {
        let available = can_hibernate().await;
        if let Some(ui) = weak.upgrade() {
            ui.state.borrow_mut().can_hibernate = available;
            ui.refresh();
        }
    });
    window.connect_destroy(move |_| {
        let _keep_alive = &ui;
    });
    fade.add_tick_callback(move |fade, _| {
        fade.set_reveal_child(true);
        panel.set_focusable(true);
        panel.grab_focus();
        glib::ControlFlow::Break
    });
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
    let (width, height) = monitor.as_ref().map_or((680, 460), |monitor| {
        let bounds = monitor.geometry();
        (
            (bounds.width() - 32).clamp(1, 680),
            (bounds.height() - 32).clamp(1, 460),
        )
    });
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .decorated(false)
        .title("Energía y sesión · CristOS")
        .build();
    window.add_css_class("power-window");
    window.init_layer_shell();
    window.set_namespace(Some(NAMESPACE));
    window.set_monitor(monitor.as_ref());
    window.set_layer(Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.set_exclusive_zone(-1);
    for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
        window.set_anchor(edge, true);
    }
    appearance::install(&window);
    let overlay = gtk::Overlay::new();
    window.set_child(Some(&overlay));
    build(&window, &overlay, width, height);
    window.present();
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.cristos.PowerRust")
        .build();
    app.connect_activate(show);
    app.run()
}
