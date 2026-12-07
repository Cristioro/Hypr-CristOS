use gio_unix::DesktopAppInfo;
use gtk::{gio, glib, prelude::*};

pub struct Entry {
    app: DesktopAppInfo,
    search: String,
}

pub fn list() -> Vec<Entry> {
    catalog(gio::AppInfo::all())
}

fn catalog(apps: impl IntoIterator<Item = gio::AppInfo>) -> Vec<Entry> {
    let mut entries: Vec<_> = apps
        .into_iter()
        .filter_map(|app| app.downcast::<DesktopAppInfo>().ok())
        .filter(|app| app.should_show() && !app.name().is_empty())
        .map(|app| {
            let mut search = format!(
                "{} {} {} {}",
                app.name(),
                app.generic_name().unwrap_or_default(),
                app.description().unwrap_or_default(),
                app.id().unwrap_or_default(),
            );
            for keyword in app.keywords() {
                search.push(' ');
                search.push_str(&keyword);
            }
            Entry {
                app,
                search: search.to_lowercase(),
            }
        })
        .collect();
    entries.sort_by_cached_key(|entry| glib::CollationKey::from(entry.app.name()));
    entries
}

pub fn matching(entries: &[Entry], query: &str) -> Vec<DesktopAppInfo> {
    let query = query.to_lowercase();
    entries
        .iter()
        .filter(|entry| {
            query
                .split_whitespace()
                .all(|word| entry.search.contains(word))
        })
        .map(|entry| entry.app.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{catalog, matching};
    use gio_unix::DesktopAppInfo;
    use gtk::{gio, prelude::*};

    fn entry(name: &str, extra: &str) -> gio::AppInfo {
        let keyfile = gtk::glib::KeyFile::new();
        keyfile
            .load_from_data(
                &format!("[Desktop Entry]\nType=Application\nName={name}\nExec=/bin/true\n{extra}"),
                gtk::glib::KeyFileFlags::NONE,
            )
            .unwrap();
        DesktopAppInfo::from_keyfile(&keyfile).unwrap().upcast()
    }

    #[test]
    fn matches_all_words_across_metadata_and_ignores_hidden_apps() {
        let entries = catalog([
            entry(
                "Zeta",
                "GenericName=Grabador\nKeywords=audio;mezcla;\nComment=En vivo\n",
            ),
            entry("Alba", "Comment=Grabador audio\nKeywords=mezcla;\n"),
            entry("Oculta", "NoDisplay=true\nComment=Grabador audio mezcla\n"),
            entry("Ágata", "Comment=Audio y mezcla\n"),
        ]);
        let matches = matching(&entries, "GRABADOR   mezcla audio");
        let names: Vec<_> = matches.iter().map(|app| app.name().to_string()).collect();
        assert_eq!(names, ["Alba", "Zeta"]);
        assert_eq!(matching(&entries, "ÁGATA").len(), 1);
        assert!(matching(&entries, "inexistente").is_empty());
        assert_eq!(matching(&entries, " ").len(), 3);
    }
}
