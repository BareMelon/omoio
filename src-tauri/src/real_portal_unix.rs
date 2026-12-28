//! USB driver setup is handled by the native emulator and operating system.
//! Never prompt for Windows driver changes or infer a device is attached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start { SetToIt, TakesIt, NeedsIt, LeavesIt }
pub fn start_warning(_: Start) -> Option<(&'static str, String)> { None }
pub fn is_changing() -> bool { false }
pub fn is_plugged_in() -> bool { false }
