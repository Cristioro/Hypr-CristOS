use gtk::glib;
use std::{
    env,
    path::{Path, PathBuf},
};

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
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    if let Some(root) = data_home {
        dirs.push(root.join("applications"));
    }
    let data_dirs = env::var_os("XDG_DATA_DIRS")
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cristos-notifyd-icon-{name}-{}", std::process::id()));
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
}
