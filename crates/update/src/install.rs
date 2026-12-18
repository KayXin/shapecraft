//! How this copy of ShapeCraft was installed, which decides the file an update downloads and how it is put in place,
//! and whether something else (a launcher) looks after updating it.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// Set by a launcher that installed and updates this copy, to its display name ("ArtCraft Launcher"). ShapeCraft
/// then still checks, but leaves downloading and installing to it. The ArtCraft Launcher's community apps use the
/// same convention (`<APP>_MANAGED_BY`).
pub const MANAGED_ENV: &str = "SHAPECRAFT_MANAGED_BY";
/// The ArtCraft Launcher's name, and the key it would file ShapeCraft under in its `installed.json`.
const LAUNCHER_NAME: &str = "ArtCraft Launcher";
const LAUNCHER_APP_ID: &str = "shapecraft";
/// The longest manager name shown (the variable is untrusted text).
const MAX_MANAGER_NAME: usize = 64;
/// Beside the program in a copy installed from the MSI (packaging/windows/shapecraft.wxs).
pub(crate) const MSI_MARKER: &str = "installed-by-msi.txt";
/// At the top of a copy installed from the .deb or .rpm (/opt/shapecraft), which the package manager owns.
pub(crate) const PACKAGE_MARKER: &str = "installed-by-package.txt";
/// At the top of a copy installed by the AUR package (packaging/aur/PKGBUILD): pacman updates it.
const PACMAN_MARKER: &str = "installed-by-pacman.txt";
/// Where `packaging/linux/repo.md`'s one-liners put ShapeCraft's package source: apt, dnf and zypper then update it.
const REPO_SOURCES: [&str; 3] =
    ["/etc/apt/sources.list.d/shapecraft.sources", "/etc/yum.repos.d/shapecraft.repo", "/etc/zypp/repos.d/shapecraft.repo"];
/// Who updates a copy the system's package manager owns ("Update it in …").
const PACKAGE_MANAGER: &str = "your package manager";
/// A launcher's record file is a few KB.
const MAX_RECORD_FILE: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Install {
    /// Built from source: never checks (unless `SHAPECRAFT_UPDATE_CHECK=1`), never installs.
    Dev,
    /// A launcher installs updates (its name).
    Managed(String),
    /// `ShapeCraft.app`, at this path.
    MacApp(PathBuf),
    /// Installed by the Windows setup program, into this folder.
    WindowsInstalled(PathBuf),
    /// Installed from the MSI (`installed-by-msi.txt` beside the program), into this folder.
    WindowsMsi(PathBuf),
    /// The Windows portable zip, unpacked into this folder.
    WindowsPortable(PathBuf),
    /// The AppImage file.
    AppImage(PathBuf),
    /// The Linux download (`bin/`, `lib/`), unpacked or installed by its `install.sh`: this folder.
    LinuxFolder(PathBuf),
    /// Installed from the .deb (`deb` true) or .rpm package into this folder (/opt/shapecraft): an update installs
    /// the next package through the system's package tools, asking for the password with pkexec (#72).
    LinuxPackage { root: PathBuf, deb: bool },
    /// A release build that can't update itself where it is, and why (shown to the user).
    Elsewhere(String),
}

impl Install {
    /// Short name for Preferences.
    pub fn label(&self) -> &'static str {
        match self {
            Install::Dev => "development build",
            Install::Managed(by) if by == PACKAGE_MANAGER => "installed by the package manager",
            Install::Managed(_) => "managed by a launcher",
            Install::MacApp(_) => "macOS app",
            Install::WindowsInstalled(_) => "Windows installer",
            Install::WindowsMsi(_) => "Windows MSI",
            Install::WindowsPortable(_) => "portable zip",
            Install::AppImage(_) => "AppImage",
            Install::LinuxFolder(_) => "Linux download",
            Install::LinuxPackage { deb: true, .. } => "Linux .deb package",
            Install::LinuxPackage { deb: false, .. } => "Linux .rpm package",
            Install::Elsewhere(_) => "can't update in place",
        }
    }

    /// Updates download and install themselves.
    pub fn installs_itself(&self) -> bool {
        matches!(
            self,
            Install::MacApp(_)
                | Install::WindowsInstalled(_)
                | Install::WindowsMsi(_)
                | Install::WindowsPortable(_)
                | Install::AppImage(_)
                | Install::LinuxFolder(_)
                | Install::LinuxPackage { .. }
        )
    }

    /// The end of the release file's name this installation updates from (Craft naming:
    /// `shapecraft-<version>-<os>-<arch>[-portable].<ext>`).
    pub fn asset_suffix(&self) -> Option<String> {
        let arch = match std::env::consts::ARCH {
            "aarch64" => "arm64",
            "x86_64" => "x86_64",
            _ => return None,
        };
        match self {
            // One disk image for both chips since 0.8.7. Releases also carry it as `…-macos-arm64.dmg` and
            // `…-macos-x86_64.dmg`, the names copies up to 0.8.5 look for, so they keep updating.
            Install::MacApp(_) => Some("-macos-universal.dmg".into()),
            // Windows has only the MSI since 0.14.5. A copy from the old setup program moves to it at its next update,
            // and a portable copy unpacks it into its own folder (stage.rs, apply.rs).
            Install::WindowsInstalled(_) | Install::WindowsMsi(_) | Install::WindowsPortable(_) if arch == "x86_64" => {
                Some("-windows-x64.msi".into())
            }
            // Windows on Arm (#61). An x64 copy running there under emulation reports x86_64 and stays on x64.
            Install::WindowsInstalled(_) | Install::WindowsMsi(_) | Install::WindowsPortable(_) if arch == "arm64" => {
                Some("-windows-arm64.msi".into())
            }
            Install::AppImage(_) => Some(format!("-linux-{}.AppImage", std::env::consts::ARCH)),
            // No .tar.gz since 0.14.5: an unpacked folder takes the .deb's files (stage.rs).
            Install::LinuxFolder(_) => Some(format!("-linux-{}.deb", std::env::consts::ARCH)),
            Install::LinuxPackage { deb, .. } => Some(format!("-linux-{}.{}", std::env::consts::ARCH, if *deb { "deb" } else { "rpm" })),
            _ => None,
        }
    }
}

/// What [`detect`] looks at, so tests can describe any machine.
pub struct Probe<'a> {
    /// `std::env::consts::OS`.
    pub os: &'a str,
    pub release_build: bool,
    pub env: &'a dyn Fn(&str) -> Option<String>,
    /// The running executable.
    pub exe: Option<PathBuf>,
    pub exists: &'a dyn Fn(&Path) -> bool,
    pub read: &'a dyn Fn(&Path) -> Option<Vec<u8>>,
    /// Windows: the product code of the installed MSI whose program is this path (msi.rs).
    pub msi_product: &'a dyn Fn(&Path) -> Option<String>,
}

pub fn detect(p: &Probe) -> Install {
    if !p.release_build {
        return Install::Dev;
    }
    let env = |k: &str| (p.env)(k).filter(|v| !v.trim().is_empty());
    let Some(exe) = p.exe.clone() else { return Install::Elsewhere("ShapeCraft couldn't tell where it is running from.".into()) };
    let found = match p.os {
        "macos" => match app_bundle(&exe) {
            Some(_) if exe.to_string_lossy().contains("/AppTranslocation/") => {
                Install::Elsewhere("Move ShapeCraft to your Applications folder to get updates automatically.".into())
            }
            Some(b) if b.starts_with("/Volumes") => Install::Elsewhere(
                "ShapeCraft is running from its disk image. Drag it to Applications to get updates automatically.".into(),
            ),
            Some(b) => Install::MacApp(b),
            None => Install::Elsewhere("ShapeCraft isn't running from its app bundle.".into()),
        },
        "windows" => match exe.parent() {
            Some(dir) if (p.exists)(&dir.join("unins000.exe")) => Install::WindowsInstalled(dir.to_path_buf()),
            Some(dir) if (p.exists)(&dir.join(MSI_MARKER)) => Install::WindowsMsi(dir.to_path_buf()),
            Some(dir) if (p.exists)(&dir.join("shapecraft-cli.exe")) => Install::WindowsPortable(dir.to_path_buf()),
            _ => Install::Elsewhere("This copy of ShapeCraft isn't in its installed or unzipped folder.".into()),
        },
        "linux" => {
            if env("FLATPAK_ID").is_some() || env("SNAP").is_some() {
                return Install::Managed("your software center".into());
            }
            if let Some(image) = env("APPIMAGE") {
                Install::AppImage(PathBuf::from(image))
            } else {
                match exe.parent().filter(|b| b.file_name().is_some_and(|n| n == "bin")).and_then(Path::parent) {
                    Some(root) if (p.exists)(&root.join(PACMAN_MARKER)) => Install::Managed(PACKAGE_MANAGER.into()),
                    Some(root) if (p.exists)(&root.join(PACKAGE_MARKER)) => package(p, root),
                    Some(root) if (p.exists)(&root.join("lib")) && !root.starts_with("/usr") => Install::LinuxFolder(root.to_path_buf()),
                    _ => Install::Elsewhere("This copy of ShapeCraft was installed by something that updates it.".into()),
                }
            }
        }
        _ => Install::Elsewhere("Updates install themselves on macOS, Windows and Linux.".into()),
    };
    match managed_by(p, &exe, &found) {
        Some(name) => Install::Managed(name),
        None => found,
    }
}

/// A copy from the .deb or .rpm: which package tool owns it (dpkg keeps a file list per package), provided pkexec
/// is there to ask for the password the install needs.
fn package(p: &Probe, root: &Path) -> Install {
    let any = |paths: &[&str]| paths.iter().any(|f| (p.exists)(Path::new(f)));
    // Installed from ShapeCraft's apt / dnf / zypper repository: `apt upgrade` and the like bring the next one.
    if any(&REPO_SOURCES) {
        return Install::Managed(PACKAGE_MANAGER.into());
    }
    let deb = any(&["/var/lib/dpkg/info/shapecraft.list"]);
    // On Arch the .deb's files can arrive through a converted package (#133), and Arch's own `rpm` tool doesn't make
    // it an .rpm copy: pacman owns it.
    if !deb && any(&["/var/lib/pacman/local"]) {
        return Install::Elsewhere(
            "pacman installed this copy: update it with the AUR package shapecraft-bin, or use the AppImage.".into(),
        );
    }
    let rpm = any(&["/usr/bin/rpm", "/bin/rpm"]);
    if (deb || rpm) && any(&["/usr/bin/pkexec", "/bin/pkexec"]) {
        Install::LinuxPackage { root: root.to_path_buf(), deb }
    } else {
        Install::Elsewhere("This copy came as a .deb or .rpm package: install the new version's package to update it.".into())
    }
}

/// The `.app` bundle an executable at `…/X.app/Contents/MacOS/x` belongs to.
fn app_bundle(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && bundle.extension()? == "app").then(|| bundle.to_path_buf())
}

/// What manages this copy: the variable's value, else "ArtCraft Launcher" when its install record names this
/// installation. Read-only: nothing is written or created.
fn managed_by(p: &Probe, exe: &Path, found: &Install) -> Option<String> {
    if let Some(name) = (p.env)(MANAGED_ENV) {
        let name: String = name.chars().filter(|c| !c.is_control()).take(MAX_MANAGER_NAME).collect();
        if !name.trim().is_empty() {
            return Some(name.trim().to_string());
        }
    }
    let mut places = vec![exe.to_path_buf()];
    match found {
        Install::MacApp(b)
        | Install::AppImage(b)
        | Install::LinuxFolder(b)
        | Install::LinuxPackage { root: b, .. }
        | Install::WindowsInstalled(b)
        | Install::WindowsPortable(b) => places.push(b.clone()),
        _ => {}
    }
    // A launcher that unpacks apps under `<its data>/apps/<id>/` keeps its record two levels up.
    let beside_apps = exe.ancestors().find(|a| a.file_name().is_some_and(|n| n == "apps")).and_then(Path::parent);
    let records = beside_apps.map(|d| d.join("installed.json")).into_iter().chain(launcher_record_path(p));
    let ignore_case = matches!(p.os, "windows" | "macos");
    // An MSI the launcher installed is filed by its product code, not a path: a copy installed any other way (or
    // updated since by ShapeCraft itself, which brings a new product code) never matches.
    let product = matches!(found, Install::WindowsMsi(_)).then(|| (p.msi_product)(exe)).flatten();
    records
        .filter_map(|path| (p.read)(&path))
        .any(|bytes| record_matches(&bytes, &places, ignore_case) || msi_record_matches(&bytes, product.as_deref()))
        .then(|| LAUNCHER_NAME.to_string())
}

/// The record's `releases.shapecraft.package` is this copy's MSI product code.
fn msi_record_matches(bytes: &[u8], product: Option<&str>) -> bool {
    let Some(product) = product.filter(|p| !p.is_empty()) else { return false };
    let Ok(json) = serde_json::from_slice::<Value>(bytes) else { return false };
    json.get("releases")
        .and_then(|r| r.get(LAUNCHER_APP_ID))
        .and_then(|r| r.get("package"))
        .and_then(Value::as_str)
        .is_some_and(|code| code.eq_ignore_ascii_case(product))
}

/// Where the ArtCraft Launcher keeps `installed.json` for this user.
fn launcher_record_path(p: &Probe) -> Option<PathBuf> {
    let var = |k: &str| (p.env)(k).filter(|v| !v.trim().is_empty()).map(PathBuf::from);
    let (base, dir) = match p.os {
        "windows" => (var("LOCALAPPDATA")?, "ArtCraft Launcher"),
        "macos" => (var("HOME")?.join("Library/Application Support"), "ArtCraft Launcher"),
        _ => (var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))?, "artcraft-launcher"),
    };
    Some(base.join(dir).join("installed.json"))
}

/// The record's `apps.shapecraft.path` is one of `places` or contains one.
fn record_matches(bytes: &[u8], places: &[PathBuf], ignore_case: bool) -> bool {
    let Ok(json) = serde_json::from_slice::<Value>(bytes) else { return false };
    let Some(path) = json.get("apps").and_then(|a| a.get(LAUNCHER_APP_ID)).and_then(|r| r.get("path")).and_then(Value::as_str) else {
        return false;
    };
    let absolute = path.starts_with(['/', '\\']) || path.as_bytes().get(1..3).is_some_and(|d| d[0] == b':' && matches!(d[1], b'/' | b'\\'));
    absolute && places.iter().any(|p| same_or_inside(p, Path::new(path), ignore_case))
}

/// `a` is `b` or inside it (separators, a trailing separator and `\\?\` don't count; case only where ignored).
fn same_or_inside(a: &Path, b: &Path, ignore_case: bool) -> bool {
    let norm = |p: &Path| {
        let mut t = p.to_string_lossy().replace('\\', "/");
        if ignore_case {
            t = t.to_lowercase();
        }
        t.strip_prefix("//?/").map_or(t.clone(), str::to_string).trim_end_matches('/').to_string()
    };
    let (a, b) = (norm(a), norm(b));
    // The bare root would hold every install.
    !b.is_empty() && !b.ends_with(':') && (a == b || a.strip_prefix(&b).is_some_and(|rest| rest.starts_with('/')))
}

/// A path without Windows' `\\?\` prefix (canonicalize adds it), which robocopy and some programs don't take.
fn plain(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    }
}

/// This machine's installation.
pub fn this_install() -> Install {
    use std::io::Read;
    let env = |k: &str| std::env::var(k).ok();
    let exists = |p: &Path| p.exists();
    let read = |p: &Path| {
        let mut bytes = Vec::new();
        std::fs::File::open(p).ok()?.take(MAX_RECORD_FILE).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    };
    detect(&Probe {
        os: std::env::consts::OS,
        release_build: crate::release_build(),
        env: &env,
        exe: std::env::current_exe().ok().map(|e| plain(e.canonicalize().unwrap_or(e))),
        exists: &exists,
        read: &read,
        msi_product: &|exe| crate::msi::product_for(exe).map(|(code, _)| code),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_copy_updates_from_a_file_the_slim_releases_keep() {
        // From 0.14.5 a release has: the universal dmg, the two MSIs, the AppImage, .deb, .rpm, the APK and the .ipa.
        let kept = |s: &str| {
            ["-macos-universal.dmg", "-windows-x64.msi", "-windows-arm64.msi", ".AppImage", ".deb", ".rpm"].iter().any(|k| s.ends_with(k))
        };
        for install in [
            Install::MacApp("/Applications/ShapeCraft.app".into()),
            Install::WindowsInstalled("C:/p".into()),
            Install::WindowsMsi("C:/p".into()),
            Install::WindowsPortable("C:/p".into()),
            Install::AppImage("/a/S.AppImage".into()),
            Install::LinuxFolder("/a/sc".into()),
            Install::LinuxPackage { root: "/opt/shapecraft".into(), deb: true },
            Install::LinuxPackage { root: "/opt/shapecraft".into(), deb: false },
        ] {
            if let Some(s) = install.asset_suffix() {
                assert!(kept(&s), "{install:?} updates from {s}, which slim releases don't have");
            }
        }
    }

    #[test]
    fn a_mac_app_updates_from_the_universal_disk_image() {
        let mac = Install::MacApp(PathBuf::from("/Applications/ShapeCraft.app"));
        if matches!(std::env::consts::ARCH, "aarch64" | "x86_64") {
            assert_eq!(mac.asset_suffix().as_deref(), Some("-macos-universal.dmg"));
        }
    }

    fn probe(os: &str, exe: &str, vars: &[(&str, &str)], files: &[&str], record: Option<&str>) -> Install {
        let vars: Vec<(String, String)> = vars.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
        let env = |k: &str| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        let exists = |p: &Path| files.iter().any(|f| f == p);
        let read = |p: &Path| record.filter(|_| p.ends_with("installed.json")).map(|r| r.as_bytes().to_vec());
        let msi_product = |_: &Path| Some(TEST_PRODUCT.to_string());
        detect(&Probe {
            os,
            release_build: true,
            env: &env,
            exe: Some(PathBuf::from(exe)),
            exists: &exists,
            read: &read,
            msi_product: &msi_product,
        })
    }

    const TEST_PRODUCT: &str = "{06BFF19D-3FFA-42A3-B5E1-F12E8259909E}";

    /// The launcher files an MSI it installed under `releases.<id>` with the install's product code (its
    /// installed.json); only this copy's own code hands it over.
    #[test]
    fn a_launcher_installed_msi_is_left_to_the_launcher() {
        let exe = "C:/Users/a/AppData/Local/Programs/ShapeCraft/shapecraft.exe";
        let marker = ["C:/Users/a/AppData/Local/Programs/ShapeCraft/installed-by-msi.txt"];
        let ours = r#"{"apps":{},"releases":{"shapecraft":{"tag":"v0.14.22-alpha","version":"0.14.22-alpha","package":"{06bff19d-3ffa-42a3-b5e1-f12e8259909e}"}}}"#;
        let vars = [("LOCALAPPDATA", "C:/Users/a/AppData/Local")];
        assert_eq!(probe("windows", exe, &vars, &marker, Some(ours)), Install::Managed(LAUNCHER_NAME.into()));
        let other = r#"{"apps":{},"releases":{"shapecraft":{"tag":"v0.14.20-alpha","version":"0.14.20-alpha","package":"{220EF106-6D3A-4DDA-A724-E7A78461778B}"}}}"#;
        assert_eq!(
            probe("windows", exe, &vars, &marker, Some(other)),
            Install::WindowsMsi("C:/Users/a/AppData/Local/Programs/ShapeCraft".into())
        );
        // Another app's record says nothing about ShapeCraft.
        let photo =
            r#"{"apps":{},"releases":{"photocraft":{"tag":"v1","version":"1","package":"{06BFF19D-3FFA-42A3-B5E1-F12E8259909E}"}}}"#;
        assert!(matches!(probe("windows", exe, &vars, &marker, Some(photo)), Install::WindowsMsi(_)));
    }

    #[test]
    fn each_kind_of_installation() {
        assert_eq!(
            probe("macos", "/Applications/ShapeCraft.app/Contents/MacOS/shapecraft", &[], &[], None),
            Install::MacApp("/Applications/ShapeCraft.app".into())
        );
        assert!(matches!(
            probe("macos", "/private/var/folders/x/AppTranslocation/1/d/ShapeCraft.app/Contents/MacOS/shapecraft", &[], &[], None),
            Install::Elsewhere(_)
        ));
        assert!(matches!(
            probe("macos", "/Volumes/ShapeCraft 0.4.0/ShapeCraft.app/Contents/MacOS/shapecraft", &[], &[], None),
            Install::Elsewhere(_)
        ));
        assert_eq!(
            probe(
                "windows",
                "C:/Users/a/AppData/Local/Programs/ShapeCraft/shapecraft.exe",
                &[],
                &["C:/Users/a/AppData/Local/Programs/ShapeCraft/unins000.exe"],
                None
            ),
            Install::WindowsInstalled("C:/Users/a/AppData/Local/Programs/ShapeCraft".into())
        );
        assert_eq!(
            probe("windows", "D:/Tools/ShapeCraft/shapecraft.exe", &[], &["D:/Tools/ShapeCraft/shapecraft-cli.exe"], None),
            Install::WindowsPortable("D:/Tools/ShapeCraft".into())
        );
        assert_eq!(
            probe("linux", "/tmp/.mount_x/usr/bin/shapecraft", &[("APPIMAGE", "/home/a/Apps/ShapeCraft.AppImage")], &[], None),
            Install::AppImage("/home/a/Apps/ShapeCraft.AppImage".into())
        );
        assert_eq!(
            probe("linux", "/home/a/.local/lib/shapecraft/bin/shapecraft", &[], &["/home/a/.local/lib/shapecraft/lib"], None),
            Install::LinuxFolder("/home/a/.local/lib/shapecraft".into())
        );
        assert!(matches!(probe("linux", "/usr/bin/shapecraft", &[], &["/usr/lib"], None), Install::Elsewhere(_)));
        // The MSI's marker wins over the CLI beside the program (both are there).
        assert_eq!(
            probe(
                "windows",
                "C:/Program Files/ShapeCraft/shapecraft.exe",
                &[],
                &["C:/Program Files/ShapeCraft/shapecraft-cli.exe", "C:/Program Files/ShapeCraft/installed-by-msi.txt"],
                None
            ),
            Install::WindowsMsi("C:/Program Files/ShapeCraft".into())
        );
        // A .deb or .rpm copy has bin/ and lib/ like the download folder, but the package manager owns it: the
        // update goes through it (#72), or, without pkexec to ask for the password, is left to the user.
        let pkg = ["/opt/shapecraft/lib", "/opt/shapecraft/installed-by-package.txt"];
        let with = |extra: &[&'static str]| [&pkg[..], extra].concat();
        assert_eq!(
            probe("linux", "/opt/shapecraft/bin/shapecraft", &[], &with(&["/var/lib/dpkg/info/shapecraft.list", "/usr/bin/pkexec"]), None),
            Install::LinuxPackage { root: "/opt/shapecraft".into(), deb: true }
        );
        assert_eq!(
            probe("linux", "/opt/shapecraft/bin/shapecraft", &[], &with(&["/usr/bin/rpm", "/usr/bin/pkexec"]), None),
            Install::LinuxPackage { root: "/opt/shapecraft".into(), deb: false }
        );
        assert!(matches!(
            probe("linux", "/opt/shapecraft/bin/shapecraft", &[], &with(&["/var/lib/dpkg/info/shapecraft.list"]), None),
            Install::Elsewhere(_)
        ));
    }

    /// #133: a .deb turned into a pacman package on Arch (debtap) kept the .deb's marker; with no dpkg record and
    /// Arch's `rpm` tool installed, the update went looking for the .rpm. pacman owns that copy: say so instead.
    #[test]
    fn a_converted_package_on_arch_is_left_to_pacman() {
        let files =
            ["/opt/shapecraft/lib", "/opt/shapecraft/installed-by-package.txt", "/usr/bin/rpm", "/usr/bin/pkexec", "/var/lib/pacman/local"];
        let found = probe("linux", "/opt/shapecraft/bin/shapecraft", &[], &files, None);
        assert!(matches!(&found, Install::Elsewhere(why) if why.contains("pacman")), "{found:?}");
        // Fedora with its own rpm database is still an .rpm copy.
        let fedora = ["/opt/shapecraft/lib", "/opt/shapecraft/installed-by-package.txt", "/usr/bin/rpm", "/usr/bin/pkexec"];
        assert_eq!(
            probe("linux", "/opt/shapecraft/bin/shapecraft", &[], &fedora, None),
            Install::LinuxPackage { root: "/opt/shapecraft".into(), deb: false }
        );
    }

    /// The AUR package (its own marker) and copies installed from the apt / dnf / zypper repositories are updated
    /// by the system's package manager, like any other package there.
    #[test]
    fn package_manager_copies_are_left_to_it() {
        let aur = ["/opt/shapecraft/lib", "/opt/shapecraft/installed-by-pacman.txt", "/var/lib/pacman/local"];
        assert_eq!(probe("linux", "/opt/shapecraft/bin/shapecraft", &[], &aur, None), Install::Managed(PACKAGE_MANAGER.into()));
        assert_eq!(Install::Managed(PACKAGE_MANAGER.into()).label(), "installed by the package manager");
        for source in
            ["/etc/apt/sources.list.d/shapecraft.sources", "/etc/yum.repos.d/shapecraft.repo", "/etc/zypp/repos.d/shapecraft.repo"]
        {
            let files = [
                "/opt/shapecraft/lib",
                "/opt/shapecraft/installed-by-package.txt",
                "/var/lib/dpkg/info/shapecraft.list",
                "/usr/bin/rpm",
                "/usr/bin/pkexec",
                source,
            ];
            assert_eq!(
                probe("linux", "/opt/shapecraft/bin/shapecraft", &[], &files, None),
                Install::Managed(PACKAGE_MANAGER.into()),
                "{source}"
            );
        }
    }

    #[test]
    fn a_launcher_takes_over() {
        let exe = "/home/a/.local/share/artcraft-launcher/apps/shapecraft/ShapeCraft.AppImage";
        assert_eq!(
            probe("linux", exe, &[(MANAGED_ENV, "ArtCraft Launcher\u{7}")], &[], None),
            Install::Managed("ArtCraft Launcher".into())
        );
        let record = r#"{"apps":{"shapecraft":{"path":"/home/a/.local/share/artcraft-launcher/apps/shapecraft/ShapeCraft.AppImage"}}}"#;
        assert_eq!(
            probe("linux", "/x/usr/bin/shapecraft", &[("APPIMAGE", exe), ("HOME", "/home/a")], &[], Some(record)),
            Install::Managed(LAUNCHER_NAME.into())
        );
        // A record for somewhere else, or a relative path, claims nothing.
        let other = r#"{"apps":{"shapecraft":{"path":"/opt/elsewhere"}}}"#;
        assert_eq!(
            probe("linux", "/x/usr/bin/shapecraft", &[("APPIMAGE", exe), ("HOME", "/home/a")], &[], Some(other)),
            Install::AppImage(exe.into())
        );
        let relative = r#"{"apps":{"shapecraft":{"path":"apps"}}}"#;
        assert_eq!(
            probe("linux", "/x/usr/bin/shapecraft", &[("APPIMAGE", exe), ("HOME", "/home/a")], &[], Some(relative)),
            Install::AppImage(exe.into())
        );
    }

    #[test]
    fn the_long_path_prefix_goes() {
        assert_eq!(plain(PathBuf::from(r"\\?\C:\sc\portable")), PathBuf::from(r"C:\sc\portable"));
        assert_eq!(plain(PathBuf::from(r"\\?\UNC\srv\share")), PathBuf::from(r"\\?\UNC\srv\share"));
        assert_eq!(plain(PathBuf::from("/Applications/ShapeCraft.app")), PathBuf::from("/Applications/ShapeCraft.app"));
    }

    #[test]
    fn windows_paths_compare_without_case() {
        assert!(same_or_inside(
            Path::new(r"C:\Users\A\Programs\ShapeCraft\shapecraft.exe"),
            Path::new(r"c:\users\a\programs\shapecraft"),
            true
        ));
        assert!(!same_or_inside(Path::new("/opt/shapecraft-evil/x"), Path::new("/opt/shapecraft"), false));
        assert!(!same_or_inside(Path::new("C:/x"), Path::new("C:"), true));
    }
}
