//! Windows Event Log entries are unavailable on Unix.
use std::time::SystemTime;
pub fn events_since(_: SystemTime) -> Vec<String> {
    Vec::new()
}
pub fn wait_for_events(_: SystemTime, _: SystemTime, _: impl Fn(&str) -> bool) -> Vec<String> {
    Vec::new()
}
