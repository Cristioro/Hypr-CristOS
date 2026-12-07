use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize)]
struct StateFile {
    version: u32,
    dnd: bool,
    unread: u32,
    entries: Vec<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub identifier: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u32,
    pub app: String,
    pub icon: String,
    pub image: String,
    #[serde(default)]
    pub desktop_entry: String,
    pub title: String,
    pub body: String,
    pub time: String,
    #[serde(default)]
    pub actions: Vec<Action>,
    #[serde(default)]
    pub live: bool,
    #[serde(skip)]
    pub transient: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Incoming {
    pub app: String,
    pub icon: String,
    pub image: String,
    pub desktop_entry: String,
    pub title: String,
    pub body: String,
    pub time: String,
    pub actions: Vec<Action>,
    pub replaces_id: u32,
    pub transient: bool,
}

#[derive(Clone, Debug)]
pub struct Accepted {
    pub id: u32,
    pub replaced: bool,
    pub transient: bool,
    pub entry: Entry,
    pub evicted: Vec<u32>,
}

pub struct Store {
    entries: Vec<Entry>,
    next_id: u32,
    pub dnd: bool,
    pub unread: u32,
    dir: Option<PathBuf>,
    watching_until: Option<Instant>,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

impl Store {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_id: 0,
            dnd: false,
            unread: 0,
            dir: None,
            watching_until: None,
        }
    }

    pub fn watching(&self) -> bool {
        self.watching_until
            .is_some_and(|until| Instant::now() < until)
    }

    pub fn toggle_dnd(&mut self) -> bool {
        self.dnd = !self.dnd;
        self.dnd
    }

    pub fn snapshot(&mut self, lease_ms: u64) -> String {
        if lease_ms > 0 {
            self.watching_until = Some(Instant::now() + Duration::from_millis(lease_ms));
            self.unread = 0;
        } else {
            self.watching_until = None;
        }
        serde_json::to_string(&Snapshot {
            dnd: self.dnd,
            entries: &self.entries,
        })
        .expect("el snapshot siempre se puede serializar")
    }

    pub fn load(dir: PathBuf) -> Self {
        let mut store = Self {
            dir: Some(dir.clone()),
            ..Self::new()
        };
        let path = dir.join("state.json");
        let Ok(bytes) = fs::read(&path) else {
            return store;
        };
        let Ok(state) = serde_json::from_slice::<StateFile>(&bytes) else {
            let _ = fs::rename(&path, dir.join("state.json.bad"));
            return store;
        };
        store.dnd = state.dnd;
        store.entries = state.entries;
        store.entries.truncate(100);
        store.unread = state.unread.min(store.entries.len() as u32);
        for entry in &mut store.entries {
            entry.live = false;
            entry.transient = false;
        }
        store.next_id = store
            .entries
            .iter()
            .map(|entry| entry.id)
            .max()
            .unwrap_or(0);
        store
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(dir) = &self.dir else {
            return Err(io::Error::other("sin directorio de estado"));
        };
        fs::create_dir_all(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        let state = StateFile {
            version: 1,
            dnd: self.dnd,
            unread: self.unread,
            entries: self
                .entries
                .iter()
                .filter(|entry| !entry.transient)
                .cloned()
                .collect(),
        };
        write_private(
            &dir.join("state.json"),
            &serde_json::to_vec(&state).map_err(io::Error::other)?,
        )?;
        write_private(&dir.join("status.json"), self.status_json().as_bytes())
    }

    pub fn status_json(&self) -> String {
        serde_json::json!({
            "dnd": self.dnd,
            "count": self.entries.len(),
            "unread": self.unread,
        })
        .to_string()
    }

    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    pub fn notify(&mut self, input: Incoming) -> Accepted {
        let transient = input.transient;
        let replaced = input.replaces_id != 0
            && self
                .entries
                .iter()
                .any(|entry| entry.id == input.replaces_id);
        let id = if replaced {
            self.entries.retain(|entry| entry.id != input.replaces_id);
            input.replaces_id
        } else {
            self.next_id += 1;
            self.next_id
        };
        let entry = Entry {
            id,
            app: input.app,
            icon: input.icon,
            image: input.image,
            desktop_entry: input.desktop_entry,
            title: input.title,
            body: input.body,
            time: input.time,
            actions: input.actions,
            live: true,
            transient,
        };
        self.entries.insert(0, entry.clone());
        let mut evicted = Vec::new();
        while self.entries.len() > 100 {
            if let Some(old) = self.entries.pop()
                && old.live
            {
                evicted.push(old.id);
            }
        }
        if !replaced && !self.watching() {
            self.unread = (self.unread + 1).min(100);
        }
        Accepted {
            id,
            replaced,
            transient,
            entry,
            evicted,
        }
    }

    pub fn close(&mut self, id: u32) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            let was_live = entry.live;
            entry.live = false;
            was_live
        } else {
            false
        }
    }

    pub fn dismiss(&mut self, id: u32) -> bool {
        if let Some(index) = self.entries.iter().position(|entry| entry.id == id) {
            let was_live = self.entries.remove(index).live;
            self.unread = self.unread.min(self.entries.len() as u32);
            was_live
        } else {
            false
        }
    }

    pub fn clear(&mut self) -> Vec<u32> {
        let live = self
            .entries
            .iter()
            .filter(|entry| entry.live)
            .map(|entry| entry.id)
            .collect();
        self.entries.clear();
        self.unread = 0;
        live
    }

    pub fn action(&self, id: u32, identifier: &str) -> bool {
        self.entry(id).is_some_and(|entry| {
            entry.live
                && entry
                    .actions
                    .iter()
                    .any(|action| action.identifier == identifier)
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn entry(&self, id: u32) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }
}

#[derive(Serialize)]
struct Snapshot<'a> {
    dnd: bool,
    entries: &'a [Entry],
}

fn write_private(path: &std::path::Path, bytes: &[u8]) -> io::Result<()> {
    let temp = path.with_file_name(format!(
        ".{}.tmp",
        path.file_name().unwrap().to_string_lossy()
    ));
    let mut file = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&temp)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn incoming(title: &str) -> Incoming {
        Incoming {
            app: "Aplicación".into(),
            title: title.into(),
            time: "20:24".into(),
            ..Incoming::default()
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cristos-notifyd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn new_notification_gets_sequential_ids_and_newest_first() {
        let mut store = Store::new();
        assert_eq!(store.notify(incoming("uno")).id, 1);
        assert_eq!(store.notify(incoming("dos")).id, 2);
        assert_eq!(store.entries()[0].title, "dos");
        assert_eq!(store.entries()[1].title, "uno");
    }

    #[test]
    fn replacing_updates_id_and_moves_entry_to_the_front() {
        let mut store = Store::new();
        let first = store.notify(incoming("uno"));
        store.notify(incoming("dos"));
        let mut replacement = incoming("uno actualizado");
        replacement.replaces_id = first.id;
        let accepted = store.notify(replacement);
        assert_eq!(accepted.id, first.id);
        assert!(accepted.replaced);
        assert_eq!(store.entries().len(), 2);
        assert_eq!(store.entries()[0].title, "uno actualizado");
        assert_eq!(store.entries()[0].id, first.id);
    }

    #[test]
    fn history_is_bounded_to_one_hundred_and_reports_evicted_live() {
        let mut store = Store::new();
        for index in 0..101 {
            store.notify(incoming(&format!("aviso {index}")));
        }
        assert_eq!(store.entries().len(), 100);
        assert_eq!(store.entries()[0].id, 101);
        assert!(store.entries().iter().all(|entry| entry.id != 1));
    }

    #[test]
    fn closing_keeps_entry_but_disables_actions() {
        let mut store = Store::new();
        let mut input = incoming("con acción");
        input.actions = vec![Action {
            identifier: "abrir".into(),
            text: "Abrir".into(),
        }];
        let id = store.notify(input).id;
        assert!(store.close(id));
        assert!(!store.entry(id).unwrap().live);
        assert!(!store.action(id, "abrir"));
    }

    #[test]
    fn dismissing_removes_the_entry() {
        let mut store = Store::new();
        let id = store.notify(incoming("fuera")).id;
        assert!(store.dismiss(id));
        assert!(store.entry(id).is_none());
        assert_eq!(store.unread, 0);
    }

    #[test]
    fn clearing_returns_only_live_ids() {
        let mut store = Store::new();
        let live = store.notify(incoming("vivo")).id;
        let closed = store.notify(incoming("cerrado")).id;
        store.close(closed);
        assert_eq!(store.clear(), vec![live]);
        assert!(store.entries().is_empty());
        assert_eq!(store.unread, 0);
    }

    #[test]
    fn transient_entries_are_marked_for_memory_only() {
        let mut store = Store::new();
        let mut input = incoming("efímero");
        input.transient = true;
        let accepted = store.notify(input);
        assert!(accepted.transient);
        assert!(store.entry(accepted.id).unwrap().transient);
    }

    #[test]
    fn state_round_trip_keeps_history_dnd_and_unread_without_live_actions() {
        let dir = temp_dir("roundtrip");
        let mut store = Store::load(dir.clone());
        store.notify(incoming("persistente"));
        store.dnd = true;
        store.save().unwrap();
        let loaded = Store::load(dir);
        assert_eq!(loaded.entries().len(), 1);
        assert_eq!(loaded.entries()[0].title, "persistente");
        assert!(loaded.dnd);
        assert_eq!(loaded.unread, 1);
        assert!(!loaded.entries()[0].live);
        assert_eq!(loaded.next_id(), 1);
    }

    #[test]
    fn state_round_trip_keeps_the_desktop_entry() {
        let dir = temp_dir("desktop-entry");
        let mut store = Store::load(dir.clone());
        let mut input = incoming("con escritorio");
        input.desktop_entry = "vesktop".into();
        store.notify(input);
        store.save().unwrap();
        assert_eq!(Store::load(dir).entries()[0].desktop_entry, "vesktop");
    }

    #[test]
    fn old_state_without_desktop_entry_loads_with_an_empty_hint() {
        let dir = temp_dir("estado-viejo");
        let json = r#"{"version":1,"dnd":false,"unread":0,"entries":[{"id":1,"app":"A","icon":"","image":"","title":"viejo","body":"","time":"20:00"}]}"#;
        std::fs::write(dir.join("state.json"), json).unwrap();
        assert_eq!(Store::load(dir).entries()[0].desktop_entry, "");
    }

    #[test]
    fn transient_entries_are_not_written_to_disk() {
        let dir = temp_dir("transient");
        let mut store = Store::load(dir.clone());
        let mut input = incoming("efímero");
        input.transient = true;
        store.notify(input);
        store.notify(incoming("fijo"));
        store.save().unwrap();
        let loaded = Store::load(dir);
        assert_eq!(loaded.entries().len(), 1);
        assert_eq!(loaded.entries()[0].title, "fijo");
        assert_eq!(loaded.unread, 1);
    }

    #[test]
    fn corrupt_state_is_set_aside_and_replaced_by_empty_state() {
        let dir = temp_dir("corrupt");
        std::fs::write(dir.join("state.json"), b"{no es json").unwrap();
        let store = Store::load(dir.clone());
        assert!(store.entries().is_empty());
        assert!(dir.join("state.json.bad").is_file());
    }

    #[test]
    fn status_json_matches_the_waybar_contract() {
        let mut store = Store::new();
        store.notify(incoming("uno"));
        store.dnd = true;
        store.unread = 2;
        let value: serde_json::Value = serde_json::from_str(&store.status_json()).unwrap();
        assert_eq!(value["dnd"], true);
        assert_eq!(value["count"], 1);
        assert_eq!(value["unread"], 2);
    }

    #[test]
    fn unread_counts_only_when_nobody_is_reading() {
        let mut store = Store::new();
        store.notify(incoming("primero"));
        assert_eq!(store.unread, 1);
        store.snapshot(5_000);
        assert_eq!(store.unread, 0);
        store.notify(incoming("segundo"));
        assert_eq!(store.unread, 0);
        store.snapshot(0);
        store.notify(incoming("tercero"));
        assert_eq!(store.unread, 1);
    }

    #[test]
    fn replacing_does_not_increase_unread() {
        let mut store = Store::new();
        let mut input = incoming("uno");
        let id = store.notify(input.clone()).id;
        assert_eq!(store.unread, 1);
        input.replaces_id = id;
        store.notify(input);
        assert_eq!(store.unread, 1);
    }

    #[test]
    fn toggling_dnd_flips_and_persists() {
        let dir = temp_dir("dnd");
        let mut store = Store::load(dir.clone());
        assert!(store.toggle_dnd());
        store.save().unwrap();
        assert!(Store::load(dir).dnd);
    }

    #[test]
    fn snapshot_carries_live_actions_and_flags() {
        let mut store = Store::new();
        let mut input = incoming("con acción");
        input.actions = vec![Action {
            identifier: "abrir".into(),
            text: "Abrir".into(),
        }];
        let id = store.notify(input).id;
        let value: serde_json::Value = serde_json::from_str(&store.snapshot(3_000)).unwrap();
        let entry = &value["entries"][0];
        assert_eq!(entry["id"], id);
        assert_eq!(entry["live"], true);
        assert_eq!(entry["actions"][0]["identifier"], "abrir");
    }

    #[test]
    fn saved_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("perms");
        Store::load(dir.clone()).save().unwrap();
        assert_eq!(
            std::fs::metadata(dir.join("state.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(dir.join("status.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}
