//! TEST ONLY (`test-data` feature, turned on in dev-dependencies only):
//! the standard's shared vectors and fixtures, for the tests of the crates
//! that use this one. The bytes are read here, at this crate's own build,
//! so a test reads them wherever Cargo put this folder.

/// The root helper's command-line vectors (`tests/vectors/actions/argv.psv`).
pub const ACTIONS_ARGV_PSV: &str = include_str!("../tests/vectors/actions/argv.psv");

/// The root helper's status-line vectors
/// (`tests/vectors/actions/status.psv`).
pub const ACTIONS_STATUS_PSV: &str = include_str!("../tests/vectors/actions/status.psv");

/// The shared golden bundle (`tests/vectors/actions/bundle/golden.bundle`).
pub const GOLDEN_BUNDLE: &[u8] = include_bytes!("../tests/vectors/actions/bundle/golden.bundle");

/// The golden bundle's command line
/// (`tests/vectors/actions/bundle/golden.args`).
pub const GOLDEN_ARGS: &str = include_str!("../tests/vectors/actions/bundle/golden.args");

/// The netbox page's manifest
/// (`tests/fixtures/netbox/action-root-script.json`).
pub const NETBOX_MANIFEST: &[u8] =
    include_bytes!("../tests/fixtures/netbox/action-root-script.json");

/// The netbox page's English catalog (`tests/fixtures/netbox/locales/en.json`).
pub const NETBOX_CATALOG_EN: &[u8] = include_bytes!("../tests/fixtures/netbox/locales/en.json");

/// The netbox page's root script
/// (`tests/fixtures/netbox/settings-actions/set-hostname`).
pub const NETBOX_SET_HOSTNAME: &[u8] =
    include_bytes!("../tests/fixtures/netbox/settings-actions/set-hostname");
