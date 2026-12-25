//! Keyboard players use the emulator's own keyboard mapping on Unix.
//! SDL handles controllers without installing a global input hook.
pub struct Reader;
impl Reader { pub fn stop(self) {} }
pub fn start() -> Result<Reader, String> {
    Err("Use a controller for remote play on Linux and macOS.".into())
}
pub fn take() -> crate::keyboard_pad::Snapshot { Default::default() }
