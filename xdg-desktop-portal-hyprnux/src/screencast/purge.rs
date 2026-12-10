//! A one-time purge of the restore tokens the portal frontend stored before
//! the relay existed.
//!
//! Until the relay is the ScreenCast backend, xdph hands apps restore tokens
//! and the portal frontend (`xdg-desktop-portal`) keeps each of them in the
//! `screencast` table of the user's permission store, under the app id it
//! found for the caller. That app id is forgeable, and a token in the store
//! lets whoever presents it skip the picker. The relay never hands a token to
//! an app (see `docs/screencast-relay.md`), so what is stored already would be
//! the one way left to share without a picker: at its first start the relay
//! empties that table, `List` then `Delete` for each entry, and writes a
//! marker in its state folder so it never does it again.
//!
//! It runs on a thread of its own after the relay is on the bus, so it never
//! delays the portal. A failure (no permission store, an entry that will not
//! go, a marker that cannot be written) is logged and changes nothing else:
//! the marker is not written, and the next start tries again.

use std::thread;

use zbus::blocking::Connection;

use crate::store::Store;

/// The user's permission store, which the portal frontend writes to.
pub const STORE_NAME: &str = "org.freedesktop.impl.portal.PermissionStore";
pub const STORE_PATH: &str = "/org/freedesktop/impl/portal/PermissionStore";
pub const STORE_INTERFACE: &str = "org.freedesktop.impl.portal.PermissionStore";
/// The table the portal frontend keeps ScreenCast restore tokens in.
pub const TABLE: &str = "screencast";
/// The error a permission store answers for a table that does not exist.
const NO_SUCH_TABLE: &str = "org.freedesktop.portal.Error.NotFound";

/// Why a call to the permission store did not work.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// The table is not there: nothing was ever stored in it.
    NoTable,
    /// Anything else: no permission store, an error, an unreadable answer.
    Other(String),
}

/// What the purge needs from the permission store, for its table.
pub trait Tokens {
    /// The ids of every entry of the table.
    fn list(&self) -> Result<Vec<String>, Failure>;
    fn delete(&self, id: &str) -> Result<(), Failure>;
}

/// How a run of the purge ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Purge {
    /// An earlier run did it (the marker is there): nothing was asked.
    AlreadyDone,
    /// The table is empty now, after this many entries were deleted, and the
    /// marker is written.
    Emptied(usize),
    /// Not done, and not marked: tried again at the next start.
    Failed(String),
}

/// Empties the table once. Every entry is tried even when one fails, so that
/// a single stubborn one does not keep the others.
pub fn purge_once(store: &Store, tokens: &dyn Tokens) -> Purge {
    if store.purge_done() {
        return Purge::AlreadyDone;
    }
    let ids = match tokens.list() {
        Ok(ids) => ids,
        Err(Failure::NoTable) => Vec::new(),
        Err(Failure::Other(why)) => return Purge::Failed(format!("cannot list: {why}")),
    };
    let mut deleted = 0;
    let mut failed = None;
    for id in &ids {
        match tokens.delete(id) {
            Ok(()) => deleted += 1,
            // Gone already (another process emptied it): as good as deleted.
            Err(Failure::NoTable) => {}
            Err(Failure::Other(why)) => failed = Some(why),
        }
    }
    if let Some(why) = failed {
        return Purge::Failed(format!("cannot delete an entry: {why}"));
    }
    match store.mark_purged() {
        Ok(()) => Purge::Emptied(deleted),
        Err(e) => Purge::Failed(format!("cannot write the marker: {e}")),
    }
}

/// The permission store on the session bus.
struct Bus {
    connection: Connection,
}

fn failure(error: zbus::Error) -> Failure {
    match error {
        zbus::Error::MethodError(name, _, _) if name.as_str() == NO_SUCH_TABLE => Failure::NoTable,
        other => Failure::Other(other.to_string()),
    }
}

impl Tokens for Bus {
    fn list(&self) -> Result<Vec<String>, Failure> {
        let reply = self
            .connection
            .call_method(
                Some(STORE_NAME),
                STORE_PATH,
                Some(STORE_INTERFACE),
                "List",
                &(TABLE,),
            )
            .map_err(failure)?;
        let ids = reply.body().deserialize::<Vec<String>>();
        ids.map_err(|e| Failure::Other(format!("unreadable list ({e})")))
    }

    fn delete(&self, id: &str) -> Result<(), Failure> {
        self.connection
            .call_method(
                Some(STORE_NAME),
                STORE_PATH,
                Some(STORE_INTERFACE),
                "Delete",
                &(TABLE, id),
            )
            .map(|_| ())
            .map_err(failure)
    }
}

/// Runs the purge on a thread of its own, once per start of the relay, and
/// says how it went. The lines name no app: the entries are tokens, and their
/// ids are not logged.
pub fn spawn(connection: Connection, store: Option<Store>) {
    const PREFIX: &str = "xdg-desktop-portal-hyprnux-screencast";
    let Some(store) = store else {
        eprintln!("{PREFIX}: no state folder, not emptying the stored restore tokens");
        return;
    };
    thread::spawn(move || match purge_once(&store, &Bus { connection }) {
        Purge::AlreadyDone => {}
        Purge::Emptied(0) => eprintln!("{PREFIX}: no restore token was stored by the portal"),
        Purge::Emptied(n) => {
            eprintln!("{PREFIX}: forgot {n} restore token(s) the portal had stored")
        }
        Purge::Failed(why) => {
            eprintln!("{PREFIX}: could not empty the stored restore tokens ({why}), will retry at the next start")
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyprnux_appearance::testing::ScratchDir;
    use std::cell::RefCell;

    /// A permission store in memory: the entries of the table, a call log, and
    /// what to refuse.
    #[derive(Default)]
    struct Fake {
        ids: RefCell<Vec<String>>,
        calls: RefCell<Vec<String>>,
        no_table: bool,
        list_fails: bool,
        stubborn: Option<String>,
    }

    impl Fake {
        fn with(ids: &[&str]) -> Self {
            Self {
                ids: RefCell::new(ids.iter().map(|s| s.to_string()).collect()),
                ..Self::default()
            }
        }
    }

    impl Tokens for Fake {
        fn list(&self) -> Result<Vec<String>, Failure> {
            self.calls.borrow_mut().push("list".to_string());
            if self.list_fails {
                return Err(Failure::Other("no such service".to_string()));
            }
            if self.no_table {
                return Err(Failure::NoTable);
            }
            Ok(self.ids.borrow().clone())
        }

        fn delete(&self, id: &str) -> Result<(), Failure> {
            self.calls.borrow_mut().push(format!("delete {id}"));
            if self.stubborn.as_deref() == Some(id) {
                return Err(Failure::Other("not today".to_string()));
            }
            self.ids.borrow_mut().retain(|i| i != id);
            Ok(())
        }
    }

    fn fresh(label: &str) -> (ScratchDir, Store) {
        let scratch = ScratchDir::new(label);
        let store = Store::new(scratch.path().join("state").join("hyprnux"));
        (scratch, store)
    }

    #[test]
    fn the_table_is_emptied_once_and_marked() {
        let (_scratch, store) = fresh("purge-once");
        let tokens = Fake::with(&["t1", "t2", "t3"]);
        assert_eq!(purge_once(&store, &tokens), Purge::Emptied(3));
        assert!(tokens.ids.borrow().is_empty());
        assert!(store.purge_done());
        assert_eq!(
            *tokens.calls.borrow(),
            vec!["list", "delete t1", "delete t2", "delete t3"]
        );
        // The next start asks nothing, even if the portal stored more since.
        let later = Fake::with(&["t4"]);
        assert_eq!(purge_once(&store, &later), Purge::AlreadyDone);
        assert!(later.calls.borrow().is_empty());
        assert_eq!(*later.ids.borrow(), vec!["t4".to_string()]);
    }

    #[test]
    fn a_table_that_does_not_exist_is_an_empty_one() {
        let (_scratch, store) = fresh("purge-no-table");
        let tokens = Fake {
            no_table: true,
            ..Fake::default()
        };
        assert_eq!(purge_once(&store, &tokens), Purge::Emptied(0));
        assert!(store.purge_done());
    }

    #[test]
    fn a_store_that_cannot_be_listed_leaves_no_marker() {
        let (_scratch, store) = fresh("purge-no-list");
        let tokens = Fake {
            list_fails: true,
            ..Fake::with(&["t1"])
        };
        assert!(matches!(purge_once(&store, &tokens), Purge::Failed(_)));
        assert!(!store.purge_done());
        assert_eq!(*tokens.ids.borrow(), vec!["t1".to_string()]);
        // Tried again at the next start, and then it works.
        let tokens = Fake::with(&["t1"]);
        assert_eq!(purge_once(&store, &tokens), Purge::Emptied(1));
        assert!(store.purge_done());
    }

    #[test]
    fn an_entry_that_will_not_go_keeps_the_marker_away_but_not_the_other_entries() {
        let (_scratch, store) = fresh("purge-stubborn");
        let tokens = Fake {
            stubborn: Some("t2".to_string()),
            ..Fake::with(&["t1", "t2", "t3"])
        };
        assert!(matches!(purge_once(&store, &tokens), Purge::Failed(_)));
        assert!(!store.purge_done());
        assert_eq!(*tokens.ids.borrow(), vec!["t2".to_string()]);
        assert_eq!(
            *tokens.calls.borrow(),
            vec!["list", "delete t1", "delete t2", "delete t3"]
        );
    }

    #[test]
    fn a_marker_that_cannot_be_written_is_a_failure_not_a_crash() {
        let (scratch, store) = fresh("purge-no-marker");
        // The state folder is a file: nothing can be written in it.
        std::fs::create_dir_all(scratch.path().join("state")).unwrap();
        std::fs::write(scratch.path().join("state").join("hyprnux"), b"in the way").unwrap();
        let tokens = Fake::with(&["t1"]);
        assert!(matches!(purge_once(&store, &tokens), Purge::Failed(_)));
        assert!(!store.purge_done());
    }

    #[test]
    fn the_names_are_the_permission_stores() {
        assert_eq!(STORE_NAME, STORE_INTERFACE);
        assert_eq!(
            STORE_PATH,
            format!("/{}", STORE_NAME.replace('.', "/")),
            "the object path follows the name"
        );
        assert_eq!(TABLE, "screencast");
    }
}
