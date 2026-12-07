use gtk::{gio, glib, prelude::*};
use serde::Deserialize;

const BUS_NAME: &str = "org.cristos.Notifications";
const OBJECT_PATH: &str = "/org/cristos/Notifications";
const INTERFACE: &str = "org.cristos.Notifications";
const TIMEOUT_MS: i32 = 2_000;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Snapshot {
    pub dnd: bool,
    #[serde(default)]
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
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
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Action {
    pub identifier: String,
    pub text: String,
}

#[derive(Clone)]
pub struct Client {
    bus: gio::DBusConnection,
}

impl Client {
    pub fn new() -> Result<Self, String> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
            .map_err(|error| error.to_string())?;
        Ok(Self { bus })
    }

    async fn call(
        &self,
        method: &str,
        arguments: Option<&glib::Variant>,
    ) -> Result<glib::Variant, String> {
        self.bus
            .call_future(
                Some(BUS_NAME),
                OBJECT_PATH,
                INTERFACE,
                method,
                arguments,
                None,
                gio::DBusCallFlags::NONE,
                TIMEOUT_MS,
            )
            .await
            .map_err(|error| error.to_string())
    }

    pub async fn snapshot(&self, lease_ms: u32) -> Result<Snapshot, String> {
        let reply = self
            .call("Snapshot", Some(&(lease_ms,).to_variant()))
            .await?;
        let json = reply.child_get::<String>(0);
        serde_json::from_str(&json).map_err(|error| error.to_string())
    }

    pub async fn toggle_dnd(&self) -> Result<(), String> {
        self.call("ToggleDnd", None).await.map(|_| ())
    }

    pub async fn clear(&self) -> Result<(), String> {
        self.call("Clear", None).await.map(|_| ())
    }

    pub async fn dismiss(&self, id: u32) -> Result<(), String> {
        self.call("Dismiss", Some(&(id,).to_variant()))
            .await
            .map(|_| ())
    }

    pub async fn action(&self, id: u32, identifier: &str) -> Result<bool, String> {
        let reply = self
            .call("Action", Some(&(id, identifier).to_variant()))
            .await?;
        Ok(reply.child_get::<bool>(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_parses_the_service_payload() {
        let json = r#"{"dnd":true,"entries":[{"id":4,"app":"A","icon":"","image":"","title":"T","body":"B","time":"20:24","actions":[{"identifier":"abrir","text":"Abrir"}],"live":true}]}"#;
        let snapshot: Snapshot = serde_json::from_str(json).unwrap();
        assert!(snapshot.dnd);
        assert_eq!(snapshot.entries[0].id, 4);
        assert!(snapshot.entries[0].live);
        assert_eq!(snapshot.entries[0].desktop_entry, "");
    }

    #[test]
    fn snapshot_keeps_the_desktop_entry_when_present() {
        let json = r#"{"dnd":false,"entries":[{"id":1,"app":"A","icon":"","image":"","desktop_entry":"vesktop","title":"T","body":"B","time":"20:24"}]}"#;
        let snapshot: Snapshot = serde_json::from_str(json).unwrap();
        assert_eq!(snapshot.entries[0].desktop_entry, "vesktop");
    }
}
