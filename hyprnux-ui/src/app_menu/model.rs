//! The menus an app declares (File, Edit, View…), independent of where
//! they show: in the app's own window, or in the desktop's menu bar.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::shortcut::Shortcut;

/// Every menu of an app, in menu-bar order.
#[derive(Debug, Clone)]
pub struct AppMenu<Message> {
    pub(crate) menus: Vec<Menu<Message>>,
}

impl<Message> Default for AppMenu<Message> {
    fn default() -> Self {
        Self { menus: Vec::new() }
    }
}

impl<Message> AppMenu<Message> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a top-level menu ("File", "Edit"…).
    pub fn menu(mut self, menu: Menu<Message>) -> Self {
        self.menus.push(menu);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.menus.is_empty()
    }
}

/// One menu: a title and its entries. Also a submenu, inside another menu.
#[derive(Debug, Clone)]
pub struct Menu<Message> {
    pub(crate) label: String,
    pub(crate) entries: Vec<Entry<Message>>,
}

impl<Message> Menu<Message> {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            entries: Vec::new(),
        }
    }

    pub fn item(mut self, item: Item<Message>) -> Self {
        self.entries.push(Entry::Item(item));
        self
    }

    pub fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }

    pub fn submenu(mut self, menu: Menu<Message>) -> Self {
        self.entries.push(Entry::Submenu(menu));
        self
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Entry<Message> {
    Item(Item<Message>),
    Separator,
    Submenu(Menu<Message>),
}

/// One menu row: a label, the message it sends, and optionally the
/// shortcut it shows and a check or radio mark.
#[derive(Debug, Clone)]
pub struct Item<Message> {
    pub(crate) label: String,
    pub(crate) on_press: Option<Message>,
    pub(crate) shortcut: Option<Shortcut>,
    pub(crate) toggle: Toggle,
}

impl<Message> Item<Message> {
    pub fn new(label: impl Into<String>, on_press: Message) -> Self {
        Self {
            label: label.into(),
            on_press: Some(on_press),
            shortcut: None,
            toggle: Toggle::None,
        }
    }

    /// A row shown greyed out, which sends nothing.
    pub fn disabled(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            on_press: None,
            shortcut: None,
            toggle: Toggle::None,
        }
    }

    /// The shortcut shown next to the label. Showing it doesn't bind it:
    /// the app still handles the keys itself.
    pub fn shortcut(mut self, shortcut: Shortcut) -> Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// A row with a check mark, shown when `checked`.
    pub fn checked(mut self, checked: bool) -> Self {
        self.toggle = Toggle::Check(checked);
        self
    }

    /// One row of a group where only one is chosen (`selected`).
    pub fn radio(mut self, selected: bool) -> Self {
        self.toggle = Toggle::Radio(selected);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Toggle {
    None,
    Check(bool),
    Radio(bool),
}

/// The plain description of a menu tree that leaves the app: no messages,
/// only what a menu bar draws. Ids come from each entry's place among the
/// labels, so an entry keeps its id while the app rebuilds its menus.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Node {
    pub(crate) id: i32,
    pub(crate) kind: NodeKind,
    pub(crate) label: String,
    pub(crate) enabled: bool,
    pub(crate) toggle: Toggle,
    pub(crate) shortcut: Option<Shortcut>,
    pub(crate) children: Vec<Node>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeKind {
    /// The invisible root: its children are the top-level menus.
    Root,
    /// A menu or submenu: it opens, it doesn't activate.
    Menu,
    Item,
    Separator,
}

/// The root's id, fixed by DBusMenu.
pub(crate) const ROOT_ID: i32 = 0;

/// A menu tree lowered for export: the [`Node`]s and, for every row that
/// sends something, the message to send.
pub(crate) struct Lowered<Message> {
    pub(crate) root: Node,
    pub(crate) actions: HashMap<i32, Message>,
}

impl<Message: Clone> AppMenu<Message> {
    pub(crate) fn lower(&self) -> Lowered<Message> {
        let mut ids = Ids::default();
        let mut actions = HashMap::new();
        let children = self
            .menus
            .iter()
            .map(|menu| lower_menu(menu, ROOT_ID, &mut ids, &mut actions))
            .collect();
        Lowered {
            root: Node {
                id: ROOT_ID,
                kind: NodeKind::Root,
                label: String::new(),
                enabled: true,
                toggle: Toggle::None,
                shortcut: None,
                children,
            },
            actions,
        }
    }
}

fn lower_menu<Message: Clone>(
    menu: &Menu<Message>,
    parent: i32,
    ids: &mut Ids,
    actions: &mut HashMap<i32, Message>,
) -> Node {
    let id = ids.next(parent, &menu.label);
    let children = menu
        .entries
        .iter()
        .map(|entry| match entry {
            Entry::Item(item) => {
                let item_id = ids.next(id, &item.label);
                if let Some(message) = &item.on_press {
                    actions.insert(item_id, message.clone());
                }
                Node {
                    id: item_id,
                    kind: NodeKind::Item,
                    label: item.label.clone(),
                    enabled: item.on_press.is_some(),
                    toggle: item.toggle,
                    shortcut: item.shortcut.clone(),
                    children: Vec::new(),
                }
            }
            Entry::Separator => Node {
                id: ids.next(id, "\u{0}separator"),
                kind: NodeKind::Separator,
                label: String::new(),
                enabled: true,
                toggle: Toggle::None,
                shortcut: None,
                children: Vec::new(),
            },
            Entry::Submenu(submenu) => lower_menu(submenu, id, ids, actions),
        })
        .collect();
    Node {
        id,
        kind: NodeKind::Menu,
        label: menu.label.clone(),
        enabled: true,
        toggle: Toggle::None,
        shortcut: None,
        children,
    }
}

/// Hands out ids from (parent id, label, how many siblings had that label
/// before), so inserting a row elsewhere leaves this one's id alone.
#[derive(Default)]
struct Ids {
    used: HashSet<i32>,
    seen: HashMap<(i32, String), u32>,
}

impl Ids {
    fn next(&mut self, parent: i32, label: &str) -> i32 {
        let occurrence = self.seen.entry((parent, label.to_owned())).or_insert(0);
        let mut hasher = DefaultHasher::new();
        (parent, label, *occurrence).hash(&mut hasher);
        *occurrence += 1;
        // Positive and never the root's 0; a collision takes the next id.
        let mut id = (hasher.finish() & 0x7fff_ffff) as i32;
        while id == ROOT_ID || !self.used.insert(id) {
            id = id.wrapping_add(1) & 0x7fff_ffff;
        }
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::Modifiers;

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Open,
        Save,
        Wrap,
    }

    fn menus(extra: bool) -> AppMenu<Msg> {
        let mut file = Menu::new("File");
        if extra {
            file = file.item(Item::new("New", Msg::Open));
        }
        file = file
            .item(Item::new("Open…", Msg::Open))
            .item(
                Item::new("Save", Msg::Save).shortcut(Shortcut::from_capture(
                    Modifiers {
                        ctrl: true,
                        ..Modifiers::default()
                    },
                    "S",
                )),
            )
            .separator()
            .item(Item::disabled("Print"));
        AppMenu::new().menu(file).menu(
            Menu::new("View")
                .item(Item::new("Wrap lines", Msg::Wrap).checked(true))
                .submenu(Menu::new("Zoom").item(Item::disabled("100 %"))),
        )
    }

    fn find<'a>(node: &'a Node, label: &str) -> &'a Node {
        fn search<'a>(node: &'a Node, label: &str) -> Option<&'a Node> {
            if node.label == label {
                return Some(node);
            }
            node.children.iter().find_map(|child| search(child, label))
        }
        search(node, label).unwrap_or_else(|| panic!("no {label}"))
    }

    #[test]
    fn lowering_keeps_the_tree_and_the_actions() {
        let lowered = menus(false).lower();
        let root = &lowered.root;
        assert_eq!(root.id, ROOT_ID);
        assert_eq!(root.kind, NodeKind::Root);
        let labels: Vec<&str> = root.children.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(labels, ["File", "View"]);

        let file = &root.children[0];
        let kinds: Vec<NodeKind> = file.children.iter().map(|n| n.kind).collect();
        use NodeKind::*;
        assert_eq!(kinds, [Item, Item, Separator, Item]);
        assert!(!find(root, "Print").enabled, "no message: greyed out");
        assert_eq!(find(root, "Wrap lines").toggle, Toggle::Check(true));
        assert_eq!(find(root, "Zoom").kind, Menu);
        assert_eq!(
            find(root, "Save")
                .shortcut
                .as_ref()
                .map(Shortcut::to_hyprland)
                .as_deref(),
            Some("CTRL + S")
        );

        let save = find(root, "Save").id;
        assert_eq!(lowered.actions.get(&save), Some(&Msg::Save));
        assert_eq!(
            lowered.actions.len(),
            3,
            "Open, Save, Wrap; Print sends nothing"
        );
    }

    #[test]
    fn ids_are_unique_and_survive_a_new_row() {
        let before = menus(false).lower().root;
        let after = menus(true).lower().root;
        for label in [
            "File",
            "Open…",
            "Save",
            "Print",
            "Wrap lines",
            "Zoom",
            "100 %",
        ] {
            assert_eq!(find(&before, label).id, find(&after, label).id, "{label}");
        }
        let mut all = Vec::new();
        fn collect(node: &Node, all: &mut Vec<i32>) {
            all.push(node.id);
            node.children.iter().for_each(|child| collect(child, all));
        }
        collect(&after, &mut all);
        let unique: HashSet<i32> = all.iter().copied().collect();
        assert_eq!(unique.len(), all.len());
        assert!(all.iter().all(|id| *id >= 0));
    }

    #[test]
    fn rows_with_the_same_label_get_their_own_ids() {
        let menu = AppMenu::new().menu(
            Menu::new("Window")
                .item(Item::new("Untitled", Msg::Open))
                .item(Item::new("Untitled", Msg::Save)),
        );
        let lowered = menu.lower();
        let rows = &lowered.root.children[0].children;
        assert_ne!(rows[0].id, rows[1].id);
        assert_eq!(lowered.actions.get(&rows[1].id), Some(&Msg::Save));
    }
}
