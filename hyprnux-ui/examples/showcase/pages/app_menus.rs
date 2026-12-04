//! App menus page: a sample app's File / Edit / View menus,
//! shown through `app_menu::AppMenus` — in this window, or handed to the
//! desktop's menu bar when `showAppMenus` is off and the compositor takes
//! `org_kde_kwin_appmenu`. `--app-menus window|bar` overrides the setting;
//! `--open-menu` shows the first menu already open.

use iced::widget::column;
use iced::Element;

use hyprnux_ui::app_menu::{AppMenu, AppMenus, Item, Menu};
use hyprnux_ui::components;
use hyprnux_ui::primitives;
use hyprnux_ui::shortcut::{Modifiers, Shortcut};
use hyprnux_ui::theme::HyprnuxTheme;

use crate::Message;

/// What the sample menus do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Run(&'static str),
    ToggleWrap,
    Zoom(u8),
}

#[derive(Debug, Default)]
pub struct AppMenusState {
    wrap: bool,
    zoom: u8,
    last: Option<&'static str>,
}

impl AppMenusState {
    pub fn update(&mut self, action: Action) {
        match action {
            Action::Run(name) => self.last = Some(name),
            Action::ToggleWrap => {
                self.wrap = !self.wrap;
                self.last = Some("Wrap lines");
            }
            Action::Zoom(percent) => {
                self.zoom = percent;
                self.last = Some("Zoom");
            }
        }
    }

    /// The sample app's menus, rebuilt from its state.
    pub fn menu(&self) -> AppMenu<Message> {
        let ctrl = |key: &str| {
            Shortcut::from_capture(
                Modifiers {
                    ctrl: true,
                    ..Modifiers::default()
                },
                key,
            )
        };
        let ctrl_shift = |key: &str| {
            Shortcut::from_capture(
                Modifiers {
                    ctrl: true,
                    shift: true,
                    ..Modifiers::default()
                },
                key,
            )
        };
        let run = |name| Message::AppMenusDemo(Action::Run(name));
        let zoom = |percent| {
            Item::new(
                format!("{percent} %"),
                Message::AppMenusDemo(Action::Zoom(percent)),
            )
            .radio(self.zoom_or_default() == percent)
        };
        AppMenu::new()
            .menu(
                Menu::new("File")
                    .item(Item::new("New", run("New")).shortcut(ctrl("N")))
                    .item(Item::new("Open…", run("Open")).shortcut(ctrl("O")))
                    .separator()
                    .item(Item::new("Save", run("Save")).shortcut(ctrl("S")))
                    .item(Item::new("Save As…", run("Save As")).shortcut(ctrl_shift("S")))
                    .separator()
                    .item(Item::disabled("Print…").shortcut(ctrl("P"))),
            )
            .menu(
                Menu::new("Edit")
                    .item(Item::new("Undo", run("Undo")).shortcut(ctrl("Z")))
                    .item(Item::disabled("Redo").shortcut(ctrl_shift("Z")))
                    .separator()
                    .item(Item::new("Find…", run("Find")).shortcut(ctrl("F"))),
            )
            .menu(
                Menu::new("View")
                    .item(
                        Item::new("Wrap lines", Message::AppMenusDemo(Action::ToggleWrap))
                            .checked(self.wrap),
                    )
                    .submenu(
                        Menu::new("Zoom")
                            .item(zoom(100))
                            .item(zoom(125))
                            .item(zoom(150)),
                    ),
            )
    }

    fn zoom_or_default(&self) -> u8 {
        if self.zoom == 0 {
            100
        } else {
            self.zoom
        }
    }
}

pub fn view<'a>(
    state: &AppMenusState,
    menus: &AppMenus<Message>,
    open_menu: bool,
    theme: &HyprnuxTheme,
) -> Element<'a, Message> {
    let menu = state.menu();
    let bar = if open_menu {
        menus.view_opened(&menu, 0, theme)
    } else {
        menus.view(&menu, theme)
    };
    let place = if menus.in_window(theme) {
        if theme.show_app_menus() {
            "The menus show in this window (showAppMenus on)."
        } else {
            "showAppMenus is off, but nothing on this desktop takes app menus \
             (no org_kde_kwin_appmenu): they stay in this window."
        }
    } else {
        "The menus are on the desktop's menu bar."
    };
    let last = state.last.unwrap_or("(none yet)");

    column![components::section(
        "App Menus",
        column![
            bar,
            primitives::caption(place, theme),
            primitives::caption(&format!("Last chosen: {last}"), theme),
            primitives::caption(
                "AppMenus::view(&menu, theme): the bar to place in the window, or nothing \
                     when the menus are on the desktop's menu bar (DBusMenu at /MenuBar + \
                     org_kde_kwin_appmenu). A shortcut a row shows is displayed, not bound.",
                theme,
            ),
        ]
        .spacing(theme.spacing().sm),
        theme,
    ),]
    .into()
}
