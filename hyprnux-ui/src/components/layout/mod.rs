use iced::alignment::{Horizontal, Vertical};
use iced::widget::text::LineHeight;
use iced::widget::{button, container, row, text, Space};
use iced::{Background, Border, Color, Element, Length, Padding, Shadow, Theme};

use crate::components::focus::focusable;
use crate::icons::{icon_text, IconName};
use crate::primitives::count_badge::{nav_badge, on_icon_corner, NavBadge};
use crate::primitives::text::{heading, heading_fitting, recessed_legible_text};
use crate::theme::{ButtonVariant, Elevation, FontRole, HeadingLevel, HyprnuxTheme, SurfaceLevel};

use super::surfaces::{raised, recessed_styled, recessed_styled_radius, RecessStyle};
use super::window_chrome::{ChromeStyle, WindowControlsSide};

/// How a composed shell's sidebar/rail and content column meet the window
/// glass and each other. Orthogonal to which nav element occupies the
/// `sidebar` slot (the 240px full sidebar vs. the 72px icon rail — see
/// [`NavStyle`]; [`app_shell_composed`] never needs to know which it was
/// handed). Persisted as `Appearance::shell_composition`
/// (`hyprnux_ui::appearance`) and resolved onto the theme by
/// `HyprnuxTheme::apply_appearance`/exposed via `HyprnuxTheme::shell_layout`
/// — also wired through the showcase's `--composition` QA flag as a CLI
/// override, for A/B screenshotting. All three compositions are
/// user-selectable (Design System settings); `Flush` ships as the default
/// (see CONTRIBUTING.md, "Layout and shell"). The continuous-versus-rail
/// distinction is the orthogonal [`NavStyle`] axis, not a composition.
///
/// Defined in `hyprnux-appearance` since `Appearance` itself
/// stores it; re-exported here so every existing path
/// (`hyprnux_ui::components::ShellComposition`, `crate::components::layout::
/// ShellComposition`) keeps resolving unchanged.
pub use hyprnux_appearance::appearance::ShellComposition;

/// Which element occupies the sidebar/rail slot — orthogonal to
/// [`ShellComposition`] (which decides how that element meets the content
/// column). Persisted as `Appearance::navigation_style`
/// (`hyprnux_ui::appearance`) and resolved onto the theme by
/// `HyprnuxTheme::apply_appearance`/exposed via `HyprnuxTheme::shell_layout`
/// — also wired through the showcase's `--nav` QA flag as a CLI override.
/// Both styles are user-selectable (Design System settings); `Sidebar`
/// ships as the default — see CONTRIBUTING.md, "Layout and shell".
///
/// Defined in `hyprnux-appearance` since `Appearance` itself
/// stores it; re-exported here for the same reason as [`ShellComposition`]
/// above.
pub use hyprnux_appearance::appearance::NavStyle;

mod app_shell;
mod nav;
mod pages;
mod sidebars;
#[cfg(test)]
mod tests;

pub use app_shell::{app_shell_composed, app_shell_without_sidebar};
pub use nav::{
    nav_group_header, nav_item, nav_item_disabled, nav_item_icon_only, nav_item_icon_only_disabled,
    nav_item_indented, nav_item_indented_with_badge, nav_item_rail, nav_item_rail_disabled,
    nav_item_rail_tinted, nav_item_rail_with, nav_item_rail_with_badge, nav_item_tinted,
    nav_item_with, nav_item_with_badge, nav_section, search_result_row, NavItemOptions,
    NavRailOptions, SearchResultOptions,
};
pub use pages::{
    header_bar, page, page_fill, page_fill_with_actions_draggable, page_with, sub_page_header,
    sub_page_header_styled, toolbar, PageOptions, SubPageHeaderStyle,
};
pub use sidebars::{
    sidebar, sidebar_compact, sidebar_draggable, sidebar_draggable_with_header, sidebar_rail,
    sidebar_rail_with, sidebar_with_rail, SidebarRailOptions,
};

pub(crate) use app_shell::card_radius;
