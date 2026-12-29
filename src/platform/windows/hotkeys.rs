//! Global actions are identified by name on disk and by position on the private
//! session pipe. Native registration tokens are local to the tray window.
use super::{settings, tray};
use std::cell::Cell;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Global {
    Select,
    TogglePins,
    Ocr,
    AnnotateText,
    Pin,
    Save,
    Copy,
    Full,
    Color,
    Qr,
    Scroll,
}

impl Global {
    pub(super) const ALL: [Self; 11] = [
        Self::Select,
        Self::TogglePins,
        Self::Ocr,
        Self::AnnotateText,
        Self::Pin,
        Self::Save,
        Self::Copy,
        Self::Full,
        Self::Color,
        Self::Qr,
        Self::Scroll,
    ];
}

pub(super) const COUNT: usize = Global::ALL.len();
pub(super) type Chords = [String; COUNT];
type Key = (u32, u32);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Registration {
    id: i32,
    key: Key,
}

#[derive(Clone, Copy, Default)]
struct Registry {
    slots: [Option<Registration>; COUNT],
    last_id: i32,
}

thread_local! {
    static KEYS: Cell<Registry> = Cell::new(Registry::default());
}

// Claim new chords before releasing old ones. Restoring a group can move a
// chord to another row, in which case Windows already owns the right key.
impl Registry {
    fn update(
        &mut self,
        wanted: &Chords,
        required: &[Global],
        mut claim: impl FnMut(i32, Key) -> bool,
        mut release: impl FnMut(i32),
    ) -> Result<(), Global> {
        let mut next = [None; COUNT];
        for action in Global::ALL {
            let i = action as usize;
            let Some(key) = settings::global(&wanted[i]) else {
                continue;
            };
            if let Some(previous) = self.slots.iter().flatten().find(|r| r.key == key) {
                next[i] = Some(*previous);
                continue;
            }
            // Application IDs must be below 0xc000. A fresh ID also keeps a
            // queued WM_HOTKEY from firing a newly assigned combination.
            loop {
                self.last_id = self.last_id % 0xbfff + 1;
                if !self.slots.iter().flatten().any(|r| r.id == self.last_id) {
                    break;
                }
            }
            if claim(self.last_id, key) {
                next[i] = Some(Registration {
                    id: self.last_id,
                    key,
                });
            } else if required.contains(&action) {
                for item in next.iter().flatten() {
                    if !self.slots.contains(&Some(*item)) {
                        release(item.id);
                    }
                }
                return Err(action);
            }
        }
        for item in self.slots.iter().flatten() {
            if !next.contains(&Some(*item)) {
                release(item.id);
            }
        }
        self.slots = next;
        Ok(())
    }

    fn lookup(&self, id: WPARAM, details: LPARAM) -> Option<Global> {
        let key = (details as u32 & 0xf, (details as u32 >> 16) & 0xffff);
        let slot = self
            .slots
            .iter()
            .position(|r| r.is_some_and(|r| r.id as usize == id && r.key == key))?;
        Some(Global::ALL[slot])
    }
}

pub(super) fn action(id: WPARAM, details: LPARAM) -> Option<Global> {
    KEYS.get().lookup(id, details)
}

pub(super) fn active(slot: usize) -> bool {
    KEYS.get().slots[slot].is_some()
}

pub(super) fn update(wanted: &Chords, required: &[Global]) -> Result<(), Global> {
    let hwnd = tray::owner();
    if hwnd.is_null() {
        return Err(required.first().copied().unwrap_or(Global::Select));
    }
    let mut registry = KEYS.get();
    // SAFETY: Only the resident UI thread owns this HWND. No hooks or borrowed
    // objects are registered, and Drop unregisters all IDs before destruction.
    let result = registry.update(
        wanted,
        required,
        |id, (mods, vk)| unsafe { RegisterHotKey(hwnd, id, mods | MOD_NOREPEAT, vk) != 0 },
        |id| unsafe {
            UnregisterHotKey(hwnd, id);
        },
    );
    KEYS.set(registry);
    result
}

pub(super) fn detach(hwnd: HWND) {
    for item in KEYS.take().slots.iter().flatten() {
        // SAFETY: Tray::drop runs on the owner thread before DestroyWindow.
        unsafe { UnregisterHotKey(hwnd, item.id) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occupied_key_rolls_back_batch_without_losing_live_bindings() {
        let mut registry = Registry::default();
        let mut chords = Chords::default();
        chords[0] = "ctrl-1".into();
        registry
            .update(&chords, &[], |_, _| true, |_| unreachable!())
            .unwrap();
        let old = registry.slots;
        chords[0] = "ctrl-2".into();
        chords[Global::TogglePins as usize] = "ctrl-alt-h".into();
        let mut released = Vec::new();
        let busy = settings::global(&chords[Global::TogglePins as usize]).unwrap();
        assert_eq!(
            registry.update(
                &chords,
                &Global::ALL,
                |_, key| key != busy,
                |id| released.push(id)
            ),
            Err(Global::TogglePins)
        );
        assert_eq!(released, [2]);
        assert!(registry.slots == old);
        registry
            .update(&chords, &[], |_, key| key != busy, |id| released.push(id))
            .unwrap();
        assert_eq!(released, [2, 1]);
        assert!(registry.slots[Global::TogglePins as usize].is_none());
        assert_eq!(registry.lookup(1, (49 << 16) | 2), None);
        let live = registry.slots[0].unwrap().id as usize;
        assert_eq!(registry.lookup(live, (50 << 16) | 2), Some(Global::Select));
        assert_eq!(registry.lookup(live, (49 << 16) | 2), None);
        registry
            .update(
                &Chords::default(),
                &[],
                |_, _| unreachable!(),
                |id| released.push(id),
            )
            .unwrap();
        assert!(registry.slots.iter().all(Option::is_none));
    }

    #[test]
    fn reset_can_reuse_a_chord_and_retry_only_the_failed_slot() {
        let mut registry = Registry::default();
        let mut chords = Chords::default();
        chords[Global::Full as usize] = "ctrl-alt-h".into();
        registry
            .update(&chords, &[], |_, _| true, |_| unreachable!())
            .unwrap();
        chords.swap(Global::Full as usize, Global::TogglePins as usize);
        chords[0] = "ctrl-1".into();
        registry
            .update(&chords, &[], |_, _| false, |_| unreachable!())
            .unwrap();
        assert_eq!(registry.slots[Global::TogglePins as usize].unwrap().id, 1);
        let mut calls = 0;
        registry
            .update(
                &chords,
                &[],
                |_, _| {
                    calls += 1;
                    true
                },
                |_| unreachable!(),
            )
            .unwrap();
        assert_eq!(calls, 1);
        assert!(registry.slots[0].is_some());
        assert_eq!(registry.slots[Global::TogglePins as usize].unwrap().id, 1);
    }
}
