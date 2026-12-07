use crate::{
    icon,
    model::{Action, Entry},
};
use gtk::{glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{
    cell::{Cell, RefCell},
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

pub fn expiry_delay(ms: u64) -> Option<Duration> {
    (ms != 0).then(|| Duration::from_millis(ms))
}

pub fn visible_actions(entry: &Entry) -> Vec<&Action> {
    entry
        .actions
        .iter()
        .filter(|action| action.identifier != "default" && !action.identifier.is_empty())
        .take(2)
        .collect()
}

fn icon_for(entry: &Entry, theme: &gtk::IconTheme) -> Option<gtk::Image> {
    match icon::resolve(&entry.image, &entry.icon, &entry.desktop_entry, theme)? {
        icon::Artwork::File(path) => Some(gtk::Image::from_file(path)),
        icon::Artwork::Icon(name) => Some(gtk::Image::from_icon_name(&name)),
    }
}

fn caption(text: &str, class: &str, lines: i32) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_max_width_chars(47);
    label.set_lines(lines);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_use_markup(false);
    label
}

fn default_action(entry: &Entry) -> Option<&Action> {
    entry
        .actions
        .iter()
        .find(|action| action.identifier == "default")
}

pub fn build_card(
    entry: &Entry,
    on_action: Rc<dyn Fn(u32, &str)>,
    on_close: Rc<dyn Fn(u32)>,
    theme: &gtk::IconTheme,
) -> gtk::Box {
    use gtk::Orientation::{Horizontal, Vertical};

    let card = gtk::Box::new(Vertical, 6);
    card.add_css_class("cristos-toast");
    let header = gtk::Box::new(Horizontal, 8);
    if let Some(picture) = icon_for(entry, theme) {
        picture.add_css_class("app-icon");
        picture.set_pixel_size(24);
        header.append(&picture);
    }

    let app = caption(&entry.app, "app", 1);
    app.set_hexpand(true);
    header.append(&app);
    header.append(&caption(&entry.time, "time", 1));
    let close = gtk::Button::with_label("✕");
    close.add_css_class("close");
    close.set_tooltip_text(Some("Cerrar aviso"));
    close.set_cursor_from_name(Some("pointer"));
    close.connect_clicked({
        let on_close = on_close.clone();
        let id = entry.id;
        move |_| on_close(id)
    });
    header.append(&close);
    card.append(&header);

    let title = caption(&entry.title, "title", 2);
    title.set_widget_name("title");
    card.append(&title);
    let body = (!entry.body.is_empty()).then(|| {
        let body = caption(&entry.body, "body", 4);
        body.set_widget_name("body");
        card.append(&body);
        body
    });

    let id = entry.id;
    let default = default_action(entry).cloned();
    for label in std::iter::once(&title).chain(body.as_ref()) {
        if default.is_some() {
            label.add_css_class("clickable");
        }
        let click = gtk::GestureClick::new();
        click.connect_released({
            let on_action = on_action.clone();
            let on_close = on_close.clone();
            let default = default.clone();
            move |_, _, _, _| match &default {
                Some(action) => on_action(id, &action.identifier),
                None => on_close(id),
            }
        });
        label.add_controller(click);
    }

    let actions = visible_actions(entry);
    if !actions.is_empty() {
        let row = gtk::Box::new(Horizontal, 6);
        for action in actions {
            let trigger = gtk::Button::with_label(&action.text);
            trigger.add_css_class("action");
            trigger.set_cursor_from_name(Some("pointer"));
            if let Some(label) = trigger.child().and_downcast::<gtk::Label>() {
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_max_width_chars(24);
            }
            trigger.connect_clicked({
                let on_action = on_action.clone();
                let identifier = action.identifier.clone();
                move |_| on_action(id, &identifier)
            });
            row.append(&trigger);
        }
        card.append(&row);
    }
    card
}

type ActionCallback = Rc<dyn Fn(u32, &str)>;
type CloseCallback = Rc<dyn Fn(u32, u32)>;

pub struct Toast {
    app: gtk::Application,
    window: RefCell<Option<gtk::Window>>,
    id: Cell<u32>,
    generation: Cell<u64>,
    deadline: Cell<Option<Instant>>,
    paused_left: Cell<Option<Duration>>,
    expiry: RefCell<Option<glib::SourceId>>,
    pending: RefCell<Option<glib::SourceId>>,
    on_action: ActionCallback,
    on_close: CloseCallback,
}

impl Toast {
    pub fn new(
        app: gtk::Application,
        palette: &Path,
        on_action: ActionCallback,
        on_close: CloseCallback,
    ) -> Result<Rc<Self>, glib::Error> {
        if !gtk::is_initialized() {
            gtk::init()
                .map_err(|error| glib::Error::new(glib::FileError::Failed, &error.to_string()))?;
        }
        if !gtk4_layer_shell::is_supported() {
            return Err(glib::Error::new(
                glib::FileError::Failed,
                "El compositor no ofrece capas Wayland.",
            ));
        }
        let display = crate::theme::display()?;
        crate::theme::install(&display, palette);
        Ok(Rc::new(Self {
            app,
            window: RefCell::new(None),
            id: Cell::new(0),
            generation: Cell::new(0),
            deadline: Cell::new(None),
            paused_left: Cell::new(None),
            expiry: RefCell::new(None),
            pending: RefCell::new(None),
            on_action,
            on_close,
        }))
    }

    fn build_window(&self) -> gtk::Window {
        let window = gtk::Window::builder()
            .title("CristOS · Aviso")
            .decorated(false)
            .resizable(false)
            .build();
        window.add_css_class("cristos-window");
        window.init_layer_shell();
        window.set_namespace(Some("cristos-toasts"));
        window.set_layer(Layer::Overlay);
        window.set_keyboard_mode(KeyboardMode::None);
        window.set_exclusive_zone(-1);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Right, true);
        window.set_margin(Edge::Top, 52);
        window.set_margin(Edge::Right, 12);
        window.set_default_size(390, -1);
        self.app.add_window(&window);
        window
    }

    pub fn current_id(&self) -> u32 {
        self.id.get()
    }

    pub fn show(self: &Rc<Self>, entry: &Entry, timeout_ms: u64) {
        self.cancel();
        self.clear_window();
        self.id.set(entry.id);
        self.paused_left.set(None);
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        if let Some(source) = self.pending.borrow_mut().take() {
            source.remove();
        }

        let entry = entry.clone();
        let weak = Rc::downgrade(self);
        let source = glib::timeout_add_local_once(Duration::from_millis(60), move || {
            if let Some(toast) = weak.upgrade() {
                toast.pending.borrow_mut().take();
                if toast.generation.get() == generation {
                    toast.present(&entry, timeout_ms);
                }
            }
        });
        *self.pending.borrow_mut() = Some(source);
    }

    fn present(self: &Rc<Self>, entry: &Entry, timeout_ms: u64) {
        let window = self.build_window();
        let on_action = self.on_action.clone();
        let on_close = Rc::new({
            let on_close = self.on_close.clone();
            move |id| on_close(id, 2)
        });
        let theme = gtk::IconTheme::for_display(&WidgetExt::display(&window));
        let card = build_card(entry, on_action, on_close, &theme);

        let motion = gtk::EventControllerMotion::new();
        motion.connect_enter({
            let weak = Rc::downgrade(self);
            move |_, _, _| {
                if let Some(toast) = weak.upgrade() {
                    toast.pause();
                }
            }
        });
        motion.connect_leave({
            let weak = Rc::downgrade(self);
            move |_| {
                if let Some(toast) = weak.upgrade() {
                    toast.resume();
                }
            }
        });
        card.add_controller(motion);

        window.set_child(Some(&card));
        window.present();
        *self.window.borrow_mut() = Some(window);
        self.arm(timeout_ms);
    }

    pub fn hide(&self) {
        self.generation.set(self.generation.get() + 1);
        if let Some(source) = self.pending.borrow_mut().take() {
            source.remove();
        }
        self.cancel();
        self.paused_left.set(None);
        self.clear_window();
    }

    fn clear_window(&self) {
        if let Some(window) = self.window.borrow_mut().take() {
            window.destroy();
        }
    }

    fn arm(self: &Rc<Self>, timeout_ms: u64) {
        let Some(delay) = expiry_delay(timeout_ms) else {
            self.deadline.set(None);
            return;
        };
        self.deadline.set(Some(Instant::now() + delay));
        let weak = Rc::downgrade(self);
        let id = self.id.get();
        let source = glib::timeout_add_local_once(delay, move || {
            if let Some(toast) = weak.upgrade() {
                toast.expiry.borrow_mut().take();
                toast.deadline.set(None);
                toast.clear_window();
                (toast.on_close)(id, 1);
            }
        });
        *self.expiry.borrow_mut() = Some(source);
    }

    fn cancel(&self) {
        if let Some(source) = self.expiry.borrow_mut().take() {
            source.remove();
        }
        self.deadline.set(None);
    }

    fn pause(self: &Rc<Self>) {
        let Some(deadline) = self.deadline.get() else {
            return;
        };
        if self.paused_left.get().is_some() {
            return;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        self.cancel();
        self.paused_left.set(Some(left));
    }

    fn resume(self: &Rc<Self>) {
        let Some(left) = self.paused_left.take() else {
            return;
        };
        let millis = u64::try_from(left.as_millis()).unwrap_or(u64::MAX);
        self.arm(millis.max(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(identifier: &str, text: &str) -> Action {
        Action {
            identifier: identifier.into(),
            text: text.into(),
        }
    }

    fn entry(title: &str) -> Entry {
        Entry {
            id: 1,
            app: "Aplicación".into(),
            title: title.into(),
            body: "Cuerpo".into(),
            time: "20:24".into(),
            live: true,
            ..Entry::default()
        }
    }

    fn find_image(widget: &gtk::Widget) -> Option<gtk::Image> {
        if let Some(image) = widget.downcast_ref::<gtk::Image>() {
            return Some(image.clone());
        }
        let mut child = widget.first_child();
        while let Some(widget) = child {
            if let Some(found) = find_image(&widget) {
                return Some(found);
            }
            child = widget.next_sibling();
        }
        None
    }

    fn test_theme() -> gtk::IconTheme {
        gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap())
    }

    fn find_label(widget: &gtk::Widget, name: &str) -> Option<gtk::Label> {
        if let Some(label) = widget.downcast_ref::<gtk::Label>()
            && label.widget_name() == name
        {
            return Some(label.clone());
        }
        let mut child = widget.first_child();
        while let Some(widget) = child {
            if let Some(found) = find_label(&widget, name) {
                return Some(found);
            }
            child = widget.next_sibling();
        }
        None
    }

    #[gtk::test]
    fn card_keeps_titles_as_plain_text() {
        let entry = entry("<b>Aviso</b>");
        let card = build_card(
            &entry,
            Rc::new(|_, _| {}),
            Rc::new(|_| {}),
            &gtk::IconTheme::new(),
        );
        let label = find_label(card.upcast_ref(), "title").unwrap();
        assert_eq!(label.text(), "<b>Aviso</b>");
        assert!(!label.uses_markup());
    }

    #[gtk::test]
    fn card_omits_the_image_when_the_notice_has_no_icon() {
        let card = build_card(
            &entry("sin icono"),
            Rc::new(|_, _| {}),
            Rc::new(|_| {}),
            &test_theme(),
        );
        assert!(find_image(card.upcast_ref()).is_none());
    }

    #[gtk::test]
    fn card_draws_the_resolved_icon_at_twenty_four_pixels() {
        let mut con_icono = entry("con icono");
        con_icono.icon = "application-x-executable-symbolic".into();
        let card = build_card(
            &con_icono,
            Rc::new(|_, _| {}),
            Rc::new(|_| {}),
            &test_theme(),
        );
        let image = find_image(card.upcast_ref()).expect("icono");
        assert_eq!(image.pixel_size(), 24);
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
        let shown: Vec<_> = visible_actions(&entry)
            .iter()
            .map(|action| action.identifier.as_str())
            .collect();
        assert_eq!(shown, vec!["uno", "dos"]);
    }

    #[test]
    fn expiry_delay_is_none_for_persistent_notifications() {
        assert_eq!(expiry_delay(0), None);
        assert_eq!(expiry_delay(4_500), Some(Duration::from_millis(4_500)));
    }
}
