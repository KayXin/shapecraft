//! Putting a staged update in place. Files in use can't be swapped safely from inside the running app (Windows
//! locks them; elsewhere a half-swapped app could load a mix), so the update helper (`shapecraft-update`, helper.rs)
//! waits for ShapeCraft to close, swaps the new version in, then starts it again if asked. Its log is `update.log` in
//! the updates folder.
//!
//! The helper ships beside the program. ShapeCraft copies it into the updates folder and starts it from there, so
//! nothing the update replaces is in use, and holds `running.lock` there until it exits.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::helper::{Kind, Plan};
use crate::install::Install;

/// Where a helper that couldn't install the update leaves the reason, beside its log.
pub(crate) const FAILURE_FILE: &str = "last-failure.txt";
/// The helper program's name beside the ShapeCraft program.
pub const HELPER: &str = if cfg!(windows) { "shapecraft-update.exe" } else { "shapecraft-update" };

/// What the helper does for this installation.
pub(crate) fn plan_for(
    install: &Install,
    staged: &Path,
    version_dir: &Path,
    log: &Path,
    restart: bool,
    args: &[String],
) -> Result<Plan, String> {
    let (kind, target) = match install {
        Install::MacApp(b) => (Kind::MacApp, b),
        Install::AppImage(i) => (Kind::AppImage, i),
        Install::LinuxFolder(r) => (Kind::LinuxFolder, r),
        Install::LinuxPackage { root, deb: true } => (Kind::Deb, root),
        Install::LinuxPackage { root, deb: false } => (Kind::Rpm, root),
        Install::WindowsMsi(d) => (Kind::WindowsMsi, d),
        Install::WindowsInstalled(d) => (Kind::WindowsSetup, d),
        Install::WindowsPortable(d) => (Kind::WindowsPortable, d),
        _ => return Err("updates can't install themselves here".into()),
    };
    let updates = version_dir.parent().unwrap_or(version_dir);
    Ok(Plan {
        kind,
        target: target.clone(),
        staged: staged.to_path_buf(),
        version_dir: version_dir.to_path_buf(),
        log: log.to_path_buf(),
        failure: log.with_file_name(FAILURE_FILE),
        lock: updates.join("running.lock"),
        restart,
        args: args.to_vec(),
    })
}

/// Starts the helper. ShapeCraft must close straight after (the helper waits for it, up to three minutes).
pub fn launch(install: &Install, staged: &Path, version_dir: &Path, log: &Path, restart: bool, args: &[OsString]) -> Result<(), String> {
    let args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    let plan = plan_for(install, staged, version_dir, log, restart, &args)?;
    let updates = version_dir.parent().unwrap_or(version_dir);
    let shipped = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(HELPER))).filter(|h| h.is_file());
    let shipped = shipped.ok_or("the update helper isn't beside ShapeCraft")?;
    let helper = updates.join(HELPER);
    copy_helper(&shipped, &helper)?;
    // Rust's Windows programs load the Visual C++ runtime, which ShapeCraft carries beside itself and the computer
    // may not have: the helper gets a copy where it runs.
    if cfg!(windows)
        && let Some(dir) = shipped.parent()
    {
        for dll in ["vcruntime140.dll", "vcruntime140_1.dll"] {
            if dir.join(dll).is_file() {
                let _ = std::fs::copy(dir.join(dll), updates.join(dll));
            }
        }
    }
    let plan_file = updates.join("update-plan.json");
    std::fs::write(&plan_file, plan.to_json()).map_err(|e| format!("couldn't write the update plan: {e}"))?;
    crate::helper::hold_until_exit(&plan.lock)?;
    let mut cmd = std::process::Command::new(&helper);
    cmd.arg(&plan_file).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    crate::helper::detach(&mut cmd);
    breakaway(&mut cmd);
    match cmd.spawn() {
        Ok(_) => Ok(()),
        Err(e) => {
            // Inside a job that doesn't allow breaking away: start it without asking to.
            let mut again = std::process::Command::new(&helper);
            again
                .arg(&plan_file)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            crate::helper::detach(&mut again);
            again.spawn().map(|_| ()).map_err(|_| format!("couldn't start the update helper: {e}"))
        }
    }
}

/// Copies the helper next to the update (replacing a copy an earlier update left).
fn copy_helper(from: &Path, to: &PathBuf) -> Result<(), String> {
    let _ = std::fs::remove_file(to);
    std::fs::copy(from, to).map_err(|e| format!("couldn't copy the update helper: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755));
    }
    Ok(())
}

/// Windows: out of any job ShapeCraft runs in (a terminal's, an IDE's), so the helper outlives it.
#[cfg(windows)]
fn breakaway(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB);
}

#[cfg(not(windows))]
fn breakaway(_cmd: &mut std::process::Command) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_installation_gets_its_own_plan() {
        let args = vec!["--control".to_string(), "4".to_string()];
        let mac = plan_for(
            &Install::MacApp("/Applications/ShapeCraft.app".into()),
            Path::new("/c/u/0.4.1/ShapeCraft.app"),
            Path::new("/c/u/0.4.1"),
            Path::new("/c/u/update.log"),
            true,
            &args,
        );
        assert_eq!(mac.as_ref().map(|p| p.kind), Ok(Kind::MacApp));
        let Ok(mac) = mac else { return };
        assert_eq!(mac.kind, Kind::MacApp);
        assert_eq!(mac.lock, PathBuf::from("/c/u/running.lock"));
        assert_eq!(mac.failure, PathBuf::from("/c/u/last-failure.txt"));
        assert_eq!(mac.args, args);
        let rpm = plan_for(
            &Install::LinuxPackage { root: "/opt/shapecraft".into(), deb: false },
            Path::new("x"),
            Path::new("/c/1"),
            Path::new("/c/l"),
            false,
            &[],
        );
        assert_eq!(rpm.map(|p| p.kind), Ok(Kind::Rpm));
        let setup = plan_for(&Install::WindowsInstalled(r"C:\sc".into()), Path::new("x"), Path::new("/c/1"), Path::new("/c/l"), false, &[]);
        assert_eq!(setup.map(|p| p.kind), Ok(Kind::WindowsSetup));
        assert!(plan_for(&Install::Dev, Path::new("x"), Path::new("x"), Path::new("x"), true, &[]).is_err());
        assert!(
            plan_for(&Install::Managed("ArtCraft Launcher".into()), Path::new("x"), Path::new("x"), Path::new("x"), true, &[]).is_err()
        );
    }
}
