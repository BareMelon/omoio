//! Native launch helpers. Linux AppImages are extracted once at install time,
//! so starting an emulator needs neither FUSE nor a mount helper.

use std::path::Path;
use std::process::{Child, Command};

pub fn track(mut child: Child) -> u32 {
    let pid = child.id();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    pid
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn start_fullscreen(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    crate::big_picture::is_on()
        || app
            .path()
            .data_dir()
            .ok()
            .map(|dir| {
                crate::core::settings::Settings::load(&dir.join("Omoio/settings.json"))
                    .start_fullscreen
            })
            .unwrap_or(false)
}

pub fn command(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    command.env_remove("OMOIO_CI_GITHUB_TOKEN");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Own the process group so Stop also reaches emulator subprocesses.
        command.process_group(0);
        // Do not leak the launcher's own AppImage paths into a nested AppImage.
        for key in [
            "APPIMAGE",
            "APPDIR",
            "OWD",
            "ARGV0",
            "LD_LIBRARY_PATH",
            "LD_PRELOAD",
        ] {
            command.env_remove(key);
        }
    }
    #[cfg(target_os = "macos")]
    for key in ["DYLD_LIBRARY_PATH", "DYLD_FRAMEWORK_PATH", "DYLD_INSERT_LIBRARIES"] {
        command.env_remove(key);
    }
    command
}

#[cfg(target_os = "linux")]
pub fn executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
pub fn install_appimage(image: &Path, dest: &Path) -> Result<(), String> {
    executable(image)?;
    let staging = dest.join("extracting");
    if staging.exists() {
        std::fs::remove_dir_all(&staging).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let output = command(image)
        .arg("--appimage-extract")
        .current_dir(&staging)
        .output()
        .map_err(|e| format!("Couldn't extract the emulator AppImage: {e}"))?;
    // uruntime extracts into AppDir with a squashfs-root alias; classic
    // AppImage runtimes create squashfs-root directly. Move the real directory,
    // since moving the alias to AppDir would make it point to itself.
    let unpacked = staging.join("squashfs-root").canonicalize();
    let staging_root = staging.canonicalize().map_err(|e| e.to_string())?;
    let valid = unpacked.as_ref().is_ok_and(|root| {
        root.starts_with(&staging_root) && root.is_dir() && root.join("AppRun").is_file()
    });
    if !output.status.success() || !valid {
        let _ = std::fs::remove_dir_all(&staging);
        return Err("The emulator AppImage could not be extracted.".to_string());
    }
    let unpacked = unpacked.map_err(|e| e.to_string())?;
    let current = dest.join("AppDir");
    let previous = dest.join("AppDir.previous");
    if std::fs::symlink_metadata(&previous).is_ok() {
        std::fs::remove_dir_all(&previous).map_err(|e| e.to_string())?;
    }
    if std::fs::symlink_metadata(&current).is_ok() {
        std::fs::rename(&current, &previous).map_err(|e| e.to_string())?;
    }
    if let Err(error) = std::fs::rename(&unpacked, &current) {
        if std::fs::symlink_metadata(&previous).is_ok() {
            let _ = std::fs::rename(&previous, &current);
        }
        return Err(error.to_string());
    }
    let _ = std::fs::remove_dir_all(&previous);
    let _ = std::fs::remove_dir_all(&staging);
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn an_extraction_alias_is_moved_as_a_real_directory_and_repairs_a_broken_install() {
        use std::os::unix::fs::symlink;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "omoio-appimage-alias-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let image = root.join("fixture.AppImage");
        std::fs::write(&image, "#!/bin/sh\nmkdir -p AppDir\nprintf '#!/bin/sh\\nexit 0\\n' > AppDir/AppRun\nchmod +x AppDir/AppRun\nln -s ./AppDir squashfs-root\n").unwrap();
        symlink("./AppDir", root.join("AppDir")).unwrap();
        install_appimage(&image, &root).unwrap();
        assert!(!std::fs::symlink_metadata(root.join("AppDir"))
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(command(&root.join("AppDir/AppRun"))
            .status()
            .unwrap()
            .success());
        assert!(!root.join("extracting").exists());
        assert!(std::fs::symlink_metadata(root.join("AppDir.previous")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_child_has_its_own_process_group_and_can_be_reaped() {
        let mut child = command(Path::new("/bin/sleep")).arg("30").spawn().unwrap();
        let pid = child.id();
        assert_eq!(unsafe { libc::getpgid(pid as i32) }, pid as i32);
        assert!(crate::session::still_running(pid));
        crate::session::kill(pid);
        let status = child.wait().unwrap();
        assert!(!status.success());
        assert!(!crate::session::still_running(pid));
    }
}

// Windows share modes are mandatory, Unix locks are advisory. Emulators
// running outside Omoio do not necessarily participate in advisory locking.
#[cfg(unix)]
pub trait ExclusiveOpen {
    fn share_mode(&mut self, sharing: u32) -> Exclusive<'_>;
}
#[cfg(unix)]
pub struct Exclusive<'a>(&'a mut std::fs::OpenOptions, u32);
#[cfg(unix)]
impl ExclusiveOpen for std::fs::OpenOptions {
    fn share_mode(&mut self, sharing: u32) -> Exclusive<'_> { Exclusive(self, sharing) }
}
#[cfg(unix)]
impl Exclusive<'_> {
    pub fn open(&self, path: impl AsRef<Path>) -> std::io::Result<std::fs::File> {
        let file = self.0.open(path)?;
        if self.1 == 0 { file.try_lock()?; } else { file.try_lock_shared()?; }
        Ok(file)
    }
}

// Focus events avoid a synchronous call to the UI thread from input readers.
// The UI thread may be waiting for those readers to stop on close.
#[cfg(unix)]
pub mod focus {
    use std::sync::atomic::{AtomicBool, Ordering};
    static MAIN: AtomicBool = AtomicBool::new(false);
    static VISIT: AtomicBool = AtomicBool::new(false);

    pub fn changed(label: &str, front: bool) {
        match label {
            "main" => MAIN.store(front, Ordering::Relaxed),
            crate::coop::VISIT => {
                VISIT.store(front, Ordering::Relaxed);
                if !front { crate::raw_input::release(); }
            }
            _ => {}
        }
    }

    pub fn main() -> bool { MAIN.load(Ordering::Relaxed) }
    pub fn visit() -> bool { VISIT.load(Ordering::Relaxed) }
}
