//! Native emulators use their own keyboard mapping. For guest play, only
//! the focused visit window forwards its own game keys. No global input hook.
use crate::keyboard_pad::Snapshot;
use std::sync::{LazyLock, Mutex};

static INPUT: LazyLock<Mutex<Option<Snapshot>>> = LazyLock::new(|| Mutex::new(None));

pub struct Reader;
impl Reader {
    pub fn stop(self) {
        *INPUT.lock().unwrap() = None;
    }
}

pub fn start() -> Result<Reader, String> {
    Err("Use the emulator's keyboard mapping for local games.".into())
}

pub fn guest() -> Reader {
    *INPUT.lock().unwrap() = Some(Snapshot::default());
    Reader
}

pub fn release() {
    if let Some(snapshot) = INPUT.lock().unwrap().as_mut() {
        *snapshot = Snapshot::default();
    }
}

pub fn update(keys: Vec<String>, buttons: u8, dx: i32, dy: i32, wheel: i32) {
    let mut input = INPUT.lock().unwrap();
    let Some(snapshot) = input.as_mut() else { return };
    if !crate::platform::focus::visit() {
        *snapshot = Snapshot::default();
        return;
    }
    snapshot.keys = keys
        .iter()
        .take(80)
        .filter_map(|key| crate::core::keys::scan_code(key))
        .collect();
    snapshot.buttons = buttons & 31;
    snapshot.dx = snapshot.dx.saturating_add(dx.clamp(-8192, 8192));
    snapshot.dy = snapshot.dy.saturating_add(dy.clamp(-8192, 8192));
    if wheel < 0 {
        snapshot.wheel_up = snapshot.wheel_up.saturating_add(1);
    }
    if wheel > 0 {
        snapshot.wheel_down = snapshot.wheel_down.saturating_add(1);
    }
}

pub fn take() -> Snapshot {
    let mut input = INPUT.lock().unwrap();
    let Some(snapshot) = input.as_mut() else {
        return Snapshot::default();
    };
    let read = snapshot.clone();
    snapshot.dx = 0;
    snapshot.dy = 0;
    read
}

#[test]
fn guest_input_needs_focus_and_is_released_on_blur() {
    let reader = guest();
    crate::platform::focus::changed(crate::coop::VISIT, true);
    update(vec!["KeyA".into(), "Unknown".into()], 1, 10, 0, -1);
    let read = take();
    assert_eq!(read.keys.len(), 1);
    assert_eq!((read.buttons, read.dx, read.wheel_up), (1, 10, 1));
    assert_eq!(take().dx, 0);
    crate::platform::focus::changed(crate::coop::VISIT, false);
    assert_eq!(take(), Snapshot::default());
    update(vec!["KeyA".into()], 1, 10, 0, -1);
    assert_eq!(take(), Snapshot::default());
    reader.stop();
}
