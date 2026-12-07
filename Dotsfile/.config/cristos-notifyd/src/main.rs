use cristos_notifyd::{
    dbus,
    model::{Entry, Incoming, Store},
    toast::Toast,
};
use gtk::{gio, glib, prelude::*};
use std::{cell::RefCell, env, path::PathBuf, rc::Rc};

const BUS_NAME: &str = "org.freedesktop.Notifications";
const OBJECT: &str = "/org/freedesktop/Notifications";
const PRIVATE_PATH: &str = "/org/cristos/Notifications";
const PRIVATE_IFACE: &str = "org.cristos.Notifications";

struct Service {
    bus: gio::DBusConnection,
    store: Store,
    toast: Option<Rc<Toast>>,
}

impl Service {
    fn save(&self) {
        if let Err(error) = self.store.save() {
            eprintln!("No se pudo guardar el estado: {error}");
        }
    }

    fn emit_closed(&self, id: u32, reason: u32) {
        if let Err(error) = self.bus.emit_signal(
            None,
            OBJECT,
            BUS_NAME,
            "NotificationClosed",
            Some(&(id, reason).to_variant()),
        ) {
            eprintln!("No se pudo emitir NotificationClosed: {error}");
        }
    }

    fn emit_action(&self, id: u32, identifier: &str) {
        if let Err(error) = self.bus.emit_signal(
            None,
            OBJECT,
            BUS_NAME,
            "ActionInvoked",
            Some(&(id, identifier).to_variant()),
        ) {
            eprintln!("No se pudo emitir ActionInvoked: {error}");
        }
    }

    fn notify(&mut self, args: &glib::Variant) -> u32 {
        let hints = dbus::parse_hints(&args.child_value(6));
        let icon = args.child_get::<String>(2);
        let mut input = Incoming {
            app: dbus::clean_text(&args.child_get::<String>(0), 200),
            icon: dbus::clean_text(&icon, 400),
            image: dbus::clean_text(hints.image_path.as_deref().unwrap_or_default(), 1_000),
            title: dbus::clean_text(&args.child_get::<String>(3), 4_000),
            body: dbus::clean_text(&args.child_get::<String>(4), 4_000),
            time: now(),
            actions: dbus::parse_actions(&args.child_value(5)),
            replaces_id: args.child_get(1),
            transient: hints.transient,
        };
        if input.icon.is_empty() {
            input.icon = dbus::clean_text(hints.desktop_entry.as_deref().unwrap_or_default(), 400);
        }
        let accepted = self.store.notify(input);
        for id in accepted.evicted {
            self.hide_toast(id);
            self.emit_closed(id, 1);
        }
        if !self.store.dnd && !self.store.watching() {
            self.show_toast(&accepted.entry, dbus::timeout_ms(args.child_get(7)));
        }
        self.save();
        accepted.id
    }

    fn show_toast(&self, entry: &Entry, timeout_ms: u64) {
        if let Some(toast) = &self.toast {
            toast.show(entry, timeout_ms);
        }
    }

    fn hide_toast(&self, id: u32) {
        if let Some(toast) = &self.toast
            && toast.current_id() == id
        {
            toast.hide();
        }
    }

    fn close(&mut self, id: u32, reason: u32) {
        self.hide_toast(id);
        if self.store.close(id) {
            self.emit_closed(id, reason);
        }
        self.save();
    }

    fn dismiss(&mut self, id: u32, reason: u32) {
        self.hide_toast(id);
        if self.store.dismiss(id) {
            self.emit_closed(id, reason);
        }
        self.save();
    }

    fn clear(&mut self) {
        for id in self.store.clear() {
            self.emit_closed(id, 2);
        }
        if let Some(toast) = &self.toast {
            toast.hide();
        }
        self.save();
    }

    fn action(&mut self, id: u32, identifier: &str) -> bool {
        if !self.store.action(id, identifier) {
            return false;
        }
        self.hide_toast(id);
        self.emit_action(id, identifier);
        self.store.close(id);
        self.emit_closed(id, 2);
        self.save();
        true
    }

    fn toggle_dnd(&mut self) -> bool {
        let dnd = self.store.toggle_dnd();
        if dnd && let Some(toast) = &self.toast {
            toast.hide();
        }
        self.save();
        dnd
    }

    fn snapshot(&mut self, lease_ms: u32) -> String {
        if lease_ms > 0
            && !self.store.watching()
            && let Some(toast) = &self.toast
        {
            toast.hide();
        }
        let json = self.store.snapshot(u64::from(lease_ms));
        self.save();
        json
    }
}

fn now() -> String {
    glib::DateTime::now_local()
        .and_then(|time| time.format("%H:%M"))
        .map(|time| time.to_string())
        .unwrap_or_default()
}

fn state_dir() -> PathBuf {
    env::var_os("CRISTOS_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::var_os("XDG_STATE_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .unwrap_or_else(|| glib::home_dir().join(".local/state"))
                .join("cristos-notifications")
        })
}

fn main() -> glib::ExitCode {
    match run() {
        Ok(()) => glib::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("cristos-notifyd: {error}");
            glib::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
    let state = Rc::new(RefCell::new(Service {
        bus: bus.clone(),
        store: Store::load(state_dir()),
        toast: None,
    }));

    let headless = env::var("CRISTOS_HEADLESS").is_ok_and(|value| value == "1");
    let mut application = None;
    let mut _hold = None;
    if !headless {
        let app = gtk::Application::builder()
            .application_id("org.cristos.Notifyd")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        _hold = Some(app.hold());
        app.connect_activate(|_| {});
        let palette = glib::home_dir().join(".config/cristos/theme/colors.json");
        let toast = Toast::new(
            app.clone(),
            &palette,
            Rc::new({
                let state = Rc::downgrade(&state);
                move |id, identifier| {
                    if let Some(state) = state.upgrade() {
                        state.borrow_mut().action(id, identifier);
                    }
                }
            }),
            Rc::new({
                let state = Rc::downgrade(&state);
                move |id, reason| {
                    if let Some(state) = state.upgrade() {
                        state.borrow_mut().close(id, reason);
                    }
                }
            }),
        )?;
        state.borrow_mut().toast = Some(toast);
        application = Some(app);
    }

    let node = gio::DBusNodeInfo::for_xml(dbus::xml())?;
    let standard = node
        .lookup_interface(BUS_NAME)
        .expect("interfaz de notificaciones");
    let private = node
        .lookup_interface(PRIVATE_IFACE)
        .expect("interfaz privada");

    bus.register_object(OBJECT, &standard)
        .method_call({
            let state = state.clone();
            move |_, _, _, _, method, args, reply| match method {
                "GetCapabilities" => reply.return_value(Some(
                    &(vec!["body", "actions", "icon-static"],).to_variant(),
                )),
                "GetServerInformation" => {
                    reply.return_value(Some(&("CristOS", "CristOS", "1.0", "1.2").to_variant()))
                }
                "Notify" => {
                    let id = state.borrow_mut().notify(&args);
                    reply.return_value(Some(&(id,).to_variant()));
                }
                "CloseNotification" => {
                    state.borrow_mut().close(args.child_get(0), 3);
                    reply.return_value(None);
                }
                _ => reply.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", method),
            }
        })
        .build()?;

    bus.register_object(PRIVATE_PATH, &private)
        .method_call({
            let state = state.clone();
            move |_, _, _, _, method, args, reply| match method {
                "Snapshot" => {
                    let json = state.borrow_mut().snapshot(args.child_get(0));
                    reply.return_value(Some(&(json,).to_variant()));
                }
                "ToggleDnd" => {
                    state.borrow_mut().toggle_dnd();
                    reply.return_value(None);
                }
                "Clear" => {
                    state.borrow_mut().clear();
                    reply.return_value(None);
                }
                "Dismiss" => {
                    let id = args.child_get(0);
                    state.borrow_mut().dismiss(id, 2);
                    reply.return_value(None);
                }
                "Action" => {
                    let id = args.child_get(0);
                    let identifier = args.child_get::<String>(1);
                    let invoked = state.borrow_mut().action(id, &identifier);
                    reply.return_value(Some(&(invoked,).to_variant()));
                }
                _ => reply.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", method),
            }
        })
        .build()?;

    for name in [BUS_NAME, PRIVATE_IFACE] {
        let reply = bus.call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            Some(&(name, 4u32).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            2_000,
            gio::Cancellable::NONE,
        )?;
        let result = reply.child_get::<u32>(0);
        if result != 1 {
            return Err(format!("el nombre {name} ya está ocupado (código {result})").into());
        }
    }
    state.borrow().save();

    match application {
        Some(app) => {
            app.run();
        }
        None => {
            glib::MainLoop::new(None, false).run();
        }
    }
    Ok(())
}
