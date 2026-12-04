//! The D-Bus face: `org.freedesktop.impl.portal.Settings` on
//! `org.freedesktop.impl.portal.desktop.hyprnux`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use zbus::object_server::SignalEmitter;
use zbus::zvariant::Value;
use zbus::{interface, DBusError};

use crate::snapshot::Snapshot;

pub const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.hyprnux";
pub const OBJECT_PATH: &str = "/org/freedesktop/portal/desktop";
pub const INTERFACE: &str = "org.freedesktop.impl.portal.Settings";
pub const SIGNAL_SETTING_CHANGED: &str = "SettingChanged";

/// Shared, always-current published state.
pub type SharedSnapshot = Arc<Mutex<Snapshot>>;

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.freedesktop.portal.Error")]
pub enum PortalError {
    #[zbus(error)]
    ZBus(zbus::Error),
    /// The portal falls through to the next backend on this.
    NotFound(String),
}

pub struct Settings {
    state: SharedSnapshot,
}

impl Settings {
    pub fn new(state: SharedSnapshot) -> Self {
        Self { state }
    }

    fn current(&self) -> Snapshot {
        *self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[interface(name = "org.freedesktop.impl.portal.Settings")]
impl Settings {
    /// Interface version of the backend API.
    #[zbus(property(emits_changed_signal = "const"), name = "version")]
    fn version(&self) -> u32 {
        2
    }

    async fn read_all(
        &self,
        namespaces: Vec<String>,
    ) -> HashMap<String, HashMap<String, Value<'static>>> {
        self.current().read_all(&namespaces)
    }

    async fn read(&self, namespace: &str, key: &str) -> Result<Value<'static>, PortalError> {
        self.current().read(namespace, key).ok_or_else(|| {
            PortalError::NotFound(format!("Requested setting not found: {namespace} {key}"))
        })
    }

    #[zbus(signal)]
    async fn setting_changed(
        emitter: &SignalEmitter<'_>,
        namespace: &str,
        key: &str,
        value: Value<'_>,
    ) -> zbus::Result<()>;
}
