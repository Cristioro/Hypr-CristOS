use gtk::{gio, glib, prelude::*};
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Palette {
    background: String,
    surface_high: String,
    on_surface: String,
    on_surface_variant: String,
    primary: String,
    error: String,
}

fn stylesheet(path: &Path) -> Option<String> {
    let palette: Palette = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let mut css = String::new();
    for (key, value) in [
        ("power_bg", palette.background),
        ("power_surface", palette.surface_high),
        ("power_fg", palette.on_surface),
        ("power_muted", palette.on_surface_variant),
        ("power_accent", palette.primary),
        ("power_error", palette.error),
    ] {
        let hex = value.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        css.push_str(&format!("@define-color {key} {value};\n"));
    }
    css.push_str(include_str!("power.css"));
    Some(css)
}

pub fn install(window: &gtk::ApplicationWindow) {
    let path = glib::home_dir().join(".config/cristos/theme/colors.json");
    let provider = gtk::CssProvider::new();
    let css = stylesheet(&path);
    provider.load_from_string(css.as_deref().unwrap_or(concat!(
        "@define-color power_bg #111318;\n",
        "@define-color power_surface #282a2f;\n",
        "@define-color power_fg #e1e2e9;\n",
        "@define-color power_muted #c3c6cf;\n",
        "@define-color power_accent #a6c8ff;\n",
        "@define-color power_error #ffb4ab;\n",
        include_str!("power.css"),
    )));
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
    let Some(directory) = path.parent() else {
        return;
    };
    let Ok(watch) = gio::File::for_path(directory)
        .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
    else {
        return;
    };
    watch.connect_changed(move |_, from, to, _| {
        if (from.path().as_ref() == Some(&path)
            || to.and_then(gio::File::path).as_ref() == Some(&path))
            && let Some(css) = stylesheet(&path)
        {
            provider.load_from_string(&css);
        }
    });
    window.connect_destroy(move |_| {
        watch.cancel();
    });
}
