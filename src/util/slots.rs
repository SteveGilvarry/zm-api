//! Limited places, counted per user: WebRTC sessions
//! (`streaming.webrtc.max_connections`, shared by the WebSocket signalling
//! sessions and WHEP) and event exports.
//!
//! A piece of work takes a [`UserSlot`] before it starts and gives it back
//! when it ends (the slot's drop). Taking one happens under a lock, so two
//! starting together can't both slip under the limit.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// Slots held, by user id.
#[derive(Debug, Default)]
pub struct UserSlots(Mutex<HashMap<u32, usize>>);

/// A held slot; dropping it frees the slot.
#[derive(Debug)]
pub struct UserSlot {
    slots: Arc<UserSlots>,
    uid: u32,
}

impl UserSlots {
    fn held(&self) -> MutexGuard<'_, HashMap<u32, usize>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A slot for `uid`, or `None` when `limit` are in use or `uid` alone holds
    /// `per_user`.
    pub fn try_acquire(
        self: &Arc<Self>,
        limit: usize,
        uid: u32,
        per_user: usize,
    ) -> Option<UserSlot> {
        let mut held = self.held();
        let mine = held.get(&uid).copied().unwrap_or(0);
        if held.values().sum::<usize>() >= limit || mine >= per_user {
            return None;
        }
        held.insert(uid, mine + 1);
        Some(UserSlot {
            slots: Arc::clone(self),
            uid,
        })
    }

    pub fn in_use(&self) -> usize {
        self.held().values().sum()
    }
}

impl Drop for UserSlot {
    fn drop(&mut self) {
        let mut held = self.slots.held();
        if let Some(n) = held.get_mut(&self.uid) {
            *n -= 1;
            if *n == 0 {
                held.remove(&self.uid);
            }
        }
    }
}

/// The most of `limit` slots one user may hold: three quarters, so a wall of
/// cameras fits and one account still can't keep everybody else out.
pub fn per_user_share(limit: usize) -> usize {
    limit - limit / 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_stop_at_the_limit_and_come_back() {
        let slots = Arc::new(UserSlots::default());
        let a = slots.try_acquire(2, 1, 99).expect("first");
        let _b = slots.try_acquire(2, 1, 99).expect("second");
        assert!(slots.try_acquire(2, 1, 99).is_none());
        drop(a);
        assert_eq!(slots.in_use(), 1);
        assert!(slots.try_acquire(2, 1, 99).is_some());
        assert!(Arc::new(UserSlots::default())
            .try_acquire(0, 1, 99)
            .is_none());
    }

    #[test]
    fn concurrent_starts_never_pass_the_limit() {
        let slots = Arc::new(UserSlots::default());
        let held: Vec<_> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..64)
                .map(|_| s.spawn(|| slots.try_acquire(10, 1, 99)))
                .collect();
            hs.into_iter().filter_map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(held.len(), 10);
        assert_eq!(slots.in_use(), 10);
        drop(held);
        assert_eq!(slots.in_use(), 0);
    }

    #[test]
    fn one_user_cannot_take_every_slot() {
        let slots = Arc::new(UserSlots::default());
        let mine: Vec<_> = (0..5).filter_map(|_| slots.try_acquire(4, 7, 3)).collect();
        assert_eq!(mine.len(), 3);
        let other = slots.try_acquire(4, 8, 3).expect("another user gets in");
        assert!(
            slots.try_acquire(4, 9, 3).is_none(),
            "the total still holds"
        );
        drop(mine);
        drop(other);
        assert_eq!(slots.in_use(), 0);
        assert!(slots.try_acquire(4, 7, 3).is_some());
    }

    #[test]
    fn the_per_user_share_leaves_room_for_others() {
        assert_eq!(per_user_share(100), 75);
        assert_eq!(per_user_share(10), 8);
        // Too few to divide.
        assert_eq!(per_user_share(2), 2);
        assert_eq!(per_user_share(1), 1);
        assert_eq!(per_user_share(0), 0);
    }
}
