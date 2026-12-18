//! The update helper (`shapecraft-update`): a small program of our own that waits for ShapeCraft to close, puts the
//! staged update in place (keeping the old version until the new one is in), then starts ShapeCraft again if asked.
//! ShapeCraft copies it out of its own folder before starting it, so nothing it replaces is in use.
//!
//! It starts no script host and builds no command line to be evaluated: every program it runs (msiexec, pkexec with
//! the package tool, `open`) is started by its full path with its arguments as a list. The plan comes as a JSON file.
//!
//! | Installed as | Swap |
//! |---|---|
//! | macOS `.app` | move the old bundle aside, move the new one in, remove the old |
//! | Windows MSI | install the new MSI with a progress bar only (a major upgrade of the same product), into the same folder, same scope |
//! | Windows setup program (before the MSI) | install the MSI into the same folder, then remove the setup program's registration |
//! | Windows portable zip | copy the new files over the folder |
//! | AppImage | move the new AppImage over the old file |
//! | Linux download folder | move the old folder aside, move the new one in, remove the old |
//! | Linux .deb / .rpm | install the new package with the system's package tool, the password asked by pkexec |

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// What the helper is to do. Written by ShapeCraft (`apply::launch`), read by the helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub kind: Kind,
    /// The installed copy: the `.app`, the AppImage file, or the folder.
    pub target: PathBuf,
    /// The downloaded update (an `.app`, an AppImage, a package, or an unpacked folder).
    pub staged: PathBuf,
    /// The update's own folder in the updates folder, removed once it is in.
    pub version_dir: PathBuf,
    pub log: PathBuf,
    /// Where a failure's reason goes, for ShapeCraft's next start.
    pub failure: PathBuf,
    /// ShapeCraft holds this file locked until it exits.
    pub lock: PathBuf,
    /// Start ShapeCraft again afterwards (also after a failure, with the old version).
    pub restart: bool,
    pub args: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    MacApp,
    AppImage,
    LinuxFolder,
    Deb,
    Rpm,
    WindowsMsi,
    WindowsSetup,
    WindowsPortable,
}

impl Kind {
    const ALL: [(Kind, &'static str); 8] = [
        (Kind::MacApp, "mac-app"),
        (Kind::AppImage, "appimage"),
        (Kind::LinuxFolder, "linux-folder"),
        (Kind::Deb, "deb"),
        (Kind::Rpm, "rpm"),
        (Kind::WindowsMsi, "windows-msi"),
        (Kind::WindowsSetup, "windows-setup"),
        (Kind::WindowsPortable, "windows-portable"),
    ];

    fn name(self) -> &'static str {
        Self::ALL.iter().find(|(k, _)| *k == self).map_or("", |(_, n)| n)
    }

    fn from_name(s: &str) -> Option<Kind> {
        Self::ALL.iter().find(|(_, n)| *n == s).map(|(k, _)| *k)
    }
}

impl Plan {
    pub fn to_json(&self) -> String {
        let p = |p: &Path| p.to_string_lossy().into_owned();
        json!({
            "kind": self.kind.name(),
            "target": p(&self.target),
            "staged": p(&self.staged),
            "version_dir": p(&self.version_dir),
            "log": p(&self.log),
            "failure": p(&self.failure),
            "lock": p(&self.lock),
            "restart": self.restart,
            "args": self.args,
        })
        .to_string()
    }

    pub fn from_json(text: &str) -> Result<Plan, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("the update plan isn't readable: {e}"))?;
        let s = |k: &str| v.get(k).and_then(Value::as_str).ok_or(format!("the update plan has no {k}"));
        let path = |k: &str| s(k).map(PathBuf::from);
        Ok(Plan {
            kind: Kind::from_name(s("kind")?).ok_or("the update plan names an unknown kind")?,
            target: path("target")?,
            staged: path("staged")?,
            version_dir: path("version_dir")?,
            log: path("log")?,
            failure: path("failure")?,
            lock: path("lock")?,
            restart: v.get("restart").and_then(Value::as_bool).unwrap_or(false),
            args: v
                .get("args")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default(),
        })
    }
}

/// How long ShapeCraft gets to close.
const WAIT_FOR_CLOSE: Duration = Duration::from_secs(180);

/// Runs the plan in `plan_file`. The exit code: 0 updated, 1 not.
pub fn main_with(plan_file: &Path) -> i32 {
    let plan = match fs::read_to_string(plan_file).map_err(|e| e.to_string()).and_then(|t| Plan::from_json(&t)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("shapecraft-update: {e}");
            return 1;
        }
    };
    let _ = fs::remove_file(plan_file);
    let log = Log(plan.log.clone());
    if !wait_for_close(&plan.lock) {
        log.say("ShapeCraft didn't close; nothing changed");
        return 1;
    }
    log.say("updating ShapeCraft");
    let result = if plan.staged.exists() {
        install(&plan, &log)
    } else {
        Err("the downloaded update went missing before it could be installed".to_string())
    };
    match result {
        Ok(()) => {
            log.say("updated");
            let _ = fs::remove_file(&plan.failure);
            let _ = fs::remove_dir_all(&plan.version_dir);
            if plan.restart {
                relaunch(&plan, &log);
            }
            0
        }
        Err(e) => {
            log.say(&format!("failed: {e}"));
            let _ = fs::write(&plan.failure, format!("{e}\n"));
            if plan.restart {
                relaunch(&plan, &log);
            }
            1
        }
    }
}

struct Log(PathBuf);

impl Log {
    fn say(&self, m: &str) {
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&self.0) {
            let _ = writeln!(f, "[{secs}] {m}");
        }
    }
}

/// ShapeCraft holds `lock` locked until it exits; the helper gets the lock once it has.
fn wait_for_close(lock: &Path) -> bool {
    let Ok(file) = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(lock) else { return true };
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => {
                let _ = file.unlock();
                // Windows lets go of a closed program's files a moment after it exits.
                std::thread::sleep(Duration::from_millis(500));
                return true;
            }
            Err(fs::TryLockError::WouldBlock) if start.elapsed() < WAIT_FOR_CLOSE => std::thread::sleep(Duration::from_millis(200)),
            Err(fs::TryLockError::WouldBlock) => return false,
            // A file system without locks: fall back on a pause.
            Err(fs::TryLockError::Error(_)) => {
                std::thread::sleep(Duration::from_secs(3));
                return true;
            }
        }
    }
}

fn install(plan: &Plan, log: &Log) -> Result<(), String> {
    match plan.kind {
        Kind::MacApp | Kind::LinuxFolder => swap(&plan.target, &plan.staged),
        Kind::AppImage => replace_file(&plan.target, &plan.staged),
        Kind::Deb | Kind::Rpm => install_package(&plan.staged, plan.kind == Kind::Deb),
        Kind::WindowsMsi => crate::msi::install(&plan.staged, &plan.target, false, log_fn(log)),
        Kind::WindowsSetup => {
            crate::msi::install(&plan.staged, &plan.target, true, log_fn(log))?;
            log.say("moved from the setup program to the MSI");
            crate::msi::remove_setup_program(&plan.target);
            Ok(())
        }
        Kind::WindowsPortable => copy_over(&plan.staged, &plan.target),
    }
}

fn log_fn(log: &Log) -> impl Fn(&str) + '_ {
    move |m| log.say(m)
}

fn previous(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(".previous");
    PathBuf::from(name)
}

/// Swaps a folder or bundle: the old one moves aside until the new one is in, and comes back if it can't be.
fn swap(target: &Path, new: &Path) -> Result<(), String> {
    let old = previous(target);
    let _ = remove_any(&old);
    fs::rename(target, &old).map_err(|e| format!("couldn't move the old version aside ({e})"))?;
    if let Err(e) = move_tree(new, target) {
        let _ = remove_any(target);
        let _ = fs::rename(&old, target);
        return Err(format!("couldn't put the new version in place, so the old one was kept ({e})"));
    }
    let _ = remove_any(&old);
    Ok(())
}

/// Moves `from` to `to`, copying when they're on different disks.
fn move_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(_) => {
            copy_tree(from, to, 0)?;
            let _ = remove_any(from);
            Ok(())
        }
    }
}

fn remove_any(p: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(p),
        Ok(_) => fs::remove_file(p),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Copies a tree, keeping symbolic links as links (an app bundle's frameworks use them) and Unix permissions.
/// A file that is busy is tried again for up to ten seconds (Windows: a program that hasn't quite let go of it).
fn copy_tree(from: &Path, to: &Path, retries: u32) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.file_type().is_symlink() {
        #[cfg(unix)]
        {
            let _ = remove_any(to);
            return std::os::unix::fs::symlink(fs::read_link(from)?, to);
        }
        #[cfg(not(unix))]
        {
            return Ok(());
        }
    }
    if meta.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()), retries)?;
        }
        return Ok(());
    }
    let mut tries = 0;
    loop {
        match fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(_) if tries < 10 + retries => {
                tries += 1;
                std::thread::sleep(Duration::from_secs(1));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Copies the new files over the folder (a portable copy keeps anything of the user's in it).
fn copy_over(from: &Path, to: &Path) -> Result<(), String> {
    copy_tree(from, to, 0).map_err(|e| format!("copying the new files failed ({e})"))
}

/// Puts the new AppImage where the old one is: copied beside it first when it's on another disk, so the switch
/// itself is one rename.
fn replace_file(target: &Path, new: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(new, fs::Permissions::from_mode(0o755));
    }
    if fs::rename(new, target).is_ok() {
        return Ok(());
    }
    let beside = target.with_extension("AppImage.new");
    fs::copy(new, &beside).map_err(|e| format!("couldn't copy the new AppImage beside the old one ({e})"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&beside, fs::Permissions::from_mode(0o755));
    }
    fs::rename(&beside, target).map_err(|e| {
        let _ = fs::remove_file(&beside);
        format!("couldn't replace the AppImage ({e})")
    })?;
    let _ = fs::remove_file(new);
    Ok(())
}

/// The first of `paths` that exists.
fn first_existing(paths: &[&str]) -> Option<PathBuf> {
    paths.iter().map(PathBuf::from).find(|p| p.exists())
}

/// The package tool command for a downloaded .deb or .rpm, run through pkexec (the desktop's own password prompt).
/// apt-get, dnf or zypper also bring in any library the new version needs; plain dpkg or rpm otherwise.
pub(crate) fn package_command(staged: &Path, deb: bool, exists: &dyn Fn(&str) -> bool) -> Vec<String> {
    let s = staged.to_string_lossy().into_owned();
    let pick = |tools: &[(&str, &[&str])]| -> Vec<String> {
        let (tool, args) = tools.iter().find(|(t, _)| exists(t)).copied().unwrap_or(tools[tools.len() - 1]);
        std::iter::once(tool.to_string()).chain(args.iter().map(|a| a.to_string())).chain([s.clone()]).collect()
    };
    if deb {
        pick(&[("/usr/bin/apt-get", &["install", "-y"]), ("/usr/bin/dpkg", &["-i"])])
    } else {
        pick(&[
            ("/usr/bin/dnf", &["install", "-y"]),
            ("/usr/bin/zypper", &["--non-interactive", "install", "--allow-unsigned-rpm"]),
            ("/usr/bin/rpm", &["-U"]),
        ])
    }
}

fn install_package(staged: &Path, deb: bool) -> Result<(), String> {
    let pkexec = first_existing(&["/usr/bin/pkexec", "/bin/pkexec"]).ok_or("pkexec isn't installed")?;
    let command = package_command(staged, deb, &|p| Path::new(p).exists());
    let status = std::process::Command::new(pkexec).args(&command).status().map_err(|e| format!("couldn't start pkexec ({e})"))?;
    if status.success() {
        Ok(())
    } else {
        Err("the new package wasn't installed (the password was cancelled or the package tool stopped), so the old version was kept".into())
    }
}

/// What starts ShapeCraft again: the program and its arguments.
pub(crate) fn relaunch_command(plan: &Plan) -> (PathBuf, Vec<String>) {
    match plan.kind {
        Kind::MacApp => {
            let mut a = vec![plan.target.to_string_lossy().into_owned()];
            if !plan.args.is_empty() {
                a.push("--args".into());
                a.extend(plan.args.iter().cloned());
            }
            (PathBuf::from("/usr/bin/open"), a)
        }
        Kind::AppImage => (plan.target.clone(), plan.args.clone()),
        Kind::LinuxFolder | Kind::Deb | Kind::Rpm => (plan.target.join("bin").join("shapecraft"), plan.args.clone()),
        Kind::WindowsMsi | Kind::WindowsSetup | Kind::WindowsPortable => (plan.target.join("shapecraft.exe"), plan.args.clone()),
    }
}

fn relaunch(plan: &Plan, log: &Log) {
    let (program, args) = relaunch_command(plan);
    let mut cmd = std::process::Command::new(&program);
    cmd.args(&args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // The AppImage's own variables belong to the copy that is closing.
    for v in ["APPIMAGE", "APPDIR", "OWD", "ARGV0"] {
        cmd.env_remove(v);
    }
    if let Some(home) = dirs::home_dir() {
        cmd.current_dir(home);
    }
    detach(&mut cmd);
    if let Err(e) = cmd.spawn() {
        log.say(&format!("couldn't start ShapeCraft again ({e})"));
    }
}

/// Starts a program on its own: no console window, its own process group, out of any job the helper runs in.
#[cfg(windows)]
pub(crate) fn detach(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
}

#[cfg(unix)]
pub(crate) fn detach(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn detach(_cmd: &mut std::process::Command) {}

/// Holds `lock` locked until this process exits, so the helper knows when ShapeCraft has closed.
pub(crate) fn hold_until_exit(lock: &Path) -> Result<(), String> {
    static HELD: std::sync::OnceLock<File> = std::sync::OnceLock::new();
    if HELD.get().is_some() {
        return Ok(());
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock)
        .map_err(|e| format!("couldn't create {} ({e})", lock.display()))?;
    match file.try_lock() {
        Ok(()) => {}
        // No locks on this file system: the helper pauses instead.
        Err(fs::TryLockError::Error(_)) => {}
        Err(fs::TryLockError::WouldBlock) => return Err("another ShapeCraft is installing this update".into()),
    }
    let _ = HELD.set(file);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(kind: Kind) -> Plan {
        Plan {
            kind,
            target: PathBuf::from("/Applications/Shape Craft's.app"),
            staged: PathBuf::from("/c/0.4.3/new"),
            version_dir: PathBuf::from("/c/0.4.3"),
            log: PathBuf::from("/c/update.log"),
            failure: PathBuf::from("/c/last-failure.txt"),
            lock: PathBuf::from("/c/running.lock"),
            restart: true,
            args: vec!["--control".into(), "it's \"4\"".into()],
        }
    }

    #[test]
    fn a_plan_survives_its_file() {
        for (kind, _) in Kind::ALL {
            let p = plan(kind);
            assert_eq!(Plan::from_json(&p.to_json()), Ok(p));
        }
        assert!(Plan::from_json(r#"{"kind":"zip"}"#).is_err());
        assert!(Plan::from_json("not json").is_err());
    }

    #[test]
    fn relaunch_passes_arguments_as_a_list() {
        let (program, args) = relaunch_command(&plan(Kind::MacApp));
        assert_eq!(program, PathBuf::from("/usr/bin/open"));
        assert_eq!(args, ["/Applications/Shape Craft's.app", "--args", "--control", "it's \"4\""]);
        let mut quiet = plan(Kind::MacApp);
        quiet.args.clear();
        assert_eq!(relaunch_command(&quiet).1, ["/Applications/Shape Craft's.app"]);
        let (program, args) = relaunch_command(&plan(Kind::WindowsMsi));
        assert!(program.ends_with("shapecraft.exe"));
        assert_eq!(args.len(), 2);
    }

    #[test]
    fn packages_go_through_the_tool_that_brings_dependencies() {
        let staged = Path::new("/c/shapecraft.deb");
        assert_eq!(package_command(staged, true, &|p| p == "/usr/bin/apt-get"), ["/usr/bin/apt-get", "install", "-y", "/c/shapecraft.deb"]);
        assert_eq!(package_command(staged, true, &|_| false), ["/usr/bin/dpkg", "-i", "/c/shapecraft.deb"]);
        assert_eq!(package_command(staged, false, &|p| p == "/usr/bin/zypper")[0], "/usr/bin/zypper");
        assert_eq!(package_command(staged, false, &|_| false)[0], "/usr/bin/rpm");
    }

    #[test]
    fn a_swap_keeps_the_old_version_until_the_new_one_is_in() {
        let dir = std::env::temp_dir().join(format!("sc-swap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let target = dir.join("ShapeCraft.app");
        let new = dir.join("staged").join("ShapeCraft.app");
        fs::create_dir_all(target.join("Contents")).unwrap_or_default();
        fs::create_dir_all(new.join("Contents")).unwrap_or_default();
        fs::write(target.join("Contents").join("v"), "old").unwrap_or_default();
        fs::write(new.join("Contents").join("v"), "new").unwrap_or_default();
        #[cfg(unix)]
        std::os::unix::fs::symlink("Contents/v", new.join("link")).unwrap_or_default();
        assert_eq!(swap(&target, &new), Ok(()));
        assert_eq!(fs::read_to_string(target.join("Contents").join("v")).unwrap_or_default(), "new");
        assert!(!previous(&target).exists() && !new.exists());
        // The new one is gone: the old one comes back.
        let missing = dir.join("nothing");
        assert!(swap(&target, &missing).is_err());
        assert_eq!(fs::read_to_string(target.join("Contents").join("v")).unwrap_or_default(), "new");
        // A copy (another disk) keeps links as links.
        let copied = dir.join("copied");
        assert!(copy_tree(&target, &copied, 0).is_ok());
        #[cfg(unix)]
        assert!(fs::symlink_metadata(copied.join("link")).map(|m| m.file_type().is_symlink()).unwrap_or(false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_helper_waits_for_the_lock() {
        let dir = std::env::temp_dir().join(format!("sc-lock-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let lock = dir.join("running.lock");
        let held = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lock);
        let Ok(held) = held else { return };
        if held.try_lock().is_err() {
            return; // no locks here
        }
        let waiter = {
            let lock = lock.clone();
            std::thread::spawn(move || {
                let start = Instant::now();
                (wait_for_close(&lock), start.elapsed())
            })
        };
        std::thread::sleep(Duration::from_millis(600));
        let _ = held.unlock();
        let (closed, waited) = waiter.join().unwrap_or((false, Duration::ZERO));
        assert!(closed && waited >= Duration::from_millis(500));
        let _ = fs::remove_dir_all(&dir);
    }
}
