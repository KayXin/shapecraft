//! Windows Installer, through its own API (msi.dll) and msiexec started by its full path: which installed copy of
//! ShapeCraft is this one, for whom it is installed, and installing a new MSI over it. No script host is involved.

use std::path::{Path, PathBuf};

/// The MSI's UpgradeCode and the Id of the component that holds `shapecraft.exe` (packaging/windows/shapecraft.wxs).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const UPGRADE_CODE: &str = "{08595BF4-FF15-4278-9413-8F8CFF2897DA}";
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const APP_COMPONENT: &str = "{CB035310-A177-45C9-BAA9-57E03D5F2E00}";

/// A Windows folder installed for everyone, by its name (used when Windows Installer can't say).
pub(crate) fn for_everyone(dir: &Path) -> bool {
    dir.to_string_lossy().to_ascii_lowercase().contains("program files")
}

/// The msiexec properties that keep an install in the same scope as the copy it replaces.
pub(crate) fn scope_properties(everyone: bool) -> &'static [&'static str] {
    if everyone { &["ALLUSERS=1"] } else { &["ALLUSERS=2", "MSIINSTALLPERUSER=1"] }
}

/// msiexec's command line after the program: it reads its own command line, so a path goes in double quotes, and a
/// property's value in double quotes after the `=` (Windows paths can't contain `"`).
pub(crate) fn msiexec_line(msi: &Path, dir: &Path, everyone: bool, reinstall_all: bool) -> String {
    let mut parts = vec![format!("/i \"{}\"", msi.display()), "/passive".into(), "/norestart".into()];
    parts.extend(scope_properties(everyone).iter().map(|s| s.to_string()));
    if reinstall_all {
        // The setup program's files carry their own dates, which Windows Installer would otherwise keep as "changed
        // by the user".
        parts.push("REINSTALLMODE=amus".into());
    }
    parts.push(format!("INSTALLFOLDER=\"{}\"", dir.display()));
    parts.join(" ")
}

/// `%SystemRoot%\System32\msiexec.exe`.
pub(crate) fn msiexec_path() -> PathBuf {
    let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    root.join("System32").join("msiexec.exe")
}

/// Installs `msi` into `dir`, for the same users as the copy there (#101): a major upgrade installs the new product
/// fresh, into the default folder unless told, and only finds the old one in its own scope. Windows Installer says which
/// installed copy is this one (its program's path) and its scope; the folder's name is the guess when it can't.
/// 3010: installed, a restart would finish it (nothing of ShapeCraft's needs one). An install for everyone asks
/// Windows for permission first.
pub(crate) fn install(msi: &Path, dir: &Path, reinstall_all: bool, say: impl Fn(&str)) -> Result<(), String> {
    let everyone = match product_for(&dir.join("shapecraft.exe")) {
        Some((_, everyone)) => everyone,
        None => {
            say("scope from the folder name");
            for_everyone(dir)
        }
    };
    let line = msiexec_line(msi, dir, everyone, reinstall_all);
    say(&format!("installing into {} with {}", dir.display(), scope_properties(everyone).join(" ")));
    run_msiexec(&line)
}

#[cfg(windows)]
fn run_msiexec(line: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let status = std::process::Command::new(msiexec_path()).raw_arg(line).status().map_err(|e| format!("couldn't start msiexec ({e})"))?;
    match status.code() {
        Some(0 | 3010) => Ok(()),
        Some(code) => Err(format!("the MSI stopped with code {code}")),
        None => Err("the MSI stopped".into()),
    }
}

#[cfg(not(windows))]
fn run_msiexec(_line: &str) -> Result<(), String> {
    Err("Windows Installer is only on Windows".into())
}

/// The installed ShapeCraft whose program is `exe`: its product code and whether it is installed for everyone.
#[cfg(windows)]
pub(crate) fn product_for(exe: &Path) -> Option<(String, bool)> {
    use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
        MsiEnumRelatedProductsW, MsiGetComponentPathW, MsiGetProductInfoW,
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let text = |buf: &[u16]| String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]);
    let upgrade = wide(UPGRADE_CODE);
    let component = wide(APP_COMPONENT);
    let want = exe.to_string_lossy().to_ascii_lowercase();
    for index in 0..64u32 {
        let mut product = [0u16; 39];
        // SAFETY: `upgrade` is a NUL-terminated GUID string and `product` holds the 39 characters (GUID + NUL) the
        // API writes.
        if unsafe { MsiEnumRelatedProductsW(upgrade.as_ptr(), 0, index, product.as_mut_ptr()) } != 0 {
            break;
        }
        let mut path = vec![0u16; 1024];
        let mut len = path.len() as u32;
        // SAFETY: both strings are NUL-terminated; `path` holds `len` characters and the API writes at most that.
        let state = unsafe { MsiGetComponentPathW(product.as_ptr(), component.as_ptr(), path.as_mut_ptr(), &mut len) };
        // INSTALLSTATE_LOCAL (3): the component's file is on this computer, at `path`.
        if state != 3 || text(&path).to_ascii_lowercase() != want {
            continue;
        }
        let attribute = wide("AssignmentType");
        let mut value = [0u16; 8];
        let mut vlen = value.len() as u32;
        // SAFETY: as above: NUL-terminated inputs, `value` holds `vlen` characters.
        let ok = unsafe { MsiGetProductInfoW(product.as_ptr(), attribute.as_ptr(), value.as_mut_ptr(), &mut vlen) } == 0;
        let everyone = if ok { text(&value) == "1" } else { for_everyone(exe) };
        return Some((text(&product), everyone));
    }
    None
}

#[cfg(not(windows))]
pub(crate) fn product_for(_exe: &Path) -> Option<(String, bool)> {
    None
}

/// After a copy from the old setup program (Inno Setup) moved to the MSI: its uninstaller files, its Apps & features
/// entry and its Start menu folder go. Only called once the MSI is in, so a failed MSI leaves the old copy as it was.
pub(crate) fn remove_setup_program(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().to_ascii_lowercase().starts_with("unins") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let everyone = for_everyone(dir);
    remove_uninstall_entry(everyone);
    let menu = if everyone {
        std::env::var_os("ProgramData").map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs"))
    } else {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs"))
    };
    if let Some(menu) = menu {
        let _ = std::fs::remove_dir_all(menu.join("ShapeCraft"));
    }
}

/// The setup program's Apps & features key.
const SETUP_UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F1C2A4E-3B7D-4C59-9E2A-5D8B1F0C7A31}_is1";

#[cfg(windows)]
fn remove_uninstall_entry(everyone: bool) {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RegDeleteTreeW};
    let key: Vec<u16> = SETUP_UNINSTALL_KEY.encode_utf16().chain([0]).collect();
    let hive = if everyone { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
    // SAFETY: `hive` is a predefined key and `key` a NUL-terminated string; a missing key is just an error code.
    let _ = unsafe { RegDeleteTreeW(hive, key.as_ptr()) };
}

#[cfg(not(windows))]
fn remove_uninstall_entry(_everyone: bool) {
    let _ = SETUP_UNINSTALL_KEY;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_msi_ids_match_the_package() {
        let wxs = include_str!("../../../packaging/windows/shapecraft.wxs");
        let bare = |g: &str| g.trim_matches(['{', '}']).to_string();
        assert!(wxs.contains(&format!("UpgradeCode=\"{}\"", bare(UPGRADE_CODE))));
        assert!(wxs.contains(&format!("<Component Id=\"ShapeCraftApp\" Guid=\"{}\">", bare(APP_COMPONENT))));
        // The package finds the folder of the copy it replaces by that component, for MSIs run without the updater
        // and for the first update from a copy whose updater didn't pass the folder yet (#101).
        assert!(wxs.contains(&format!("<ComponentSearch Id=\"InstalledFolder\" Guid=\"{}\"", bare(APP_COMPONENT))));
    }

    #[test]
    fn msiexec_gets_the_same_folder_and_scope() {
        let line =
            msiexec_line(Path::new(r"C:\c\shapecraft-0.8.0-windows-x64.msi"), Path::new(r"C:\Program Files\ShapeCraft"), true, false);
        assert_eq!(
            line,
            r#"/i "C:\c\shapecraft-0.8.0-windows-x64.msi" /passive /norestart ALLUSERS=1 INSTALLFOLDER="C:\Program Files\ShapeCraft""#
        );
        let user = msiexec_line(Path::new(r"C:\c\x.msi"), Path::new(r"C:\Users\O'Neil\AppData\Local\Programs\ShapeCraft"), false, true);
        assert!(user.contains("ALLUSERS=2 MSIINSTALLPERUSER=1 REINSTALLMODE=amus INSTALLFOLDER=\"C:\\Users\\O'Neil"));
        assert!(for_everyone(Path::new(r"C:\Program Files\ShapeCraft")) && !for_everyone(Path::new(r"D:\Apps\ShapeCraft")));
        assert!(msiexec_path().ends_with(r"System32/msiexec.exe") || msiexec_path().ends_with(r"System32\msiexec.exe"));
    }
}
