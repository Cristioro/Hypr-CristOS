use gtk::{gio, glib, prelude::*};
use std::{
    env,
    path::{Path, PathBuf},
};

const GENERIC_ICON: &str = "application-x-executable-symbolic";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Artwork {
    File(PathBuf),
    Icon(String),
}

fn icon_in_desktop(path: &Path) -> Option<String> {
    let key = glib::KeyFile::new();
    key.load_from_file(path, glib::KeyFileFlags::NONE).ok()?;
    let icon = key.string("Desktop Entry", "Icon").ok()?;
    let icon = icon.trim();
    (!icon.is_empty()).then(|| icon.to_owned())
}

fn app_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let data_home = env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    if let Some(root) = data_home {
        dirs.push(root.join("applications"));
    }
    let data_dirs = env::var_os("XDG_DATA_DIRS")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for root in env::split_paths(&data_dirs) {
        if !root.as_os_str().is_empty() {
            dirs.push(root.join("applications"));
        }
    }
    dirs
}

pub fn desktop_icon_in(app_dirs: &[PathBuf], desktop_id: &str) -> Option<String> {
    let id = desktop_id.trim();
    let id = id.strip_suffix(".desktop").unwrap_or(id);
    if id.is_empty() {
        return None;
    }
    let file = format!("{id}.desktop");
    app_dirs
        .iter()
        .map(|dir| dir.join(&file))
        .find_map(|path| icon_in_desktop(&path))
}

pub fn desktop_icon(desktop_id: &str) -> Option<String> {
    desktop_icon_in(&app_dirs(), desktop_id.trim())
}

fn local_file(value: &str) -> Option<PathBuf> {
    if value.is_empty() {
        return None;
    }
    let path = if value.starts_with("file://") {
        gio::File::for_uri(value).path()?
    } else {
        Path::new(value).to_owned()
    };
    (path.is_absolute() && path.is_file()).then_some(path)
}

pub fn resolve(
    image: &str,
    icon: &str,
    desktop_entry: &str,
    theme: &gtk::IconTheme,
) -> Option<Artwork> {
    resolve_with(image, icon, desktop_entry, theme, desktop_icon)
}

fn resolve_with(
    image: &str,
    icon: &str,
    desktop_entry: &str,
    theme: &gtk::IconTheme,
    lookup: impl Fn(&str) -> Option<String>,
) -> Option<Artwork> {
    let image = image.trim();
    let icon = icon.trim();
    let desktop_entry = desktop_entry.trim();

    if let Some(path) = local_file(image).or_else(|| local_file(icon)) {
        return Some(Artwork::File(path));
    }
    if !image.is_empty() && theme.has_icon(image) {
        return Some(Artwork::Icon(image.to_owned()));
    }
    let icon_name = icon.strip_suffix(".desktop").unwrap_or(icon);
    if !icon_name.is_empty() && theme.has_icon(icon_name) {
        return Some(Artwork::Icon(icon_name.to_owned()));
    }
    for id in [icon_name, desktop_entry] {
        if id.is_empty() {
            continue;
        }
        if let Some(value) = lookup(id) {
            if let Some(path) = local_file(&value) {
                return Some(Artwork::File(path));
            }
            if theme.has_icon(&value) {
                return Some(Artwork::Icon(value));
            }
        }
    }
    let had_input = !image.is_empty() || !icon.is_empty() || !desktop_entry.is_empty();
    had_input.then(|| Artwork::Icon(GENERIC_ICON.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cristos-cc-artwork-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn desktop_icon_in_reads_icon_key_from_first_match() {
        let root = temp_dir("desktop-uno");
        let apps = root.join("applications");
        fs::create_dir_all(&apps).unwrap();
        fs::write(
            apps.join("foo.desktop"),
            "[Desktop Entry]\nName=Foo\nIcon=foo-real\n",
        )
        .unwrap();
        assert_eq!(
            desktop_icon_in(&[apps.clone()], "foo").as_deref(),
            Some("foo-real")
        );
        assert_eq!(
            desktop_icon_in(&[apps], "foo.desktop").as_deref(),
            Some("foo-real")
        );
        assert_eq!(desktop_icon_in(&[], "foo"), None);
        assert_eq!(
            desktop_icon_in(&[root.join("applications")], "no-existe"),
            None
        );
    }

    fn temp_file(name: &str) -> PathBuf {
        let root = temp_dir(&format!("archivo-{name}"));
        let file = root.join(name);
        fs::write(&file, b"\x89PNG").unwrap();
        file
    }

    fn test_theme() -> gtk::IconTheme {
        gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap())
    }

    #[gtk::test]
    fn resolve_prefers_file_then_image_then_icon() {
        let theme = test_theme();
        let file = temp_file("icono.png");
        assert_eq!(
            resolve(&file.to_string_lossy(), "", "", &theme),
            Some(Artwork::File(file.clone()))
        );
        assert_eq!(
            resolve(&format!("file://{}", file.display()), "", "", &theme),
            Some(Artwork::File(file.clone()))
        );
        assert_eq!(
            resolve("application-x-executable-symbolic", "otro", "", &theme),
            Some(Artwork::Icon(
                "application-x-executable-symbolic".into()
            ))
        );
        let conflicting = temp_file("conflicto.png");
        assert_eq!(
            resolve(
                "application-x-executable-symbolic",
                &conflicting.to_string_lossy(),
                "",
                &theme
            ),
            Some(Artwork::File(conflicting))
        );
    }

    #[test]
    fn desktop_icon_accepts_an_absolute_desktop_file() {
        let root = temp_dir("desktop-ruta");
        let file = root.join("bar.desktop");
        fs::write(&file, "[Desktop Entry]\nIcon=bar-real\n").unwrap();
        assert_eq!(
            desktop_icon(file.to_str().unwrap()).as_deref(),
            Some("bar-real")
        );
    }

    #[gtk::test]
    fn resolve_accepts_an_icon_file_from_the_desktop_entry() {
        let theme = test_theme();
        let file = temp_file("desktop.png");
        let lookup = |id: &str| (id == "bar").then(|| file.to_string_lossy().into_owned());
        assert_eq!(
            resolve_with("", "bar", "", &theme, lookup),
            Some(Artwork::File(file))
        );
    }

    #[gtk::test]
    fn legacy_desktop_id_resolves_through_the_desktop_file() {
        let theme = test_theme();
        let root = temp_dir("desktop-id");
        let apps = root.join("applications");
        fs::create_dir_all(&apps).unwrap();
        let icon_file = temp_file("desktop-id.png");
        fs::write(
            apps.join("cristos-test-app.desktop"),
            format!(
                "[Desktop Entry]\nName=CristOS Test\nIcon={}\n",
                icon_file.display()
            ),
        )
        .unwrap();
        assert_eq!(
            resolve_with("", "cristos-test-app", "", &theme, |id| desktop_icon_in(
                &[apps.clone()],
                id
            )),
            Some(Artwork::File(icon_file))
        );
    }

    #[gtk::test]
    fn resolve_uses_desktop_entry_as_fallback() {
        let theme = test_theme();
        let lookup =
            |id: &str| (id == "vesktop").then(|| "application-x-executable-symbolic".to_owned());
        assert_eq!(
            resolve_with("", "vesktop", "", &theme, lookup),
            Some(Artwork::Icon(
                "application-x-executable-symbolic".into()
            ))
        );
        assert_eq!(
            resolve_with("", "", "vesktop", &theme, lookup),
            Some(Artwork::Icon(
                "application-x-executable-symbolic".into()
            ))
        );
    }

    #[gtk::test]
    fn resolve_hides_icon_only_when_there_were_no_hints() {
        let theme = test_theme();
        assert_eq!(resolve("", "", "", &theme), None);
        assert_eq!(
            resolve("https://example.invalid/x.png", "", "", &theme),
            Some(Artwork::Icon(
                "application-x-executable-symbolic".into()
            ))
        );
    }

    #[gtk::test]
    fn resolve_falls_back_to_the_generic_icon_without_the_theme() {
        let theme = gtk::IconTheme::new();
        assert_eq!(
            resolve("algo", "", "", &theme),
            Some(Artwork::Icon(GENERIC_ICON.into()))
        );
    }
}
