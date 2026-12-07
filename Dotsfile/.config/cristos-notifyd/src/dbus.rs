use crate::model::Action;
use gtk::glib;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Hints {
    pub image_path: Option<String>,
    pub desktop_entry: Option<String>,
    pub transient: bool,
    pub urgency: u8,
}

pub fn xml() -> &'static str {
    r#"
<node>
  <interface name="org.freedesktop.Notifications">
    <method name="GetCapabilities"><arg type="as" direction="out"/></method>
    <method name="GetServerInformation">
      <arg type="s" direction="out"/><arg type="s" direction="out"/>
      <arg type="s" direction="out"/><arg type="s" direction="out"/>
    </method>
    <method name="Notify">
      <arg name="app_name" type="s" direction="in"/>
      <arg name="replaces_id" type="u" direction="in"/>
      <arg name="app_icon" type="s" direction="in"/>
      <arg name="summary" type="s" direction="in"/>
      <arg name="body" type="s" direction="in"/>
      <arg name="actions" type="as" direction="in"/>
      <arg name="hints" type="a{sv}" direction="in"/>
      <arg name="expire_timeout" type="i" direction="in"/>
      <arg name="id" type="u" direction="out"/>
    </method>
    <method name="CloseNotification"><arg name="id" type="u" direction="in"/></method>
    <signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal>
    <signal name="ActionInvoked"><arg type="u"/><arg type="s"/></signal>
  </interface>
  <interface name="org.cristos.Notifications">
    <method name="Snapshot">
      <arg name="lease_ms" type="u" direction="in"/>
      <arg name="json" type="s" direction="out"/>
    </method>
    <method name="ToggleDnd"/>
    <method name="Clear"/>
    <method name="Dismiss"><arg name="id" type="u" direction="in"/></method>
    <method name="Action">
      <arg name="id" type="u" direction="in"/>
      <arg name="identifier" type="s" direction="in"/>
      <arg name="invoked" type="b" direction="out"/>
    </method>
  </interface>
</node>
"#
}

pub fn parse_hints(value: &glib::Variant) -> Hints {
    let mut hints = Hints {
        urgency: 1,
        ..Hints::default()
    };
    if value.type_().as_str() != "a{sv}" {
        return hints;
    }
    for index in 0..value.n_children() {
        let item = value.child_value(index);
        let key_variant = item.child_value(0);
        let Some(key) = key_variant.str() else {
            continue;
        };
        let wrapped = item.child_value(1);
        let inner = if wrapped.type_().as_str() == "v" {
            wrapped.child_value(0)
        } else {
            wrapped
        };
        match key {
            "image-path" => hints.image_path = inner.get::<String>(),
            "desktop-entry" => hints.desktop_entry = inner.get::<String>(),
            "transient" => hints.transient = inner.get::<bool>().unwrap_or(false),
            "urgency" => hints.urgency = inner.get::<u8>().unwrap_or(1),
            _ => {}
        }
    }
    hints
}

pub fn parse_actions(value: &glib::Variant) -> Vec<Action> {
    let mut actions = Vec::new();
    let items: Vec<String> = (0..value.n_children())
        .filter_map(|index| value.child_value(index).get::<String>())
        .collect();
    for pair in items.chunks_exact(2) {
        if !pair[0].is_empty() {
            actions.push(Action {
                identifier: pair[0].clone(),
                text: pair[1].clone(),
            });
        }
    }
    actions
}

pub fn clean_text(value: &str, max: usize) -> String {
    value
        .chars()
        .filter(|character| !character.is_control() || *character == '\n')
        .take(max)
        .collect()
}

pub fn timeout_ms(raw: i32) -> u64 {
    match raw {
        i32::MIN..=-1 => 5_000,
        0 => 0,
        value => value as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glib::variant::ToVariant;

    #[test]
    fn missing_hints_use_safe_defaults() {
        let hints = glib::Variant::from(("x", 1u32));
        let parsed = parse_hints(&hints);
        assert_eq!(parsed.image_path, None);
        assert!(!parsed.transient);
        assert_eq!(parsed.urgency, 1);
    }

    #[test]
    fn image_path_and_transient_are_read() {
        let dict = glib::VariantDict::new(None);
        dict.insert("image-path", "/tmp/foto.png");
        dict.insert("transient", true);
        dict.insert("urgency", 2u8);
        let parsed = parse_hints(&dict.end());
        assert_eq!(parsed.image_path.as_deref(), Some("/tmp/foto.png"));
        assert!(parsed.transient);
        assert_eq!(parsed.urgency, 2);
    }

    #[test]
    fn desktop_entry_hint_is_read() {
        let dict = glib::VariantDict::new(None);
        dict.insert("desktop-entry", "vesktop");
        let parsed = parse_hints(&dict.end());
        assert_eq!(parsed.desktop_entry.as_deref(), Some("vesktop"));
    }

    #[test]
    fn ignores_malformed_action_pairs() {
        let variant = vec![
            "abrir".to_string(),
            "Abrir".to_string(),
            "suelta".to_string(),
        ]
        .to_variant();
        assert_eq!(
            parse_actions(&variant),
            vec![Action {
                identifier: "abrir".into(),
                text: "Abrir".into()
            }]
        );
    }

    #[test]
    fn truncates_long_text() {
        assert_eq!(clean_text(&"á".repeat(5_000), 4_000).chars().count(), 4_000);
    }

    #[test]
    fn maps_expire_timeouts_like_quickshell() {
        assert_eq!(timeout_ms(-1), 5_000);
        assert_eq!(timeout_ms(0), 0);
        assert_eq!(timeout_ms(4_500), 4_500);
    }
}
