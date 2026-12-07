use gtk::{gio, glib, prelude::*};
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Palette {
    background: String,
    on_surface: String,
    on_surface_variant: String,
    primary: String,
}

fn stylesheet(path: &Path) -> Option<String> {
    let palette: Palette = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let mut style = String::new();
    for (key, value) in [
        ("launcher_bg", palette.background),
        ("launcher_fg", palette.on_surface),
        ("launcher_muted", palette.on_surface_variant),
        ("launcher_accent", palette.primary),
    ] {
        let hex = value.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        style.push_str(&format!("@define-color {key} {value};\n"));
    }
    style.push_str(include_str!("launcher.css"));
    Some(style)
}

pub fn install(window: &gtk::ApplicationWindow) {
    let path = glib::home_dir().join(".config/cristos/theme/colors.json");
    let provider = gtk::CssProvider::new();
    let style = stylesheet(&path);
    provider.load_from_string(style.as_deref().unwrap_or(concat!(
        "@define-color launcher_bg #1a110f;\n",
        "@define-color launcher_fg #f1dfdb;\n",
        "@define-color launcher_muted #d8c2bd;\n",
        "@define-color launcher_accent #ffb4a3;\n",
        include_str!("launcher.css"),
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

    let Some(parent) = path.parent() else { return };
    let Ok(watch) = gio::File::for_path(parent)
        .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
    else {
        return;
    };
    watch.connect_changed(move |_, from, to, _| {
        if (from.path().as_ref() == Some(&path)
            || to.and_then(gio::File::path).as_ref() == Some(&path))
            && let Some(style) = stylesheet(&path)
        {
            provider.load_from_string(&style);
        }
    });
    window.connect_destroy(move |_| {
        watch.cancel();
    });
}
