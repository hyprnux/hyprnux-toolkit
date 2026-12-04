//! The shared components' render goldens: each component another app
//! calls, laid out at fixed sizes with its default options, dark and light,
//! frozen under `tests/golden/render/<component>-<theme>.txt`. A golden
//! that differs fails; `HYPRNUX_GOLDEN=bless cargo test render_golden`
//! rewrites them, and a rewritten golden is a commit of its own
//! (`test(golden): …`) naming the apps whose screens change.
//!
//! The defaults are the rendering of the release before the rail and
//! sidebar options, proven byte for byte by recording the same fixtures on
//! that tree: `nav_item_rail`, `nav_item_rail_tinted`,
//! `nav_item_rail_with_badge`, `nav_item_rail_disabled`, `sidebar_rail`,
//! `nav_item`, `nav_item_indented`, `nav_item_with_badge`, `tooltip`,
//! `popover_panel` and `text_ellipsis` against the release before the
//! sidebar row's cut label; all of them but `nav_item_with_badge` again
//! against the release before the rail's options. The `*-options`
//! goldens are what Settings opts into (a cut and accented label, the
//! rail's full width, the arrow keys, a cut row beside its badge), proven
//! equal to what the plain functions drew just before the options came.

use std::path::{Path, PathBuf};

use iced::widget::{button, container};
use iced::{Color, Element, Size};
use sha2::{Digest, Sha256};

use super::record;
use crate::components::{
    self, NavItemOptions, NavRailOptions, PanelOptions, RecessStyle, SidebarRailOptions,
    TooltipPosition,
};
use crate::icons::IconName;
use crate::primitives::NavBadge;
use crate::theme::HyprnuxTheme;

/// The variable that rewrites the goldens instead of comparing them.
const BLESS_ENV: &str = "HYPRNUX_GOLDEN";

/// Every component with goldens, one file per theme each.
const COMPONENTS: [&str; 14] = [
    "nav_item_rail",
    "nav_item_rail_tinted",
    "nav_item_rail_with_badge",
    "nav_item_rail_disabled",
    "sidebar_rail",
    "nav_item_with_badge",
    "nav_item",
    "nav_item_indented",
    "tooltip",
    "popover_panel",
    "text_ellipsis",
    "nav_item_rail_with-options",
    "sidebar_rail_with-options",
    "nav_item_with-options",
];

/// What a fixture builds, in a given theme.
type Build = Box<dyn Fn(&HyprnuxTheme) -> Element<'static, ()>>;

/// One fixture of a component: what it is (written in the golden and
/// hashed as its input), the room it is laid out in, and how it is built.
struct Case {
    name: String,
    room: Size,
    build: Build,
}

fn case(
    name: impl Into<String>,
    (width, height): (f32, f32),
    build: impl Fn(&HyprnuxTheme) -> Element<'static, ()> + 'static,
) -> Case {
    Case {
        name: name.into(),
        room: Size::new(width, height),
        build: Box::new(build),
    }
}

/// The rail's names: a word, a word too long for one line of the old
/// entry, a keyring's name.
const RAIL_NAMES: [(IconName, &str); 3] = [
    (IconName::House, "Home"),
    (IconName::Database, "Repositories"),
    (IconName::LockKey, "Trousseau de connexion"),
];

/// A rail entry with the options Settings turns on.
fn rail_entry_opted(
    icon: IconName,
    label: &str,
    active: bool,
    badge: Option<NavBadge>,
    theme: &HyprnuxTheme,
) -> Element<'static, ()> {
    let options = NavRailOptions {
        badge,
        cut_label: true,
        accent_active: true,
        fill: true,
        ..NavRailOptions::default()
    };
    components::nav_item_rail_with(icon, label, active, options, (), theme)
}

/// A rail with the options Settings turns on.
fn rail_opted(
    entries: Vec<Element<'static, ()>>,
    bottom: Vec<Element<'static, ()>>,
    wide: bool,
    theme: &HyprnuxTheme,
) -> Element<'static, ()> {
    let options = SidebarRailOptions {
        wide,
        fill: true,
        keys: true,
    };
    components::sidebar_rail_with(
        Some(IconName::Gear),
        entries,
        bottom,
        None,
        (),
        options,
        theme,
    )
}

/// A sidebar row with its label cut beside its badge, as Settings asks.
fn row_opted(
    icon: IconName,
    label: &str,
    active: bool,
    badge: Option<NavBadge>,
    theme: &HyprnuxTheme,
) -> Element<'static, ()> {
    let options = NavItemOptions {
        badge,
        cut_label: true,
    };
    components::nav_item_with(icon, label, active, options, (), theme)
}

fn cases(component: &str) -> Vec<Case> {
    let rail = (72.0, 200.0);
    let row = (240.0, 100.0);
    let narrow_row = (160.0, 100.0);
    let mut cases = Vec::new();
    match component {
        "nav_item_rail" => {
            for (icon, label) in RAIL_NAMES {
                for active in [false, true] {
                    cases.push(case(
                        format!("nav_item_rail({icon:?}, {label:?}, active {active})"),
                        rail,
                        move |theme| components::nav_item_rail(icon, label, active, (), theme),
                    ));
                }
            }
        }
        "nav_item_rail_tinted" => {
            for active in [false, true] {
                cases.push(case(
                    format!(
                        "nav_item_rail_tinted(Code, #2f80ed, \"Développement\", active {active})"
                    ),
                    rail,
                    move |theme| {
                        components::nav_item_rail_tinted(
                            IconName::Code,
                            Color::from_rgb8(0x2F, 0x80, 0xED),
                            "Développement",
                            active,
                            (),
                            theme,
                        )
                    },
                ));
            }
        }
        "nav_item_rail_with_badge" => {
            let badges = [
                (
                    IconName::ArrowsClockwise,
                    "Updates",
                    Some(NavBadge::Count(3)),
                    false,
                ),
                (
                    IconName::Database,
                    "Repositories",
                    Some(NavBadge::Count(120)),
                    true,
                ),
                (
                    IconName::Compass,
                    "Discover",
                    Some(NavBadge::Text("New".into())),
                    false,
                ),
                (IconName::House, "Home", None, false),
            ];
            for (icon, label, badge, active) in badges {
                cases.push(case(
                    format!(
                        "nav_item_rail_with_badge({icon:?}, {label:?}, active {active}, {badge:?})"
                    ),
                    rail,
                    move |theme| {
                        components::nav_item_rail_with_badge(
                            icon,
                            label,
                            active,
                            badge.clone(),
                            (),
                            theme,
                        )
                    },
                ));
            }
        }
        "nav_item_rail_disabled" => {
            for (label, reason) in [("Soon", Some("Coming soon")), ("Repositories", None)] {
                cases.push(case(
                    format!("nav_item_rail_disabled(Package, {label:?}, {reason:?})"),
                    rail,
                    move |theme| {
                        components::nav_item_rail_disabled(IconName::Package, label, reason, theme)
                    },
                ));
            }
        }
        "sidebar_rail" => {
            for background in [None, Some(RecessStyle::Tint)] {
                cases.push(case(
                    format!(
                        "sidebar_rail(Gear, nav_item_rail × {RAIL_NAMES:?}, the first open, \
                         bottom icon_button(Moon), {background:?})"
                    ),
                    (240.0, 400.0),
                    move |theme| {
                        let entries = RAIL_NAMES
                            .iter()
                            .enumerate()
                            .map(|(i, (icon, label))| {
                                components::nav_item_rail(*icon, label, i == 0, (), theme)
                            })
                            .collect();
                        let bottom =
                            vec![crate::primitives::icon_button(IconName::Moon, (), theme)];
                        components::sidebar_rail(
                            IconName::Gear,
                            entries,
                            bottom,
                            background,
                            (),
                            theme,
                        )
                    },
                ));
            }
            cases.push(case(
                "sidebar_rail(LockKey, [caption_secondary(\"Loading keyrings…\") padded xs sm], [])",
                (240.0, 400.0),
                |theme| {
                    let loading = container(crate::primitives::text::caption_secondary(
                        "Loading keyrings…",
                        theme,
                    ))
                    .padding([theme.spacing().xs, theme.spacing().sm])
                    .into();
                    components::sidebar_rail(IconName::LockKey, vec![loading], Vec::new(), None, (), theme)
                },
            ));
        }
        "nav_item_with_badge" => {
            let rows = [
                ("Updates", Some(NavBadge::Count(3)), false, row),
                (
                    "Software updates available",
                    Some(NavBadge::Count(12)),
                    true,
                    row,
                ),
                (
                    "Software updates available",
                    Some(NavBadge::Count(12)),
                    false,
                    narrow_row,
                ),
                ("Library", None, false, row),
            ];
            for (label, badge, active, room) in rows {
                cases.push(case(
                    format!(
                        "nav_item_with_badge(ArrowsClockwise, {label:?}, active {active}, {badge:?}) \
                         {}px wide",
                        room.0
                    ),
                    room,
                    move |theme| {
                        components::nav_item_with_badge(
                            IconName::ArrowsClockwise,
                            label,
                            active,
                            badge.clone(),
                            (),
                            theme,
                        )
                    },
                ));
            }
        }
        "nav_item" | "nav_item_indented" => {
            let indented = component == "nav_item_indented";
            let rows = [
                ("Home", true, row),
                ("A rather long page name here", false, row),
                ("A rather long page name here", false, narrow_row),
            ];
            for (label, active, room) in rows {
                cases.push(case(
                    format!(
                        "{component}(House, {label:?}, active {active}) {}px wide",
                        room.0
                    ),
                    room,
                    move |theme| {
                        if indented {
                            components::nav_item_indented(IconName::House, label, active, (), theme)
                        } else {
                            components::nav_item(IconName::House, label, active, (), theme)
                        }
                    },
                ));
            }
        }
        "tooltip" => cases.push(case(
            "tooltip(body(\"Hover me\"), \"The whole name\", Right), closed",
            (200.0, 100.0),
            |theme| {
                components::tooltip(
                    crate::primitives::body("Hover me", theme),
                    "The whole name",
                    TooltipPosition::Right,
                    theme,
                )
            },
        )),
        "popover_panel" => cases.push(case(
            "popover_panel(button(body(\"Open\")), body(\"Inside\"), closed, PanelOptions::default())",
            (400.0, 300.0),
            |theme| {
                components::popover_panel(
                    button(crate::primitives::body("Open", theme)).on_press(()),
                    crate::primitives::body("Inside", theme),
                    false,
                    |_| (),
                    PanelOptions::default(),
                    theme,
                )
            },
        )),
        "text_ellipsis" => {
            let lines = [
                ("Short", 200.0),
                ("A line long enough to be cut at this width", 120.0),
            ];
            for (line, width) in lines {
                cases.push(case(
                    format!("text_ellipsis({line:?}) {width}px wide"),
                    (width, 60.0),
                    move |theme| crate::primitives::text_ellipsis(line, theme).into(),
                ));
            }
        }
        "nav_item_rail_with-options" => {
            for (icon, label) in RAIL_NAMES {
                for active in [false, true] {
                    cases.push(case(
                        format!(
                            "nav_item_rail_with({icon:?}, {label:?}, active {active}, cut_label \
                             accent_active fill) 56px wide"
                        ),
                        (56.0, 200.0),
                        move |theme| rail_entry_opted(icon, label, active, None, theme),
                    ));
                }
            }
            cases.push(case(
                "nav_item_rail_with(Database, \"Repositories\", active false, Count(120), \
                 cut_label accent_active fill) 56px wide",
                (56.0, 200.0),
                |theme| {
                    rail_entry_opted(
                        IconName::Database,
                        "Repositories",
                        false,
                        Some(NavBadge::Count(120)),
                        theme,
                    )
                },
            ));
        }
        "sidebar_rail_with-options" => {
            for wide in [false, true] {
                cases.push(case(
                    format!(
                        "sidebar_rail_with(Gear, opted nav_item_rail_with × {RAIL_NAMES:?}, the \
                         first open, bottom icon_button(Moon), wide {wide} fill keys)"
                    ),
                    (240.0, 400.0),
                    move |theme| {
                        let entries = RAIL_NAMES
                            .iter()
                            .enumerate()
                            .map(|(i, (icon, label))| {
                                rail_entry_opted(*icon, label, i == 0, None, theme)
                            })
                            .collect();
                        let bottom =
                            vec![crate::primitives::icon_button(IconName::Moon, (), theme)];
                        rail_opted(entries, bottom, wide, theme)
                    },
                ));
            }
        }
        "nav_item_with-options" => {
            let rows = [
                ("Updates", Some(NavBadge::Count(3)), false, row),
                (
                    "Software updates available",
                    Some(NavBadge::Count(12)),
                    true,
                    row,
                ),
                (
                    "Software updates available",
                    Some(NavBadge::Count(12)),
                    false,
                    narrow_row,
                ),
                ("Library", None, false, row),
            ];
            for (label, badge, active, room) in rows {
                cases.push(case(
                    format!(
                        "nav_item_with(ArrowsClockwise, {label:?}, active {active}, {badge:?}, \
                         cut_label) {}px wide",
                        room.0
                    ),
                    room,
                    move |theme| {
                        row_opted(
                            IconName::ArrowsClockwise,
                            label,
                            active,
                            badge.clone(),
                            theme,
                        )
                    },
                ));
            }
        }
        other => panic!("no fixtures for {other}"),
    }
    cases
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/render")
}

/// Whether this run rewrites the goldens (`HYPRNUX_GOLDEN=bless`).
fn blessing() -> bool {
    match std::env::var(BLESS_ENV) {
        Err(std::env::VarError::NotPresent) => false,
        Ok(value) if value == "bless" => true,
        other => panic!("{BLESS_ENV} takes only \"bless\" (or nothing), not {other:?}"),
    }
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The fonts every golden is measured with, hashed: an input of each.
fn fonts_digest() -> String {
    let mut all = Vec::new();
    for bytes in crate::fonts::EMBEDDED {
        all.extend_from_slice(bytes);
    }
    all.extend_from_slice(crate::icons::PHOSPHOR_FONT_BYTES);
    sha256(&all)
}

/// `component`'s golden in each theme: its fixtures recorded one after the
/// other, compared with the file (or written, when blessing).
fn check(component: &str) {
    let mut failures = Vec::new();
    for (theme_name, dark) in [("dark", true), ("light", false)] {
        let mut theme = HyprnuxTheme::new(true);
        theme.set_dark(dark);
        let cases = cases(component);
        let fixture: String = cases
            .iter()
            .map(|case| format!("{} in {:?}, {theme_name}\n", case.name, case.room))
            .collect();
        let mut actual = format!(
            "# inputs sha256: fixture={} fonts={}\n\
             # render golden of {component}, {theme_name} theme; accept a change with \
             {BLESS_ENV}=bless cargo test render_golden, committed on its own\n",
            sha256(fixture.as_bytes()),
            fonts_digest()
        );
        for case in &cases {
            actual.push_str(&format!("== {}\n", case.name));
            actual.push_str(&record((case.build)(&theme), case.room, &theme));
        }
        let path = golden_dir().join(format!("{component}-{theme_name}.txt"));
        let expected = std::fs::read_to_string(&path).ok();
        if expected.as_deref() == Some(actual.as_str()) {
            continue;
        }
        if blessing() {
            std::fs::create_dir_all(golden_dir()).expect("the golden folder can be made");
            std::fs::write(&path, &actual).expect("the golden can be written");
            continue;
        }
        let first_difference = match &expected {
            None => "no golden yet".to_string(),
            Some(expected) => expected
                .lines()
                .zip(actual.lines())
                .enumerate()
                .find(|(_, (old, new))| old != new)
                .map_or_else(
                    || "one is longer than the other".to_string(),
                    |(at, (old, new))| format!("line {}:\n- {old}\n+ {new}", at + 1),
                ),
        };
        failures.push(format!("{}: {first_difference}", path.display()));
    }
    assert!(
        failures.is_empty(),
        "render golden {component} differs; if the change is intended, accept it with \
         `{BLESS_ENV}=bless cargo test render_golden` and commit the goldens on their own, \
         naming the apps whose screens change\n\n{}",
        failures.join("\n\n")
    );
}

#[test]
fn nav_item_rail() {
    check("nav_item_rail");
}

#[test]
fn nav_item_rail_tinted() {
    check("nav_item_rail_tinted");
}

#[test]
fn nav_item_rail_with_badge() {
    check("nav_item_rail_with_badge");
}

#[test]
fn nav_item_rail_disabled() {
    check("nav_item_rail_disabled");
}

#[test]
fn sidebar_rail() {
    check("sidebar_rail");
}

#[test]
fn nav_item_with_badge() {
    check("nav_item_with_badge");
}

#[test]
fn nav_item() {
    check("nav_item");
}

#[test]
fn nav_item_indented() {
    check("nav_item_indented");
}

#[test]
fn tooltip() {
    check("tooltip");
}

#[test]
fn popover_panel() {
    check("popover_panel");
}

#[test]
fn text_ellipsis() {
    check("text_ellipsis");
}

#[test]
fn nav_item_rail_with_options() {
    check("nav_item_rail_with-options");
}

#[test]
fn sidebar_rail_with_options() {
    check("sidebar_rail_with-options");
}

#[test]
fn nav_item_with_options() {
    check("nav_item_with-options");
}

/// The folder holds the goldens of [`COMPONENTS`] and nothing else.
#[test]
fn every_render_golden_belongs_to_a_component() {
    let Ok(entries) = std::fs::read_dir(golden_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let known = COMPONENTS.iter().any(|component| {
            name == format!("{component}-dark.txt") || name == format!("{component}-light.txt")
        });
        assert!(known, "tests/golden/render/{name} is no component's golden");
    }
}
