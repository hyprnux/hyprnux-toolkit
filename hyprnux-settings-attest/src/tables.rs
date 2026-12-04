//! The tables of the capability extraction (stores, elevated targets, live
//! sources, components, system program names), as constants. Changing a
//! row is a change of the rules: it changes page digests, so it re-signs
//! the pages concerned.

use crate::capabilities::{Class, Right};

/// One row of the stores table: a store a writing control can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreRow {
    /// The store's name, as a manifest's `store` names it.
    pub store: &'static str,
    /// The item it adds, with its right and class; `None`: a read-only
    /// store, which adds nothing.
    pub item: Option<(&'static str, Right, Class)>,
    /// The path it adds to `writes`, when it has one.
    pub writes: Option<&'static str>,
}

/// The stores table.
pub const STORES: &[StoreRow] = &[
    StoreRow {
        store: "shell",
        item: Some(("store:shell", Right::Shared, Class::User)),
        writes: Some("~/.config/hyprnux-shell/config.json"),
    },
    StoreRow {
        store: "appearance",
        item: Some(("store:appearance", Right::Shared, Class::User)),
        writes: Some("~/.config/hyprnux/appearance.json"),
    },
    StoreRow {
        store: "hyprland",
        item: Some(("store:hyprland", Right::Shared, Class::User)),
        writes: Some("~/.config/hyprnux/hyprland.json"),
    },
    StoreRow {
        store: "special-workspaces",
        item: Some(("store:special-workspaces", Right::Shared, Class::User)),
        writes: Some("~/.config/hyprnux/special-workspaces.json"),
    },
    StoreRow {
        store: "appearance-state",
        item: None,
        writes: None,
    },
    StoreRow {
        store: "login-status",
        item: None,
        writes: None,
    },
    StoreRow {
        store: "system",
        item: None,
        writes: None,
    },
    StoreRow {
        store: "system-locale",
        item: Some((
            "elevated:store:system-locale",
            Right::Elevated,
            Class::System,
        )),
        writes: Some("/etc/locale.conf"),
    },
    StoreRow {
        store: "system-keyboard",
        item: Some((
            "elevated:store:system-keyboard",
            Right::Elevated,
            Class::System,
        )),
        writes: Some("/etc/X11/xorg.conf.d/00-keyboard.conf"),
    },
    StoreRow {
        store: "system-time",
        item: Some(("elevated:store:system-time", Right::Elevated, Class::System)),
        writes: None,
    },
    StoreRow {
        store: "time-servers",
        item: Some(("elevated:store:time-servers", Right::Elevated, Class::Root)),
        writes: Some("/etc/hyprnux/chrony.d/sources.conf"),
    },
    StoreRow {
        store: "firewall",
        item: Some(("elevated:store:firewall", Right::Elevated, Class::Root)),
        writes: Some("/etc/hyprnux/firewall.d/hyprnux-settings.nft"),
    },
    // The two systemd drop-ins the sleep settings write through the
    // root helper, one path each.
    StoreRow {
        store: "sleep-operation",
        item: Some((
            "elevated:store:sleep-operation",
            Right::Elevated,
            Class::Root,
        )),
        writes: Some("/etc/systemd/logind.conf.d/80-hyprnux-settings.conf"),
    },
    StoreRow {
        store: "sleep-delay",
        item: Some(("elevated:store:sleep-delay", Right::Elevated, Class::Root)),
        writes: Some("/etc/systemd/sleep.conf.d/80-hyprnux-settings.conf"),
    },
    // The login screen's file, written whole through the root
    // helper from an elevated section of a trusted page (the face and
    // security key pages' « Connexion » lists).
    StoreRow {
        store: "login",
        item: Some(("elevated:store:login", Right::Elevated, Class::Root)),
        writes: Some("/etc/hyprnux-login/login.json"),
    },
];

/// The stores table's row of `store`.
pub fn store(store: &str) -> Option<&'static StoreRow> {
    STORES.iter().find(|row| row.store == store)
}

/// The elevated target of a control on the `shell` store.
pub const SHELL_SYSTEM: (&str, &str) = ("elevated:shell-system", "/etc/hyprnux-shell/config.json");
/// The elevated target of a control on the `appearance` store.
pub const APPEARANCE_SYSTEM: (&str, &str) =
    ("elevated:appearance-system", "/etc/hyprnux/appearance.json");
/// The closed list of files an elevated page may name as its
/// `configFile`.
pub const ELEVATED_FILES: &[&str] = &["/etc/hyprnux-login/login.json"];
/// The closed list of folders an `image_import` may import `into`
/// (the loader's check; the extraction lists any `into`).
pub const ELEVATED_IMAGE_FOLDERS: &[&str] = &[
    "/usr/share/backgrounds/hyprnux-login",
    "/usr/share/hyprnux/logos",
];

/// One row of the live sources table: a live source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceRow {
    /// The source's name, as a control's `source` names it.
    pub name: &'static str,
    /// Whether it writes anything.
    pub writes: bool,
    /// The right and class of binding it (`source:<name>`).
    pub bind: (Right, Class),
    /// The class of its actions unless `actions` lists them.
    pub default: Class,
    /// Actions of another class than `default`.
    pub actions: &'static [(&'static str, Class)],
}

const fn reader(name: &'static str) -> SourceRow {
    SourceRow {
        name,
        writes: false,
        bind: (Right::Own, Class::ReadOnly),
        default: Class::ReadOnly,
        actions: &[],
    }
}

const fn writer(
    name: &'static str,
    bind: Class,
    default: Class,
    actions: &'static [(&'static str, Class)],
) -> SourceRow {
    SourceRow {
        name,
        writes: true,
        bind: (Right::Account, bind),
        default,
        actions,
    }
}

/// The live sources table.
pub const SOURCES: &[SourceRow] = &[
    reader("fonts"),
    reader("apps"),
    reader("i18n"),
    reader("palette"),
    reader("themes"),
    reader("keyboard"),
    reader("images"),
    reader("outputs"),
    reader("icons"),
    reader("pets"),
    reader("workspacePins"),
    reader("petState"),
    reader("provider"),
    writer(
        "network",
        Class::System,
        Class::System,
        &[
            ("details", Class::ReadOnly),
            ("scan", Class::ReadOnly),
            ("share-close", Class::ReadOnly),
            ("join-hidden", Class::ReadOnly),
            ("wireguard-setup", Class::ReadOnly),
            ("import-setup", Class::ReadOnly),
            ("share", Class::User),
        ],
    ),
    writer(
        "keybinds",
        Class::User,
        Class::User,
        &[
            ("details", Class::ReadOnly),
            ("sharedKeys", Class::ReadOnly),
        ],
    ),
    writer(
        "glass",
        Class::User,
        Class::User,
        &[("details", Class::ReadOnly)],
    ),
    writer(
        "locale",
        Class::User,
        Class::User,
        &[("installRegion", Class::Root)],
    ),
    writer(
        "users",
        Class::System,
        Class::Root,
        &[
            ("show", Class::ReadOnly),
            ("details", Class::ReadOnly),
            ("create-setup", Class::ReadOnly),
            ("delete-setup", Class::ReadOnly),
            ("groups-setup", Class::ReadOnly),
            ("password-setup", Class::ReadOnly),
            ("sign-out", Class::System),
        ],
    ),
    writer("defaultApps", Class::User, Class::User, &[]),
    writer(
        "repositories",
        Class::User,
        Class::Root,
        &[
            ("show", Class::ReadOnly),
            ("details", Class::ReadOnly),
            ("add-setup", Class::ReadOnly),
        ],
    ),
    writer(
        "flatpak",
        Class::User,
        Class::User,
        &[("details", Class::ReadOnly)],
    ),
    writer("specialWorkspaces", Class::User, Class::User, &[]),
    writer("petActions", Class::User, Class::User, &[]),
    writer("avahi", Class::Root, Class::Root, &[]),
    writer("loginScreen", Class::User, Class::Root, &[]),
    writer("pointing", Class::User, Class::User, &[]),
    writer("gestures", Class::User, Class::User, &[]),
    // fprintd: Settings adds no polkit rule and no helper, fprintd
    // asks the person's own password itself, so a plain user's class. The
    // three that only open a sheet or read again change nothing.
    writer(
        "fingerprint",
        Class::User,
        Class::User,
        &[
            ("show", Class::ReadOnly),
            ("retry-service", Class::ReadOnly),
            ("enroll-setup", Class::ReadOnly),
        ],
    ),
    // FIDO2 security keys for pam_u2f: adding and removing a key
    // write the account's file under /etc through the administrator helper,
    // so `root`. A rename writes only the person's own names file. The
    // rest only read again or open and close a form (a form's `cancel`
    // too, so that a page whose adding is locked can still close it).
    writer(
        "securityKey",
        Class::User,
        Class::Root,
        &[
            ("show", Class::ReadOnly),
            ("enroll-setup", Class::ReadOnly),
            ("enroll-cancel", Class::ReadOnly),
            ("cancel", Class::ReadOnly),
            ("rename-setup", Class::ReadOnly),
            ("rename", Class::User),
        ],
    ),
    // Face unlock through gazed: enrolling and deleting a face
    // go to gazed, a root service on the system bus, which asks polkit
    // itself (`manage-faces`, an administrator's password today).
    // Settings adds no rule and no helper, like the Store for `packages`,
    // so `system`; `user` once gazed lets a person manage their own face.
    // Turning the service on and off is the exception: `turnOn` and
    // `turnOff` run as root through the administrator helper, and the
    // switch's own key `on` is judged like them, as avahi's are.
    // The rest only read again or open and close the sheet (a form's
    // `cancel` too, which also gives gazed's claim back).
    writer(
        "face",
        Class::User,
        Class::System,
        &[
            ("on", Class::Root),
            ("turnOn", Class::Root),
            ("turnOff", Class::Root),
            ("show", Class::ReadOnly),
            ("retry-service", Class::ReadOnly),
            ("enroll-setup", Class::ReadOnly),
            ("enroll-cancel", Class::ReadOnly),
            ("cancel", Class::ReadOnly),
        ],
    ),
    // Secure Boot through hyprnux-secureboot: `prepare`, `enroll`,
    // `verify` and `firmwareSetup` are Settings' built-in root actions,
    // run by run-action under pkexec, so `root`. The person's word that
    // they hold their recovery key is kept in the window and runs nothing.
    writer(
        "secureBoot",
        Class::User,
        Class::Root,
        &[("haveRecoveryKey", Class::ReadOnly)],
    ),
    // The Store's headless install: Settings runs the Store as
    // the person, never a root program; the Store asks the password
    // through its own pkexec. So the class of an install is `system` (the
    // Store applies its own rule and polkit), and a page that binds it
    // needs the system's rights. Cancelling it and opening the Store's
    // Updates page act under the account only.
    writer(
        "packages",
        Class::System,
        Class::System,
        &[("cancel", Class::User), ("open-store-updates", Class::User)],
    ),
    // Settings' own "Unverified pages" list: reserved to
    // Settings' pages; its switch writes the account bypass file.
    writer(
        "unverifiedPages",
        Class::User,
        Class::User,
        &[("details", Class::ReadOnly)],
    ),
];

/// The row a source the table does not know is read with (the loader
/// refuses it; the extraction stays total and conservative): it
/// writes, binds as `root` and its actions are `root`.
pub const UNKNOWN_SOURCE: SourceRow = writer("", Class::Root, Class::Root, &[]);

/// The live sources table's row of `name` ([`UNKNOWN_SOURCE`] for a name it lacks).
pub fn source(name: &str) -> &'static SourceRow {
    SOURCES
        .iter()
        .find(|row| row.name == name)
        .unwrap_or(&UNKNOWN_SOURCE)
}

impl SourceRow {
    /// The class of its action `id`.
    pub fn action_class(&self, id: &str) -> Class {
        self.actions
            .iter()
            .find(|(name, _)| *name == id)
            .map_or(self.default, |(_, class)| *class)
    }

    /// The right an action of `class` of this source needs:
    /// `readOnly` or `user` → `account` (`own` for a source that writes
    /// nothing), `system` → `system`, `root` → `elevated`.
    pub fn action_right(&self, class: Class) -> Right {
        match class {
            Class::ReadOnly | Class::User if !self.writes => Right::Own,
            Class::ReadOnly | Class::User => Right::Account,
            Class::System => Right::System,
            Class::Root => Right::Elevated,
        }
    }
}

/// The components table: name → class and right.
pub const COMPONENTS: &[(&str, Class, Right)] = &[
    ("network.join@1", Class::System, Right::System),
    ("network.hotspot@1", Class::System, Right::System),
    ("network.import@1", Class::System, Right::System),
    ("network.secrets@1", Class::System, Right::System),
    ("network.record@1", Class::System, Right::System),
    ("network.scan@1", Class::ReadOnly, Right::Account),
    ("users.password@1", Class::Root, Right::Root),
    ("users.yescrypt@1", Class::ReadOnly, Right::Account),
    ("users.record@1", Class::System, Right::System),
    ("pointing.takeBack@1", Class::User, Right::Exec),
    ("pointing.measure@1", Class::User, Right::Exec),
    ("keybinds.reconcile@1", Class::User, Right::Exec),
    ("glass.collection@1", Class::User, Right::Exec),
    ("display.arrangement@1", Class::User, Right::Exec),
];

/// The components table's class and right of `component` (`root` for one the table lacks:
/// conservative).
pub fn component(component: &str) -> (Class, Right) {
    COMPONENTS
        .iter()
        .find(|(name, _, _)| *name == component)
        .map_or((Class::Root, Right::Root), |(_, class, right)| {
            (*class, *right)
        })
}

/// The program names that always mean class `system`.
pub const SYSTEM_TOKENS: &[&str] = &[
    "pkexec",
    "sudo",
    "run0",
    "su",
    "doas",
    "machinectl",
    "pkttyagent",
];

/// The `busctl` verbs that only read.
pub const BUSCTL_READ_VERBS: &[&str] = &["get-property", "introspect", "list", "status", "tree"];

/// The built-in provider ids shipped or reserved by v1.
pub const BUILT_IN_PROVIDERS: &[&str] = &[
    "json", "hyprland", "ini", "lua-data", "kv", "lines", "grammar",
];

/// System bus calls of class `readOnly` (`dbus` executors): interface and
/// member.
pub const READ_ONLY_DBUS: &[(&str, &str)] = &[
    ("org.freedesktop.DBus.Properties", "Get"),
    ("org.freedesktop.DBus.Properties", "GetAll"),
    ("org.freedesktop.DBus.Introspectable", "Introspect"),
    ("org.freedesktop.DBus.Peer", "Ping"),
];

/// The writing control types; `list` and `keybind` only without
/// `source`, `accel_curve` only with `"editor": true` (see
/// [`crate::capabilities`]).
pub const WRITING_TYPES: &[&str] = &[
    "toggle",
    "slider",
    "number",
    "dropdown",
    "segmented",
    "color",
    "text",
    "time",
    "password",
    "list",
    "widget_layout",
    "override_map",
    "keys_by_value",
    "display_arrangement",
    "keybind",
    "button",
    "image_import",
    "accel_curve",
];
