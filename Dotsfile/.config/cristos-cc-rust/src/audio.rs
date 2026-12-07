use crate::{
    Command, argv, box_area, connect_slider, connect_toggle, icon, left, report_error, run, scale,
    slider_heading,
};
use gtk::{gdk, gio, glib, prelude::*};
use serde::Deserialize;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

#[derive(Deserialize)]
struct Snapshot {
    ok: bool,
    #[serde(default)]
    routes: Vec<Route>,
    #[serde(default)]
    sinks: Vec<Sink>,
    #[serde(default)]
    streams: Vec<Stream>,
}

#[derive(Deserialize)]
struct Route {
    name: String,
    port: String,
    description: String,
    active: bool,
}

#[derive(Deserialize)]
struct Sink {
    index: u32,
    name: String,
    description: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stream {
    stream_id: u32,
    app: String,
    title: String,
    volume: u32,
    muted: bool,
    sink_id: u32,
    paused: bool,
}

fn mixer_command(helper: &Path, args: &[&str]) -> Command {
    let mut command = argv(&["timeout", "3", "python3"]);
    command.push(helper.as_os_str().to_owned());
    command.extend(argv(args));
    command
}

pub async fn master_volume() -> Option<(f64, bool)> {
    let output = run(argv(&[
        "timeout",
        "2",
        "wpctl",
        "get-volume",
        "@DEFAULT_AUDIO_SINK@",
    ]))
    .await
    .ok()?;
    let volume = output
        .strip_prefix("Volume: ")?
        .split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()?;
    Some(((volume * 100.0).round(), output.contains("[MUTED]")))
}

struct Volume {
    root: gtk::Box,
    scale: gtk::Scale,
    mute: gtk::ToggleButton,
    mute_signal: glib::SignalHandlerId,
    editing: Rc<Cell<bool>>,
    writing: Rc<Cell<bool>>,
}

impl Volume {
    fn new(
        name: &str,
        mute_command: Command,
        volume_command: impl Fn(u32) -> Command + 'static,
        status: &gtk::Label,
    ) -> Self {
        let root = box_area(gtk::Orientation::Vertical, 4, "");
        let value = left("—", "muted");
        let volume_icon = icon("󰕾");
        let row = slider_heading(&volume_icon, name, &value);
        let muted = left("Silenciado", "muted");
        muted.set_visible(false);
        row.append(&muted);
        let mute = gtk::ToggleButton::new();
        mute.add_css_class("mute");
        mute.set_cursor_from_name(Some("pointer"));
        mute.set_tooltip_text(Some("Silenciar"));
        mute.update_property(&[gtk::accessible::Property::Label(&format!(
            "Silenciar: {name}"
        ))]);
        mute.set_child(Some(&icon("󰝟")));
        row.append(&mute);
        root.append(&row);

        let scale = scale(name);
        scale.connect_value_changed({
            let value = value.clone();
            move |scale| value.set_text(&format!("{:.0}%", scale.value()))
        });
        value.set_text("0%");
        mute.connect_toggled(move |mute| {
            let active = mute.is_active();
            volume_icon.set_text(if active { "󰖁" } else { "󰕾" });
            muted.set_visible(active);
            value.set_visible(!active);
        });
        root.append(&scale);
        let mute_signal = connect_toggle(&mute, mute_command, status);
        let writing = connect_slider(&scale, volume_command, 110, status);

        let editing = Rc::new(Cell::new(false));
        let input = gtk::EventControllerLegacy::new();
        input.set_propagation_phase(gtk::PropagationPhase::Capture);
        input.connect_event({
            let editing = editing.clone();
            move |_, event| {
                match event.event_type() {
                    gdk::EventType::ButtonPress | gdk::EventType::TouchBegin => editing.set(true),
                    gdk::EventType::ButtonRelease
                    | gdk::EventType::TouchEnd
                    | gdk::EventType::TouchCancel
                    | gdk::EventType::GrabBroken => editing.set(false),
                    _ => {}
                }
                glib::Propagation::Proceed
            }
        });
        scale.add_controller(input);
        scale.connect_unmap({
            let editing = editing.clone();
            move |_| editing.set(false)
        });
        Self {
            root,
            scale,
            mute,
            mute_signal,
            editing,
            writing,
        }
    }

    fn update(&self, volume: f64, muted: bool) {
        if !self.editing.get() && !self.writing.get() {
            self.scale.set_value(volume);
        }
        if self.mute.is_sensitive() {
            self.mute.block_signal(&self.mute_signal);
            self.mute.set_active(muted);
            self.mute.unblock_signal(&self.mute_signal);
        }
    }
}

#[derive(Clone, PartialEq)]
struct OutputChoice {
    name: String,
    glyph: &'static str,
    command: Command,
}

impl OutputChoice {
    fn new(name: &str, device: &str, port: &str, command: Command) -> Self {
        let description = name.to_lowercase();
        let glyph = if device.starts_with("bluez_") {
            "󰂯"
        } else if port.contains("hdmi") || device.contains("hdmi") {
            "󰍹"
        } else if port.contains("headphone")
            || description.contains("auricular")
            || description.contains("headphone")
            || description.contains("headset")
        {
            "󰋋"
        } else {
            "󰓃"
        };
        Self {
            name: name.into(),
            glyph,
            command,
        }
    }
}

fn output_factory(menu: bool) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_bind(move |_, object| {
        let item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("output list item");
        let Some(value) = item.item().and_downcast::<glib::BoxedAnyObject>() else {
            return;
        };
        let choice = value.borrow::<OutputChoice>();
        let row = box_area(
            gtk::Orientation::Horizontal,
            9,
            if menu {
                "output-option"
            } else {
                "output-current"
            },
        );
        let glyph = gtk::Label::builder()
            .label(choice.glyph)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        glyph.add_css_class("glyph");
        glyph.add_css_class("output-icon");
        row.append(&glyph);
        let name = left(&choice.name, "output-name");
        name.set_hexpand(true);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_max_width_chars(34);
        row.append(&name);
        if menu {
            let check = gtk::Label::builder()
                .label("✓")
                .accessible_role(gtk::AccessibleRole::Presentation)
                .build();
            check.add_css_class("output-check");
            item.bind_property("selected", &check, "visible")
                .sync_create()
                .build();
            row.append(&check);
        }
        item.set_accessible_label(&choice.name);
        item.set_child(Some(&row));
    });
    factory.connect_unbind(|_, object| {
        let item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("output list item");
        item.set_child(None::<&gtk::Widget>);
    });
    factory
}

struct Output {
    select: gtk::DropDown,
    choices: RefCell<Vec<OutputChoice>>,
    updating: Rc<Cell<bool>>,
    busy: Rc<Cell<bool>>,
}

impl Output {
    fn new(title: &str, status: &gtk::Label) -> Self {
        let select = gtk::DropDown::builder().build();
        select.add_css_class("cc-output");
        select.set_sensitive(false);
        select.update_property(&[gtk::accessible::Property::Label(title)]);
        select.set_factory(Some(&output_factory(false)));
        select.set_list_factory(Some(&output_factory(true)));
        let updating = Rc::new(Cell::new(false));
        let busy = Rc::new(Cell::new(false));
        select.connect_selected_notify({
            let updating = updating.clone();
            let busy = busy.clone();
            let status = status.clone();
            move |select| {
                if updating.get() || busy.get() {
                    return;
                }
                let Some(item) = select
                    .selected_item()
                    .and_downcast::<glib::BoxedAnyObject>()
                else {
                    return;
                };
                let command = item.borrow::<OutputChoice>().command.clone();
                busy.set(true);
                select.set_sensitive(false);
                let busy = busy.clone();
                let status = status.clone();
                glib::spawn_future_local(async move {
                    if let Err(error) = run(command).await {
                        report_error(&status, "No se pudo cambiar la salida.", &error);
                    } else {
                        status.set_visible(false);
                    }
                    busy.set(false);
                });
            }
        });
        Self {
            select,
            choices: RefCell::default(),
            updating,
            busy,
        }
    }

    fn update(&self, choices: Vec<OutputChoice>, selected: Option<usize>) {
        if self.busy.get() {
            return;
        }
        self.updating.set(true);
        if *self.choices.borrow() != choices {
            let model = gio::ListStore::new::<glib::BoxedAnyObject>();
            for choice in &choices {
                model.append(&glib::BoxedAnyObject::new(choice.clone()));
            }
            self.select.set_model(Some(&model));
            *self.choices.borrow_mut() = choices;
        }
        self.select.set_selected(
            selected
                .map(|index| index as u32)
                .unwrap_or(gtk::INVALID_LIST_POSITION),
        );
        let choices = self.choices.borrow();
        self.select.set_sensitive(!choices.is_empty());
        self.select
            .set_tooltip_text(Some(match selected.and_then(|index| choices.get(index)) {
                Some(choice) => &choice.name,
                None if choices.is_empty() => "No hay salidas disponibles",
                None => "Sin salida seleccionada",
            }));
        self.updating.set(false);
    }
}

struct StreamRow {
    root: gtk::Box,
    title: gtk::Label,
    volume: Volume,
    output: Output,
}

impl StreamRow {
    fn new(stream: &Stream, helper: &Path, status: &gtk::Label) -> Self {
        let root = box_area(gtk::Orientation::Vertical, 6, "cc-sliders");
        let id = stream.stream_id.to_string();
        let volume = Volume::new(
            &stream.app,
            mixer_command(helper, &["mute", &id]),
            {
                let helper = helper.to_owned();
                move |value| mixer_command(&helper, &["volume", &id, &value.to_string()])
            },
            status,
        );
        let title = left("", "muted");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let output = Output::new(&format!("Salida de {}", stream.app), status);
        root.append(&volume.root);
        root.append(&title);
        root.append(&output.select);
        Self {
            root,
            title,
            volume,
            output,
        }
    }

    fn update(&self, stream: &Stream, sinks: &[Sink], helper: &Path) {
        let caption = match (stream.paused, stream.title.is_empty()) {
            (true, true) => "Pausado".into(),
            (true, false) => format!("{} · pausado", stream.title),
            _ => stream.title.clone(),
        };
        self.title.set_text(&caption);
        self.title.set_visible(!caption.is_empty());
        self.volume.update(f64::from(stream.volume), stream.muted);
        let id = stream.stream_id.to_string();
        self.output.update(
            sinks
                .iter()
                .map(|sink| {
                    OutputChoice::new(
                        &sink.description,
                        &sink.name,
                        "",
                        mixer_command(helper, &["move", &id, &sink.index.to_string()]),
                    )
                })
                .collect(),
            sinks.iter().position(|sink| sink.index == stream.sink_id),
        );
    }
}

pub struct MixerPage(Rc<Mixer>);

struct Mixer {
    widget: gtk::ScrolledWindow,
    list: gtk::Box,
    rows: RefCell<BTreeMap<u32, StreamRow>>,
    message: gtk::Label,
    count: gtk::Label,
    status: gtk::Label,
    helper: PathBuf,
    master: Volume,
    routes: Output,
    generation: Cell<u64>,
}

impl Mixer {
    fn apply_snapshot(&self, snapshot: Snapshot) {
        if !snapshot.ok {
            self.routes.update(Vec::new(), None);
            self.list.set_sensitive(false);
            self.list.set_visible(false);
            self.count.set_text("");
            self.message
                .set_text("No se pudo conectar al servicio de audio.");
            self.message.set_visible(true);
            return;
        }
        let selected = snapshot.routes.iter().position(|route| route.active);
        let routes = snapshot
            .routes
            .iter()
            .map(|route| {
                let mut args = vec!["default", route.name.as_str()];
                if !route.port.is_empty() {
                    args.push(&route.port);
                }
                OutputChoice::new(
                    &route.description,
                    &route.name,
                    &route.port,
                    mixer_command(&self.helper, &args),
                )
            })
            .collect();
        self.routes.update(routes, selected);

        let mut rows = self.rows.borrow_mut();
        rows.retain(|id, row| {
            let keep = snapshot
                .streams
                .iter()
                .any(|stream| stream.stream_id == *id);
            if !keep {
                self.list.remove(&row.root);
            }
            keep
        });
        let mut previous = None;
        for stream in &snapshot.streams {
            let row = rows.entry(stream.stream_id).or_insert_with(|| {
                let row = StreamRow::new(stream, &self.helper, &self.status);
                self.list.append(&row.root);
                row
            });
            row.update(stream, &snapshot.sinks, &self.helper);
            self.list.reorder_child_after(&row.root, previous.as_ref());
            previous = Some(row.root.clone());
        }
        let count = rows.len();
        self.count.set_text(&format!(
            "{count} {}",
            if count == 1 { "flujo" } else { "flujos" }
        ));
        self.list.set_sensitive(true);
        self.list.set_visible(count > 0);
        self.message
            .set_text("No hay aplicaciones reproduciendo audio.");
        self.message.set_visible(count == 0);
    }
}

impl MixerPage {
    pub fn new(config: &Path) -> Self {
        let content = box_area(gtk::Orientation::Vertical, 10, "");
        let status = left("", "notice");
        status.set_wrap(true);
        status.set_visible(false);
        let master = Volume::new(
            "Volumen general",
            argv(&["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]),
            |value| {
                argv(&[
                    "wpctl",
                    "set-volume",
                    "@DEFAULT_AUDIO_SINK@",
                    &format!("{value}%"),
                ])
            },
            &status,
        );
        master.root.set_sensitive(false);
        let routes = Output::new("Salida de audio predeterminada", &status);
        let master_card = box_area(gtk::Orientation::Vertical, 4, "cc-sliders");
        master_card.append(&master.root);
        master_card.append(&left("Salida general", "muted"));
        master_card.append(&routes.select);
        content.append(&master_card);
        let heading = box_area(gtk::Orientation::Horizontal, 8, "");
        let applications = left("Aplicaciones", "strong");
        applications.set_hexpand(true);
        heading.append(&applications);
        let count = left("", "muted");
        heading.append(&count);
        content.append(&heading);
        let message = left("Cargando audio…", "muted");
        message.set_wrap(true);
        content.append(&message);
        let list = box_area(gtk::Orientation::Vertical, 10, "");
        content.append(&list);
        content.append(&status);
        let widget = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&content)
            .build();
        Self(Rc::new(Mixer {
            widget,
            list,
            rows: RefCell::default(),
            message,
            count,
            status,
            helper: config.join("quickshell/cristos-cc/audio-mixer.py"),
            master,
            routes,
            generation: Cell::new(0),
        }))
    }

    pub fn widget(&self) -> &gtk::ScrolledWindow {
        &self.0.widget
    }

    pub fn set_active(&self, active: bool) {
        let generation = self.0.generation.get() + 1;
        self.0.generation.set(generation);
        if !active {
            return;
        }
        let mixer = Rc::downgrade(&self.0);
        glib::spawn_future_local(async move {
            while let Some(mixer) = mixer.upgrade() {
                if mixer.generation.get() != generation {
                    break;
                }
                let master = master_volume().await;
                if mixer.generation.get() != generation {
                    break;
                }
                if let Some((volume, muted)) = master {
                    mixer.master.root.set_sensitive(true);
                    mixer.master.update(volume, muted);
                } else {
                    mixer.master.root.set_sensitive(false);
                }
                let snapshot = run(mixer_command(&mixer.helper, &[]))
                    .await
                    .ok()
                    .and_then(|data| serde_json::from_str(&data).ok())
                    .unwrap_or(Snapshot {
                        ok: false,
                        routes: Vec::new(),
                        sinks: Vec::new(),
                        streams: Vec::new(),
                    });
                if mixer.generation.get() != generation {
                    break;
                }
                mixer.apply_snapshot(snapshot);
                drop(mixer);
                glib::timeout_future(Duration::from_millis(1200)).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(ids: &[u32]) -> Snapshot {
        let streams: Vec<_> = ids
            .iter()
            .map(|id| {
                serde_json::json!({
                    "streamId": id, "app": "Prueba", "title": "", "volume": 37,
                    "muted": false, "sinkId": 5, "sinkName": "Prueba", "paused": false
                })
            })
            .collect();
        serde_json::from_value(serde_json::json!({
            "ok": true, "sinks": [], "routes": [], "streams": streams
        }))
        .unwrap()
    }

    #[gtk::test]
    fn flow_keeps_its_widget_during_refresh() {
        let mixer = MixerPage::new(Path::new("/unused"));
        mixer.0.apply_snapshot(snapshot(&[7, 8]));
        let row = mixer.0.rows.borrow()[&8].volume.scale.clone();
        row.set_value(42.0);
        mixer.0.rows.borrow()[&8].volume.editing.set(true);
        mixer.0.apply_snapshot(snapshot(&[8, 9]));
        let rows = mixer.0.rows.borrow();
        assert!(!rows.contains_key(&7));
        assert!(rows.contains_key(&9));
        assert_eq!(rows[&8].volume.scale, row);
        assert_eq!(row.value(), 42.0);
    }

    #[gtk::test]
    fn output_selector_keeps_the_active_route_in_its_custom_list() {
        let mixer = MixerPage::new(Path::new("/unused"));
        let mut state = snapshot(&[]);
        state.routes = serde_json::from_value(serde_json::json!([
            {"name": "alsa_output.hdmi", "port": "hdmi-output-0",
             "description": "HDMI", "active": false},
            {"name": "alsa_output.analog", "port": "analog-output-headphones",
             "description": "Auriculares", "active": true}
        ]))
        .unwrap();
        mixer.0.apply_snapshot(state);
        let select = &mixer.0.routes.select;
        assert!(
            select.list_factory().is_some(),
            "falta la lista de dispositivos personalizada"
        );
        assert_eq!(select.selected(), 1);
        assert_eq!(select.model().unwrap().n_items(), 2);
    }

    #[gtk::test]
    fn distinguishes_empty_audio_from_unavailable_audio() {
        let mixer = MixerPage::new(Path::new("/unused"));
        mixer.0.apply_snapshot(snapshot(&[]));
        assert!(mixer.0.message.text().contains("No hay aplicaciones"));
        assert!(!mixer.0.routes.select.is_sensitive());
        let mut unavailable = snapshot(&[]);
        unavailable.ok = false;
        mixer.0.apply_snapshot(unavailable);
        assert!(mixer.0.message.text().contains("No se pudo conectar"));
    }
}
