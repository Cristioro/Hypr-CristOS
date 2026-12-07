use gtk::glib;
use serde::Deserialize;
use std::{
    ffi::{OsStr, OsString},
    fs,
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Deserialize)]
pub struct Config {
    pub wallpaper_path: PathBuf,
    pub cache_path: PathBuf,
    pub legacy_cache_path: Option<PathBuf>,
    pub number_of_pictures: usize,
    pub height: i32,
    pub x_factor: f64,
    pub keep_open: bool,
}

impl Config {
    pub fn load(backend: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let output = Command::new(backend).arg("config").output()?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr)
                .trim()
                .to_owned()
                .into());
        }
        Ok(serde_json::from_slice(&output.stdout)?)
    }

    pub fn entries(&self) -> Result<Vec<PathBuf>, std::io::Error> {
        let output = Command::new("find")
            .arg("-L")
            .arg(&self.wallpaper_path)
            .args(["-type", "f", "-printf", "%P\\0"])
            .output()?;
        if !output.status.success() && !output.stderr.is_empty() {
            eprintln!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        let mut entries: Vec<_> = output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
            .map(|entry| PathBuf::from(OsString::from_vec(entry.to_vec())))
            .filter(|entry| {
                entry
                    .extension()
                    .and_then(OsStr::to_str)
                    .is_some_and(|suffix| {
                        matches!(
                            suffix.to_ascii_lowercase().as_str(),
                            "jpg" | "jpeg" | "png" | "webp" | "gif"
                        )
                    })
            })
            .collect();
        entries.sort_by_cached_key(|entry| {
            glib::CollationKey::from(entry.to_string_lossy().to_lowercase())
        });
        Ok(entries)
    }

    pub fn selected(&self, entries: &[PathBuf], backend: &Path) -> usize {
        let output = match Command::new(backend).arg("current").output() {
            Ok(output) if output.status.success() => output,
            _ => return 0,
        };
        let mut raw = output.stdout;
        if raw.last() == Some(&b'\n') {
            raw.pop();
        }
        let path = PathBuf::from(OsString::from_vec(raw));
        if let Ok(relative) = path.strip_prefix(&self.wallpaper_path)
            && let Some(index) = entries.iter().position(|entry| entry == relative)
        {
            return index;
        }
        let Ok(target) = fs::canonicalize(path) else {
            return 0;
        };
        entries
            .iter()
            .position(|entry| {
                fs::canonicalize(self.wallpaper_path.join(entry)).is_ok_and(|path| path == target)
            })
            .unwrap_or(0)
    }

    pub fn thumbnail(&self, relative: &Path) -> Option<PathBuf> {
        let current = self.cache_path.join(relative);
        if current.is_file() {
            return Some(current);
        }
        self.legacy_cache_path
            .as_ref()
            .map(|root| root.join(relative))
            .filter(|path| path.is_file())
    }
}
