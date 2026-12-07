use crate::artwork::{self, Artwork};
use crate::service::{self, Action, Entry, Snapshot};
use crate::{box_area, button, icon, left, report_error};
use gtk::{glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Duration,
};

#[derive(Clone, Debug)]
enum Request {
    Clear,
    Dismiss(u32),
    Action(u32, String),
}

pub fn visible_actions(entry: &Entry) -> Vec<&Action> {
    if entry.live {
        entry.actions.iter().collect()
    } else {
        Vec::new()
    }
}

fn notification_text(text: &str, lines: i32, class: &str) -> gtk::Label {
    let label = left(text, class);
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_max_width_chars(44);
    label.set_lines(lines);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_use_markup(false);
    label
}

struct Notifications {
    window: glib::WeakRef<gtk::ApplicationWindow>,
    widget: gtk::ScrolledWindow,
    content: gtk::Box,
    list: gtk::Box,
    count: gtk::Label,
    dnd: gtk::ToggleButton,
    notice: gtk::Label,
    empty: gtk::Box,
    fallback: gtk::Button,
    clear: gtk::Button,
    client: Option<service::Client>,
    last: RefCell<Option<Snapshot>>,
    cards: RefCell<HashMap<u32, gtk::Box>>,
    active: Cell<bool>,
    opened: Cell<bool>,
    busy: Cell<bool>,
    pending: Cell<bool>,
    restoring: Cell<bool>,
    timer: RefCell<Option<glib::SourceId>>,
}

impl Notifications {
    fn execute(self: &Rc<Self>, button: &gtk::Button, request: Request) {
        let Some(client) = self.client.clone() else {
            report_error(
                &self.notice,
                "El servicio de notificaciones no está disponible.",
                "",
            );
            return;
        };
        button.set_sensitive(false);
        let this = self.clone();
        let button = button.clone();
        glib::spawn_future_local(async move {
            let outcome = match request {
                Request::Clear => client.clear().await,
                Request::Dismiss(id) => client.dismiss(id).await,
                Request::Action(id, identifier) => match client.action(id, &identifier).await {
                    Ok(true) => Ok(()),
                    Ok(false) => Err("Esta acción ya no está disponible.".to_owned()),
                    Err(error) => Err(error),
                },
            };
            match outcome {
                Ok(()) => this.notice.set_visible(false),
                Err(error) => report_error(&this.notice, "No se pudo actualizar el aviso.", &error),
            }
            button.set_sensitive(true);
            if this.active.get() {
                this.refresh();
            }
        });
    }

    fn card(self: &Rc<Self>, entry: &Entry) -> gtk::Box {
        use gtk::Orientation::{Horizontal, Vertical};

        let card = box_area(Vertical, 6, "notification-card");
        let header = box_area(Horizontal, 6, "");
        let theme = gtk::IconTheme::for_display(&card.display());
        if let Some(picture) = artwork::resolve(
            &entry.image,
            &entry.icon,
            &entry.desktop_entry,
            &theme,
        )
        .map(|art| match art {
            Artwork::File(path) => gtk::Image::from_file(path),
            Artwork::Icon(name) => gtk::Image::from_icon_name(&name),
        }) {
            picture.set_pixel_size(24);
            header.append(&picture);
        }
        let app = notification_text(&entry.app, 1, "accent");
        app.set_hexpand(true);
        header.append(&app);
        header.append(&left(&entry.time, "muted"));
        let dismiss = button("✕", "notification-dismiss");
        dismiss.set_tooltip_text(Some("Descartar aviso"));
        header.append(&dismiss);
        card.append(&header);
        card.append(&notification_text(&entry.title, 2, "strong"));
        if !entry.body.is_empty() {
            card.append(&notification_text(&entry.body, 4, "notification-body"));
        }
        dismiss.connect_clicked({
            let this = Rc::downgrade(self);
            let id = entry.id;
            move |button| {
                if let Some(this) = this.upgrade() {
                    this.execute(button, Request::Dismiss(id));
                }
            }
        });

        let actions = visible_actions(entry);
        if !actions.is_empty() {
            let row = gtk::FlowBox::builder()
                .column_spacing(6)
                .row_spacing(4)
                .selection_mode(gtk::SelectionMode::None)
                .build();
            for action in actions {
                let trigger = button(&action.text, "notification-action");
                if let Some(label) = trigger.child().and_downcast::<gtk::Label>() {
                    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    label.set_max_width_chars(29);
                }
                trigger.connect_clicked({
                    let this = Rc::downgrade(self);
                    let identifier = action.identifier.clone();
                    let id = entry.id;
                    move |button| {
                        if let Some(this) = this.upgrade() {
                            this.execute(button, Request::Action(id, identifier.clone()));
                        }
                    }
                });
                row.insert(&trigger, -1);
            }
            card.append(&row);
        }
        card
    }

    fn render_list(self: &Rc<Self>, entries: &[Entry]) {
        let scroll = self.widget.vadjustment();
        let current = scroll.value();
        let anchor = if current > 1.0 {
            self.cards
                .borrow()
                .iter()
                .filter_map(|(&id, card)| {
                    let bounds = card.compute_bounds(&self.content)?;
                    let start = f64::from(bounds.y());
                    (start + f64::from(bounds.height()) > current).then_some((id, start))
                })
                .filter(|(id, _)| entries.iter().any(|entry| entry.id == *id))
                .min_by(|(_, a), (_, b)| a.total_cmp(b))
        } else {
            None
        };
        let mut cards = self.cards.borrow_mut();
        let previous = self.last.borrow();
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let mut groups: Vec<(&str, Vec<&Entry>)> = Vec::new();
        for entry in entries {
            if let Some((_, group)) = groups.iter_mut().find(|(app, _)| *app == entry.app) {
                group.push(entry);
            } else {
                groups.push((&entry.app, vec![entry]));
            }
        }
        let mut new_cards = HashMap::new();
        for (app, entries) in groups {
            self.list.append(&notification_text(app, 1, "muted"));
            for entry in entries {
                let unchanged = previous
                    .as_ref()
                    .is_some_and(|old| old.entries.iter().any(|candidate| candidate == entry));
                let card = if unchanged {
                    cards.remove(&entry.id).unwrap_or_else(|| self.card(entry))
                } else {
                    self.card(entry)
                };
                self.list.append(&card);
                new_cards.insert(entry.id, card);
            }
        }
        *cards = new_cards;
        if let Some((id, old_y)) = anchor
            && let Some(card) = cards.get(&id)
        {
            let card = card.downgrade();
            let content = self.content.downgrade();
            let next_frame = Cell::new(false);
            self.list.add_tick_callback(move |_, _| {
                if !next_frame.replace(true) {
                    return glib::ControlFlow::Continue;
                }
                if (scroll.value() - current).abs() <= 1.0
                    && let (Some(card), Some(content)) = (card.upgrade(), content.upgrade())
                    && let Some(bounds) = card.compute_bounds(&content)
                {
                    scroll.set_value(current + f64::from(bounds.y()) - old_y);
                }
                glib::ControlFlow::Break
            });
        }
    }

    fn apply(self: &Rc<Self>, result: Result<Snapshot, String>) {
        let snapshot = match result {
            Ok(snapshot) => snapshot,
            Err(_) => {
                self.count.set_text("Historial no disponible");
                self.fallback.set_visible(true);
                self.clear.set_sensitive(false);
                self.dnd.set_sensitive(false);
                self.empty.set_visible(false);
                self.list.set_visible(false);
                return;
            }
        };
        let count = snapshot.entries.len();
        self.count.set_text(&format!(
            "{count} {}",
            if count == 1 {
                "notificación"
            } else {
                "notificaciones"
            }
        ));
        self.restoring.set(true);
        self.dnd.set_active(snapshot.dnd);
        self.restoring.set(false);
        self.dnd.set_sensitive(true);
        self.fallback.set_visible(false);
        self.clear.set_sensitive(count > 0);
        self.empty.set_visible(count == 0);
        self.list.set_visible(count > 0);
        if self
            .last
            .borrow()
            .as_ref()
            .is_none_or(|old| old.entries != snapshot.entries)
        {
            self.render_list(&snapshot.entries);
        }
        self.last.replace(Some(snapshot));
    }

    fn refresh(self: &Rc<Self>) {
        if self.busy.replace(true) {
            self.pending.set(true);
            return;
        }
        let this = self.clone();
        // Let an in-flight snapshot or release finish after the window closes.
        let hold = self
            .window
            .upgrade()
            .and_then(|window| window.application())
            .map(|app| app.hold());
        glib::spawn_future_local(async move {
            let _hold = hold;
            loop {
                this.pending.set(false);
                if this.active.get() {
                    this.opened.set(true);
                    let result = match &this.client {
                        Some(client) => client.snapshot(3_000).await,
                        None => Err("El servicio de notificaciones no está disponible.".into()),
                    };
                    if this.active.get() {
                        this.apply(result);
                    }
                } else if this.opened.replace(false) {
                    if let Some(client) = &this.client {
                        let _ = client.snapshot(0).await;
                    }
                }
                if !this.pending.get() {
                    break;
                }
            }
            this.busy.set(false);
        });
    }
}

pub struct NotificationsPage(Rc<Notifications>);

impl NotificationsPage {
    pub fn new(window: &gtk::ApplicationWindow) -> Self {
        use gtk::Orientation::{Horizontal, Vertical};

        let content = box_area(Vertical, 10, "");
        let header = box_area(Horizontal, 8, "");
        let count = left("Cargando avisos…", "muted");
        count.set_hexpand(true);
        header.append(&count);
        let dnd = gtk::ToggleButton::with_label("No molestar");
        dnd.add_css_class("notification-dnd");
        dnd.set_tooltip_text(Some("Silenciar las burbujas y guardar los avisos"));
        dnd.set_cursor_from_name(Some("pointer"));
        dnd.set_sensitive(false);
        header.append(&dnd);
        let clear = button("Limpiar", "notification-clear");
        clear.set_sensitive(false);
        header.append(&clear);
        content.append(&header);

        let list = box_area(Vertical, 8, "");
        content.append(&list);
        let empty = box_area(Vertical, 3, "notification-empty");
        let bell = icon("󰂚");
        bell.add_css_class("accent");
        empty.append(&bell);
        empty.append(&crate::label("Todo al día", "strong"));
        empty.append(&crate::label("Tus notificaciones aparecerán aquí", "muted"));
        empty.set_visible(false);
        content.append(&empty);
        let fallback = button("Reintentar", "notification-clear");
        fallback.set_visible(false);
        content.append(&fallback);
        let notice = left("", "notice");
        notice.set_wrap(true);
        notice.set_visible(false);
        content.append(&notice);

        let widget = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&content)
            .build();
        let page = Rc::new(Notifications {
            window: window.downgrade(),
            widget,
            content,
            list,
            count,
            dnd,
            notice,
            empty,
            fallback,
            clear,
            client: service::Client::new().ok(),
            last: RefCell::default(),
            cards: RefCell::default(),
            active: Cell::new(false),
            opened: Cell::new(false),
            busy: Cell::new(false),
            pending: Cell::new(false),
            restoring: Cell::new(false),
            timer: RefCell::default(),
        });
        page.clear.connect_clicked({
            let page = Rc::downgrade(&page);
            move |button| {
                if let Some(page) = page.upgrade() {
                    page.execute(button, Request::Clear);
                }
            }
        });
        page.fallback.connect_clicked({
            let page = Rc::downgrade(&page);
            move |_| {
                if let Some(page) = page.upgrade() {
                    page.notice.set_visible(false);
                    page.refresh();
                }
            }
        });
        page.dnd.connect_toggled({
            let page = Rc::downgrade(&page);
            move |button| {
                let Some(page) = page.upgrade() else { return };
                if page.restoring.get() {
                    return;
                }
                let desired = button.is_active();
                let Some(client) = page.client.clone() else {
                    page.restoring.set(true);
                    button.set_active(!desired);
                    page.restoring.set(false);
                    report_error(
                        &page.notice,
                        "El servicio de notificaciones no está disponible.",
                        "",
                    );
                    return;
                };
                button.set_sensitive(false);
                let button = button.clone();
                glib::spawn_future_local(async move {
                    match client.toggle_dnd().await {
                        Ok(()) => {
                            page.notice.set_visible(false);
                            if page.active.get() {
                                page.refresh();
                            }
                        }
                        Err(error) => {
                            page.restoring.set(true);
                            button.set_active(!desired);
                            page.restoring.set(false);
                            report_error(&page.notice, "No se pudo cambiar «No molestar».", &error);
                        }
                    }
                    button.set_sensitive(true);
                });
            }
        });
        Self(page)
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.0.widget
    }

    pub fn set_active(&self, active: bool) {
        if self.0.active.replace(active) == active {
            return;
        }
        if active {
            let page = Rc::downgrade(&self.0);
            let timer = glib::timeout_add_local(Duration::from_secs(1), move || {
                let Some(page) = page.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                page.refresh();
                glib::ControlFlow::Continue
            });
            self.0.timer.replace(Some(timer));
        } else if let Some(timer) = self.0.timer.borrow_mut().take() {
            timer.remove();
        }
        self.0.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_with_action() -> Entry {
        Entry {
            id: 1,
            app: "Aplicación".into(),
            icon: String::new(),
            image: String::new(),
            desktop_entry: String::new(),
            title: "Aviso".into(),
            body: String::new(),
            time: "20:24".into(),
            actions: vec![Action {
                identifier: "abrir".into(),
                text: "Abrir".into(),
            }],
            live: true,
        }
    }

    #[gtk::test]
    fn snapshot_failure_offers_retry() {
        let window = gtk::ApplicationWindow::builder().build();
        let view = NotificationsPage::new(&window);
        view.0.apply(Err("sin servicio".into()));
        assert!(view.0.fallback.is_visible());
        assert_eq!(view.0.fallback.label().as_deref(), Some("Reintentar"));
        view.0.apply(Ok(Snapshot {
            dnd: false,
            entries: Vec::new(),
        }));
        assert!(!view.0.fallback.is_visible());
        assert!(view.0.empty.is_visible());
    }

    #[test]
    fn actions_are_hidden_for_closed_entries() {
        let mut entry = entry_with_action();
        entry.live = false;
        assert!(visible_actions(&entry).is_empty());
        entry.live = true;
        assert_eq!(visible_actions(&entry).len(), 1);
    }

    #[gtk::test]
    fn unsupported_image_uses_application_icon() {
        let display = gtk::gdk::Display::default().unwrap();
        let theme = gtk::IconTheme::for_display(&display);
        assert_eq!(
            artwork::resolve("image://quickshell/test", "dialog-information", "", &theme),
            Some(artwork::Artwork::Icon("dialog-information".into())),
        );
        assert_eq!(
            artwork::resolve("https://example.invalid/image.png", "", "", &theme),
            Some(artwork::Artwork::Icon(
                "application-x-executable-symbolic".into()
            )),
        );
    }

    #[gtk::test]
    fn legacy_desktop_id_resolves_through_the_desktop_file() {
        let display = gtk::gdk::Display::default().unwrap();
        let theme = gtk::IconTheme::for_display(&display);
        let entry = Entry {
            icon: "vesktop".into(),
            ..Entry::default()
        };
        match artwork::resolve(&entry.image, &entry.icon, &entry.desktop_entry, &theme) {
            Some(artwork::Artwork::Icon(name)) => {
                assert_ne!(name, "application-x-executable-symbolic")
            }
            other => panic!("se esperaba un icono del tema, llegó {other:?}"),
        }
    }

    #[gtk::test]
    fn titles_are_plain_text() {
        let title = notification_text("<b>Aviso</b>", 2, "strong");
        assert_eq!(title.text(), "<b>Aviso</b>");
        assert!(!title.uses_markup());
    }
}
