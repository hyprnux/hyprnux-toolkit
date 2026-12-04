//! The menu bar drawn inside the app's own window: one title per menu,
//! each opening a [`menu_button`](fn@crate::components::menu_button) panel.

use iced::widget::{container, row, text};
use iced::{Element, Length};

use super::model::{AppMenu, Entry, Item, Menu, Toggle};
use crate::components::menu_button::{menu_button_wide, MenuItem};
use crate::shortcut::{KeyLabels, Shortcut};
use crate::theme::{FontRole, HyprnuxTheme};

/// `menu_button` needs a key per simultaneously visible panel; an app
/// shows at most this many menus.
const PANEL_KEYS: [&str; 12] = [
    "app-menu-0",
    "app-menu-1",
    "app-menu-2",
    "app-menu-3",
    "app-menu-4",
    "app-menu-5",
    "app-menu-6",
    "app-menu-7",
    "app-menu-8",
    "app-menu-9",
    "app-menu-10",
    "app-menu-11",
];

/// Wide enough for a label and its shortcut.
const PANEL_WIDTH: f32 = 280.0;

/// The bar; `open` is a menu shown already open (screenshots).
pub(crate) fn menu_bar<'a, Message: Clone + 'a>(
    menu: &AppMenu<Message>,
    open: Option<usize>,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let spacing = theme.spacing();
    let titles = menu
        .menus
        .iter()
        .zip(PANEL_KEYS)
        .enumerate()
        .map(|(index, (menu, key))| {
            let label = text(menu.label.clone())
                .size(theme.typography().menu_px())
                .font(theme.font_at_weight(FontRole::Menu, theme.typography().weights.regular))
                .color(theme.colors().text_primary);
            let title = container(label).padding([spacing.xxs, spacing.sm]);
            menu_button_wide(
                title,
                rows(menu),
                PANEL_WIDTH,
                key,
                theme,
                open == Some(index),
            )
        });
    container(row(titles).spacing(spacing.xxs))
        .width(Length::Fill)
        .padding([spacing.xxs, spacing.xs])
        .into()
}

/// A menu's rows. A submenu shows in place, as its own group under its
/// greyed title; a separator starts a new group.
fn rows<Message: Clone>(menu: &Menu<Message>) -> Vec<MenuItem<Message>> {
    let mut out = Vec::new();
    let mut separate_next = false;
    for entry in &menu.entries {
        match entry {
            Entry::Separator => separate_next = true,
            Entry::Item(item) => {
                let row = item_row(item);
                out.push(if std::mem::take(&mut separate_next) {
                    row.separated()
                } else {
                    row
                });
            }
            Entry::Submenu(submenu) => {
                out.push(MenuItem::disabled(None, submenu.label.clone()).separated());
                out.extend(rows(submenu));
                separate_next = true;
            }
        }
    }
    out
}

fn item_row<Message: Clone>(item: &Item<Message>) -> MenuItem<Message> {
    let mut row = match &item.on_press {
        Some(message) => MenuItem::new(None, item.label.clone(), message.clone()),
        None => MenuItem::disabled(None, item.label.clone()),
    };
    if let Some(shortcut) = &item.shortcut {
        row = row.trailing(shortcut_text(shortcut));
    }
    match item.toggle {
        Toggle::Check(on) | Toggle::Radio(on) => row.checked(on),
        Toggle::None => row,
    }
}

/// "Ctrl+Shift+S": the keys' display names, joined.
fn shortcut_text(shortcut: &Shortcut) -> String {
    let labels = KeyLabels::default();
    shortcut
        .keys()
        .into_iter()
        .map(|key| labels.label_for(key))
        .collect::<Vec<_>>()
        .join("+")
}
