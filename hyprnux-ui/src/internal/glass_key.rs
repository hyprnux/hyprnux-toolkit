//! A glass surface's own key: one per widget instance, so two glass
//! surfaces never share a compositor item or the fallback shader's GPU
//! textures, whatever their callers call them. The `&'static str` a caller
//! passes is only a label (logs, the compositor item's name).
//!
//! The fallback shader's key ([`ScratchKey`]) lives in its widget's tree
//! state: it is allocated when the widget first appears and released when
//! that state is dropped (the widget left the view), so the scratch-texture
//! cache frees what it held. Only a key the cache actually holds
//! ([`note_cached`]) is reported released: a glass surface drawn by the
//! compositor, or never drawn at all, leaves nothing behind. The compositor
//! item needs no release: the registry drops every item a frame didn't
//! draw.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

static NEXT: AtomicU64 = AtomicU64::new(1);
static CACHED: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());
static RELEASED: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// A fresh instance number, never handed out twice in this process.
pub(crate) fn next() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The fallback shader's key into its scratch-texture cache — see the
/// module doc. A `shader::Program`'s state, so iced keeps one per widget
/// instance and drops it with the widget.
#[derive(Debug)]
pub(crate) struct ScratchKey(u64);

impl Default for ScratchKey {
    fn default() -> Self {
        Self(next())
    }
}

impl ScratchKey {
    pub(crate) fn id(&self) -> u64 {
        self.0
    }
}

impl Drop for ScratchKey {
    fn drop(&mut self) {
        let held = CACHED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
        if held {
            RELEASED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(self.0);
        }
    }
}

/// Records that the scratch-texture cache holds an entry for key `id`, so
/// its [`ScratchKey`]'s drop reports it released.
pub(crate) fn note_cached(id: u64) {
    CACHED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id);
}

/// Drops from `cache` every entry whose [`ScratchKey`] was released since
/// the last call.
pub(crate) fn evict_released<V>(cache: &mut HashMap<u64, V>) {
    let released = std::mem::take(&mut *RELEASED.lock().unwrap_or_else(PoisonError::into_inner));
    remove_released(cache, &released);
}

fn remove_released<V>(cache: &mut HashMap<u64, V>, released: &[u64]) {
    for id in released {
        cache.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two instances never share a key, even built the same way.
    #[test]
    fn two_instances_never_share_a_key() {
        let (a, b) = (ScratchKey::default(), ScratchKey::default());
        assert_ne!(a.id(), b.id());
        assert_ne!(next(), next());
    }

    /// A dropped key is reported released, and its cache entry goes with
    /// it while the live one stays.
    #[test]
    fn a_dropped_key_frees_its_entry_and_only_its_own() {
        let (kept, gone) = (ScratchKey::default(), ScratchKey::default());
        let (kept_id, gone_id) = (kept.id(), gone.id());
        note_cached(kept_id);
        note_cached(gone_id);
        drop(gone);
        assert!(RELEASED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&gone_id));
        let mut cache = HashMap::from([(kept_id, "kept"), (gone_id, "gone")]);
        remove_released(&mut cache, &[gone_id]);
        assert_eq!(cache, HashMap::from([(kept_id, "kept")]));
    }

    /// Opening and closing the same glass surface again and again leaves
    /// nothing behind in the cache.
    #[test]
    fn repeated_opens_and_closes_leave_nothing_behind() {
        let mut cache = HashMap::new();
        let mut released = Vec::new();
        for _ in 0..100 {
            let key = ScratchKey::default();
            note_cached(key.id());
            cache.insert(key.id(), ());
            released.push(key.id());
            drop(key);
        }
        remove_released(&mut cache, &released);
        assert!(cache.is_empty());
    }

    /// Keys the cache never held (a surface drawn by the compositor, or
    /// never drawn) leave nothing to release when they drop.
    #[test]
    fn keys_the_cache_never_held_leave_nothing_behind() {
        let ids: Vec<u64> = (0..100)
            .map(|_| {
                let key = ScratchKey::default();
                key.id()
            })
            .collect();
        let released = RELEASED.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(ids.iter().all(|id| !released.contains(id)));
        let cached = CACHED.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(ids.iter().all(|id| !cached.contains(id)));
    }
}
