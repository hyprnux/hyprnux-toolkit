//! The app's menus served over D-Bus as `com.canonical.dbusmenu`, the
//! format KDE/Qt apps export theirs in, at [`MENU_PATH`] on the app's own
//! session-bus connection. A menu bar reads the layout, and a click comes
//! back as an `Event(id, "clicked")`, handed to the app as an activation.
//!
//! The server only describes and forwards: it never runs app code, and an
//! id it doesn't know is answered with an error.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use iced::futures::channel::mpsc::UnboundedSender;
use serde::{Deserialize, Serialize};
use zbus::fdo;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Type, Value};

use super::model::{Node, NodeKind, Toggle};
use super::service::ServiceEvent;
use crate::shortcut::Shortcut;

/// Where the menus are served: the path KDE apps use.
pub(crate) const MENU_PATH: &str = "/MenuBar";

/// One node of a layout as DBusMenu sends it: `(ia{sv}av)`, the children
/// being this same structure wrapped in variants.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Value, OwnedValue)]
pub(crate) struct Layout {
    pub(crate) id: i32,
    pub(crate) properties: HashMap<String, OwnedValue>,
    pub(crate) children: Vec<OwnedValue>,
}

/// What the server currently serves.
#[derive(Debug)]
pub(crate) struct Served {
    pub(crate) revision: u32,
    pub(crate) root: Node,
}

impl Served {
    pub(crate) fn new(root: Node) -> Self {
        Self { revision: 1, root }
    }

    fn node(&self, id: i32) -> Option<&Node> {
        find(&self.root, id)
    }
}

fn find(node: &Node, id: i32) -> Option<&Node> {
    if node.id == id {
        return Some(node);
    }
    node.children.iter().find_map(|child| find(child, id))
}

/// The `com.canonical.dbusmenu` object.
pub(crate) struct MenuServer {
    pub(crate) served: Arc<Mutex<Served>>,
    pub(crate) events: UnboundedSender<ServiceEvent>,
}

impl MenuServer {
    fn with_served<T>(&self, read: impl FnOnce(&Served) -> T) -> T {
        read(&self.served.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl MenuServer {
    /// The layout under `parent_id`, `recursion_depth` levels down (`-1`:
    /// all of it), with only `property_names` (all when empty).
    async fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> fdo::Result<(u32, Layout)> {
        self.with_served(|served| {
            let node = served.node(parent_id).ok_or_else(|| unknown(parent_id))?;
            Ok((
                served.revision,
                layout(node, recursion_depth, &property_names),
            ))
        })
    }

    async fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        self.with_served(|served| {
            ids.iter()
                .filter_map(|id| served.node(*id))
                .map(|node| (node.id, properties(node, &property_names)))
                .collect()
        })
    }

    async fn get_property(&self, id: i32, name: String) -> fdo::Result<OwnedValue> {
        self.with_served(|served| {
            let node = served.node(id).ok_or_else(|| unknown(id))?;
            properties(node, std::slice::from_ref(&name))
                .remove(&name)
                .ok_or_else(|| fdo::Error::InvalidArgs(format!("no property {name}")))
        })
    }

    async fn event(
        &self,
        id: i32,
        event_id: String,
        _data: OwnedValue,
        _timestamp: u32,
    ) -> fdo::Result<()> {
        if self.handle_event(id, &event_id) {
            Ok(())
        } else {
            Err(unknown(id))
        }
    }

    /// The ids among `events` that are unknown.
    async fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        events
            .into_iter()
            .filter(|(id, event_id, _, _)| !self.handle_event(*id, event_id))
            .map(|(id, ..)| id)
            .collect()
    }

    /// Nothing is built lazily: no update is ever needed before showing.
    async fn about_to_show(&self, id: i32) -> fdo::Result<bool> {
        self.with_served(|served| served.node(id).map(|_| false).ok_or_else(|| unknown(id)))
    }

    async fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        let unknown = self.with_served(|served| {
            ids.into_iter()
                .filter(|id| served.node(*id).is_none())
                .collect()
        });
        (Vec::new(), unknown)
    }

    #[zbus(signal)]
    pub(crate) async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;

    #[zbus(property)]
    async fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    async fn text_direction(&self) -> String {
        "ltr".into()
    }

    #[zbus(property)]
    async fn status(&self) -> String {
        "normal".into()
    }

    #[zbus(property)]
    async fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }
}

impl MenuServer {
    /// Forwards a click on an enabled row; `false` for an unknown id. The
    /// other events (hovered, opened, closed) change nothing.
    fn handle_event(&self, id: i32, event_id: &str) -> bool {
        let Some(activatable) = self.with_served(|served| {
            served
                .node(id)
                .map(|node| node.kind == NodeKind::Item && node.enabled)
        }) else {
            return false;
        };
        if event_id == "clicked" && activatable {
            let _ = self.events.unbounded_send(ServiceEvent::Activated(id));
        }
        true
    }
}

fn unknown(id: i32) -> fdo::Error {
    fdo::Error::InvalidArgs(format!("no menu item {id}"))
}

/// `node` as a DBusMenu layout, `depth` levels of children down.
pub(crate) fn layout(node: &Node, depth: i32, names: &[String]) -> Layout {
    let children = if depth == 0 {
        Vec::new()
    } else {
        node.children
            .iter()
            .map(|child| {
                let child = Value::from(layout(child, depth - 1, names));
                OwnedValue::try_from(child).expect("a layout holds no file descriptor")
            })
            .collect()
    };
    Layout {
        id: node.id,
        properties: properties(node, names),
        children,
    }
}

/// The DBusMenu properties of `node` that differ from the spec's defaults,
/// restricted to `names` unless it is empty.
pub(crate) fn properties(node: &Node, names: &[String]) -> HashMap<String, OwnedValue> {
    let mut properties: Vec<(&str, OwnedValue)> = Vec::new();
    match node.kind {
        NodeKind::Root => properties.push(("children-display", owned("submenu"))),
        NodeKind::Separator => properties.push(("type", owned("separator"))),
        NodeKind::Menu | NodeKind::Item => {
            properties.push(("label", owned(escape_mnemonic(&node.label))));
            if node.kind == NodeKind::Menu {
                properties.push(("children-display", owned("submenu")));
            }
        }
    }
    if !node.enabled {
        properties.push(("enabled", owned(false)));
    }
    match node.toggle {
        Toggle::None => {}
        Toggle::Check(on) | Toggle::Radio(on) => {
            let kind = if matches!(node.toggle, Toggle::Check(_)) {
                "checkmark"
            } else {
                "radio"
            };
            properties.push(("toggle-type", owned(kind)));
            properties.push(("toggle-state", owned(i32::from(on))));
        }
    }
    if let Some(shortcut) = &node.shortcut {
        properties.push(("shortcut", owned(vec![shortcut_keys(shortcut)])));
    }
    properties
        .into_iter()
        .filter(|(name, _)| names.is_empty() || names.iter().any(|wanted| wanted == name))
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

fn owned<'a>(value: impl Into<Value<'a>>) -> OwnedValue {
    OwnedValue::try_from(value.into()).expect("a plain value holds no file descriptor")
}

/// DBusMenu reads `_` as the mnemonic marker: a literal one is doubled.
fn escape_mnemonic(label: &str) -> String {
    label.replace('_', "__")
}

/// A shortcut in DBusMenu's spelling: the modifiers, then the key.
fn shortcut_keys(shortcut: &Shortcut) -> Vec<String> {
    let modifiers = shortcut.modifiers();
    let mut keys: Vec<String> = [
        (modifiers.ctrl, "Control"),
        (modifiers.alt, "Alt"),
        (modifiers.shift, "Shift"),
        (modifiers.super_, "Super"),
    ]
    .into_iter()
    .filter(|(held, _)| *held)
    .map(|(_, name)| name.to_owned())
    .collect();
    if let Some(key) = shortcut.key() {
        keys.push(key.to_owned());
    }
    keys
}

/// Puts `root` in place of what `served` serves. `true` when it changed,
/// and the revision moved on with it.
pub(crate) fn replace(served: &Mutex<Served>, root: Node) -> Option<u32> {
    let mut served = served.lock().unwrap_or_else(PoisonError::into_inner);
    if served.root == root {
        return None;
    }
    served.root = root;
    served.revision = served.revision.wrapping_add(1);
    Some(served.revision)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_menu::model::{AppMenu, Item, Menu};
    use crate::shortcut::Modifiers;

    fn string_of(value: &OwnedValue) -> String {
        String::try_from(value.try_clone().unwrap()).unwrap()
    }

    #[test]
    fn properties_follow_the_dbusmenu_spec() {
        let menu: AppMenu<()> = AppMenu::new().menu(
            Menu::new("Edit")
                .item(
                    Item::new("Find_Replace", ()).shortcut(Shortcut::from_capture(
                        Modifiers {
                            ctrl: true,
                            shift: true,
                            ..Modifiers::default()
                        },
                        "F",
                    )),
                )
                .separator()
                .item(Item::new("Mode A", ()).radio(false)),
        );
        let root = menu.lower().root;
        assert_eq!(
            string_of(&properties(&root, &[])["children-display"]),
            "submenu"
        );
        let edit = &root.children[0];
        let find = properties(&edit.children[0], &[]);
        assert_eq!(
            string_of(&find["label"]),
            "Find__Replace",
            "a literal _ is doubled"
        );
        assert!(!find.contains_key("enabled"), "enabled is the default");
        let keys = Vec::<Vec<String>>::try_from(find["shortcut"].try_clone().unwrap()).unwrap();
        assert_eq!(keys, [["Control", "Shift", "F"]]);
        assert_eq!(
            string_of(&properties(&edit.children[1], &[])["type"]),
            "separator"
        );
        let radio = properties(&edit.children[2], &[]);
        assert_eq!(string_of(&radio["toggle-type"]), "radio");
        assert_eq!(
            i32::try_from(radio["toggle-state"].try_clone().unwrap()).unwrap(),
            0
        );

        // Only the asked properties, and a depth-limited layout.
        let only = properties(&edit.children[0], &["label".to_owned()]);
        assert_eq!(only.len(), 1);
        assert!(layout(&root, 0, &[]).children.is_empty());
        assert_eq!(layout(&root, 1, &[]).children.len(), 1);
    }
}
