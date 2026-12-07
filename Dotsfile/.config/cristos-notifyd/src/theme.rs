use gtk::gio::prelude::*;
use gtk::{gdk, gio, glib};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    fs,
    path::Path,
};

const COLORS: [(&str, &str); 9] = [
    ("background", "#1a110f"),
    ("surface", "#271d1b"),
    ("surfaceHigh", "#322825"),
    ("onSurface", "#f1dfdb"),
    ("onSurfaceVariant", "#d8c2bd"),
    ("primary", "#ffb4a3"),
    ("primaryContainer", "#733426"),
    ("onPrimaryContainer", "#ffdad2"),
    ("outlineVariant", "#534340"),
];

thread_local! {
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
    static MONITOR: RefCell<Option<gio::FileMonitor>> = const { RefCell::new(None) };
}

fn palette(path: &Path) -> Option<Vec<String>> {
    let data: Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    COLORS
        .iter()
        .map(|(key, _)| {
            let value = data[*key].as_str()?.strip_prefix('#')?;
            (value.len() == 6 && value.bytes().all(|c| c.is_ascii_hexdigit()))
                .then(|| format!("#{value}"))
        })
        .collect()
}

fn stylesheet(colors: &[impl AsRef<str>]) -> String {
    let mut css = String::from(".cristos-window {\n");
    for ((key, _), value) in COLORS.iter().zip(colors) {
        css.push_str(&format!("  --cc-{key}: {};\n", value.as_ref()));
    }
    css.push_str("}\n");
    css.push_str(include_str!("style.css"));
    css
}

fn loaded(path: &Path) -> String {
    let colors = palette(path).unwrap_or_else(|| {
        COLORS
            .iter()
            .map(|(_, value)| (*value).to_owned())
            .collect()
    });
    stylesheet(&colors)
}

pub fn install(display: &gdk::Display, path: &Path) {
    INSTALLED.with(|installed| {
        if installed.replace(true) {
            return;
        }
        let provider = gtk::CssProvider::new();
        provider.load_from_string(&loaded(path));
        gtk::style_context_add_provider_for_display(
            display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );

        let Some(parent) = path.parent() else { return };
        let Ok(monitor) = gio::File::for_path(parent)
            .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
        else {
            return;
        };
        let path = path.to_owned();
        monitor.connect_changed(move |_, file, other, _| {
            if (file.path().as_ref() == Some(&path)
                || other.and_then(gio::File::path).as_ref() == Some(&path))
                && let Some(colors) = palette(&path)
            {
                provider.load_from_string(&stylesheet(&colors));
            }
        });
        MONITOR.with(|slot| *slot.borrow_mut() = Some(monitor));
    });
}

pub fn display() -> Result<gdk::Display, glib::Error> {
    gdk::Display::default()
        .ok_or_else(|| glib::Error::new(glib::FileError::Failed, "No hay un display gráfico."))
}
