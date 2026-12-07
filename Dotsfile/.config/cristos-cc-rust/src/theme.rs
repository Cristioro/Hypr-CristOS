use gtk::{gio, prelude::*};
use serde_json::Value;
use std::{fs, path::Path};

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
    css.push_str(include_str!("panel.css"));
    css
}

pub fn install(window: &gtk::ApplicationWindow, path: &Path) {
    let provider = gtk::CssProvider::new();
    let colors = palette(path).unwrap_or_else(|| {
        COLORS
            .iter()
            .map(|(_, value)| (*value).to_owned())
            .collect()
    });
    provider.load_from_string(&stylesheet(&colors));
    let display = WidgetExt::display(window);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    window.connect_destroy({
        let provider = provider.clone();
        move |_| gtk::style_context_remove_provider_for_display(&display, &provider)
    });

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
    window.connect_destroy(move |_| {
        monitor.cancel();
    });
}
