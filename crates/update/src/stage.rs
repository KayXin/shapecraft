//! Getting an update ready while ShapeCraft runs: download the file this installation updates from, check it against
//! the release's `SHA256SUMS.txt`, and unpack it into the update folder. Nothing in the installation changes here;
//! that waits for ShapeCraft to close (`apply`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use crate::install::Install;
use crate::release::Release;
use crate::{SUMS, net};

/// What a finished stage leaves in its folder, so a ready update survives a restart without downloading again.
const READY_FILE: &str = "ready.json";

/// The folder this installation's updates are prepared in: `<cache>/ShapeCraft/updates/<installation>`. Each copy of
/// ShapeCraft on a computer (an installed one and a portable one, say) has its own, so one copy's helper never tidies
/// away another's download.
pub fn updates_dir(install: &Install) -> Option<PathBuf> {
    let place = match install {
        Install::MacApp(p)
        | Install::WindowsInstalled(p)
        | Install::WindowsMsi(p)
        | Install::WindowsPortable(p)
        | Install::AppImage(p)
        | Install::LinuxFolder(p)
        | Install::LinuxPackage { root: p, .. } => p.to_string_lossy().to_lowercase(),
        _ => String::new(),
    };
    // FNV-1a: short, stable, and the same in every version.
    let id = place.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    dirs::cache_dir().map(|d| d.join("ShapeCraft").join("updates").join(format!("{id:016x}")))
}

/// An update to `release` that is already downloaded, checked and unpacked: the path `apply` puts in place.
pub fn already_staged(dir: &Path, release: &Release) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join(release.version_text()).join(READY_FILE)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    (v.get("tag")?.as_str()? == release.tag).then_some(())?;
    let path = PathBuf::from(v.get("path")?.as_str()?);
    path.exists().then_some(path)
}

/// Downloads, checks and unpacks `release` for `install` into `dir/<version>/`, removing any other version's folder.
pub fn stage(
    install: &Install,
    release: &Release,
    dir: &Path,
    stop: &AtomicBool,
    progress: &dyn Fn(u64, Option<u64>),
) -> Result<PathBuf, String> {
    let suffix = install.asset_suffix().ok_or("updates can't install themselves here")?;
    let asset =
        release.asset_ending(&suffix).ok_or_else(|| format!("ShapeCraft {} has no download for this computer", release.version_text()))?;
    let sums = release.asset_named(SUMS).ok_or("the release has no checksums, so its downloads can't be checked")?;
    let sums = net::get_text(&sums.url, false).map_err(|e| format!("couldn't read the release's checksums: {e}"))?;
    let hash = crate::release::parse_sums(&sums)
        .into_iter()
        .find(|(_, n)| *n == asset.name)
        .map(|(h, _)| h)
        .ok_or("the release's checksums don't list this download")?;

    let here = dir.join(release.version_text());
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.path() != here {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let _ = std::fs::remove_file(here.join(READY_FILE));
    std::fs::create_dir_all(&here).map_err(|e| format!("couldn't make the update folder: {e}"))?;
    let file = here.join(&asset.name);
    if net::sha256_file(&file).as_deref() != Some(hash.as_str()) {
        net::download(&asset.url, &file, &hash, stop, progress)?;
    }

    let ready = match install {
        Install::MacApp(_) => mac_app_from_dmg(&file, &here)?,
        Install::WindowsInstalled(_) | Install::WindowsMsi(_) => file,
        Install::WindowsPortable(_) => portable_from_msi(&file, &here)?,
        Install::AppImage(_) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
            }
            file
        }
        Install::LinuxFolder(root) => folder_from_deb(&file, &here, root)?,
        Install::LinuxPackage { .. } => file,
        _ => return Err("updates can't install themselves here".into()),
    };
    let marker = serde_json::json!({ "tag": release.tag, "path": ready, "asset": asset.name });
    std::fs::write(here.join(READY_FILE), marker.to_string()).map_err(|e| format!("couldn't write the update folder: {e}"))?;
    Ok(ready)
}

fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("couldn't {what}: {e}"))?;
    if out.status.success() { Ok(()) } else { Err(format!("couldn't {what}: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

/// Copies `ShapeCraft.app` out of the disk image.
fn mac_app_from_dmg(dmg: &Path, here: &Path) -> Result<PathBuf, String> {
    let mount = here.join("mount");
    let out = here.join("ShapeCraft.app");
    let _ = run(Command::new("hdiutil").args(["detach", "-force"]).arg(&mount), "detach");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&mount).map_err(|e| e.to_string())?;
    run(
        Command::new("hdiutil").args(["attach", "-nobrowse", "-noautoopen", "-readonly", "-quiet", "-mountpoint"]).arg(&mount).arg(dmg),
        "open the disk image",
    )?;
    let copied = run(Command::new("ditto").arg(mount.join("ShapeCraft.app")).arg(&out), "copy the app out of the disk image");
    let _ = run(Command::new("hdiutil").args(["detach", "-force", "-quiet"]).arg(&mount), "close the disk image");
    let _ = std::fs::remove_dir(&mount);
    copied?;
    // Downloaded by ShapeCraft itself, so nothing marks it as from the internet; make sure of it anyway.
    let _ = Command::new("xattr").args(["-dr", "com.apple.quarantine"]).arg(&out).output();
    if !out.join("Contents/MacOS/shapecraft").exists() {
        return Err("the disk image didn't hold ShapeCraft.app".into());
    }
    Ok(out)
}

/// A portable copy's files out of the MSI: an administrative install (`msiexec /a`) only unpacks them into a folder,
/// installing nothing and needing no administrator. The MSI's marker is left out, so the copy stays portable.
fn portable_from_msi(msi: &Path, here: &Path) -> Result<PathBuf, String> {
    let to = here.join("unpacked");
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(crate::msi::msiexec_path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // msiexec reads its own command line: a property's value goes in double quotes after the `=`.
        cmd.raw_arg(format!("/a \"{}\" /qn TARGETDIR=\"{}\"", msi.display(), to.display()));
    }
    #[cfg(not(windows))]
    cmd.arg("/a").arg(msi).arg("/qn").arg(format!("TARGETDIR={}", to.display()));
    run(&mut cmd, "unpack the MSI (download it from the release page and install it instead)")?;
    let dir = find_dir_holding(&to, "shapecraft.exe", 3).ok_or("the MSI didn't hold shapecraft.exe")?;
    let _ = std::fs::remove_file(dir.join(crate::install::MSI_MARKER));
    Ok(dir)
}

/// The first folder under `top` (itself included, `depth` levels down) that holds `file`.
fn find_dir_holding(top: &Path, file: &str, depth: usize) -> Option<PathBuf> {
    if top.join(file).is_file() {
        return Some(top.to_path_buf());
    }
    if depth == 0 {
        return None;
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(top).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs.iter().find_map(|d| find_dir_holding(d, file, depth - 1))
}

/// An unpacked Linux folder's files out of the .deb: its `data.tar.*` member holds `opt/shapecraft/`, laid out like
/// the folder (`bin/`, `lib/`). The package's marker is left out, so the folder stays a folder, and what the folder
/// has that the package doesn't (`share/`, `install.sh`, …) is carried over.
fn folder_from_deb(deb: &Path, here: &Path, root: &Path) -> Result<PathBuf, String> {
    let bytes = std::fs::read(deb).map_err(|e| format!("couldn't read the downloaded package: {e}"))?;
    let (name, data) = ar_member(&bytes, "data.tar").ok_or("the .deb holds no data.tar")?;
    let tarball = here.join(name);
    std::fs::write(&tarball, data).map_err(|e| e.to_string())?;
    let to = here.join("unpacked");
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    run(Command::new("tar").arg("-xf").arg(&tarball).arg("-C").arg(&to), "unpack the update")?;
    let _ = std::fs::remove_file(&tarball);
    let dir = to.join("opt").join("shapecraft");
    if !dir.join("bin").join("shapecraft").exists() {
        return Err("the .deb isn't laid out as expected".into());
    }
    let _ = std::fs::remove_file(dir.join(crate::install::PACKAGE_MARKER));
    for e in std::fs::read_dir(root).map_err(|e| e.to_string())?.flatten() {
        let into = dir.join(e.file_name());
        if !into.exists() {
            run(Command::new("cp").arg("-a").arg(e.path()).arg(&into), "keep the folder's own files")?;
        }
    }
    Ok(dir)
}

/// The first member of a Unix `ar` archive (a .deb) whose name starts with `prefix`: its name and bytes.
fn ar_member<'a>(bytes: &'a [u8], prefix: &str) -> Option<(String, &'a [u8])> {
    let mut at = b"!<arch>\n".len();
    if !bytes.starts_with(b"!<arch>\n") {
        return None;
    }
    while at + 60 <= bytes.len() {
        let head = &bytes[at..at + 60];
        let name = std::str::from_utf8(&head[..16]).ok()?.trim_end().trim_end_matches('/').to_string();
        let size: usize = std::str::from_utf8(&head[48..58]).ok()?.trim().parse().ok()?;
        let start = at + 60;
        let body = bytes.get(start..start.checked_add(size)?)?;
        if name.starts_with(prefix) && !name.contains(['/', '\\']) && !name.contains("..") {
            return Some((name, body));
        }
        at = start + size + size % 2;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ar(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = b"!<arch>\n".to_vec();
        for (name, body) in members {
            out.extend(format!("{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", format!("{name}/"), 0, 0, 0, 100644, body.len()).bytes());
            out.extend(*body);
            if body.len() % 2 == 1 {
                out.push(b'\n');
            }
        }
        out
    }

    #[test]
    fn a_debs_data_is_found_past_its_other_members() {
        let deb = ar(&[("debian-binary", b"2.0\n"), ("control.tar.gz", b"odd"), ("data.tar.xz", b"the files")]);
        assert_eq!(ar_member(&deb, "data.tar"), Some(("data.tar.xz".to_string(), &b"the files"[..])));
        assert_eq!(ar_member(&deb, "nothing"), None);
        assert_eq!(ar_member(b"not an archive", "data.tar"), None);
        // A member claiming more than the file holds is not read past the end.
        let mut cut = deb.clone();
        cut.truncate(deb.len() - 3);
        assert_eq!(ar_member(&cut, "data.tar"), None);
    }

    #[test]
    fn the_unpacked_msi_folder_is_found_under_its_program_files_folder() {
        let top = std::env::temp_dir().join(format!("sc-msi-{}", std::process::id()));
        let dir = top.join("PFiles64").join("ShapeCraft");
        std::fs::create_dir_all(&dir).unwrap_or_default();
        std::fs::write(dir.join("shapecraft.exe"), b"").unwrap_or_default();
        assert_eq!(find_dir_holding(&top, "shapecraft.exe", 3), Some(dir));
        assert_eq!(find_dir_holding(&top, "shapecraft.exe", 1), None);
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn each_installation_has_its_own_folder() {
        let a = updates_dir(&Install::WindowsInstalled("C:/Users/a/AppData/Local/Programs/ShapeCraft".into()));
        let b = updates_dir(&Install::WindowsPortable("C:/sc/portable/ShapeCraft".into()));
        let a2 = updates_dir(&Install::WindowsInstalled("c:/users/a/appdata/local/programs/shapecraft".into()));
        assert_ne!(a, b);
        assert_eq!(a, a2);
    }

    /// Stages a published release the way an old copy would. Run by hand after a release:
    /// `SHAPECRAFT_LIVE_TAG=v0.14.5-alpha cargo test -p shapecraft-update live_ -- --ignored --nocapture`.
    #[test]
    #[ignore = "downloads a published release"]
    fn live_release_stages_for_a_mac_app_and_a_linux_folder() {
        let tag = std::env::var("SHAPECRAFT_LIVE_TAG").expect("SHAPECRAFT_LIVE_TAG");
        let list = net::get_text(crate::RELEASES_API, true).map_err(|e| format!("{e:?}")).and_then(|t| crate::release::parse_list(&t));
        let release = list.expect("release list").into_iter().find(|r| r.tag == tag).expect("tag in the list");
        let top = std::env::temp_dir().join(format!("sc-live-{}", std::process::id()));
        let stop = AtomicBool::new(false);

        // A Linux folder from the tarball days: bin/, lib/, share/, install.sh.
        let root = top.join("folder");
        for d in ["bin", "lib", "share/icons"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("install.sh"), "#!/bin/sh\n").unwrap();
        let deb = release.asset_ending("-linux-x86_64.deb").expect("a .deb");
        let sums = crate::release::parse_sums(&net::get_text(&release.asset_named(crate::SUMS).unwrap().url, false).unwrap());
        let hash = sums.iter().find(|(_, n)| *n == deb.name).map(|(h, _)| h.clone()).expect("the .deb's sum");
        let here = top.join("deb");
        std::fs::create_dir_all(&here).unwrap();
        let file = here.join(&deb.name);
        net::download(&deb.url, &file, &hash, &stop, &|_, _| {}).unwrap();
        let ready = folder_from_deb(&file, &here, &root).unwrap();
        assert!(ready.join("bin/shapecraft").is_file(), "{ready:?}");
        assert!(ready.join("install.sh").is_file() && ready.join("share/icons").is_dir());
        assert!(!ready.join(crate::install::PACKAGE_MARKER).exists());

        #[cfg(target_os = "macos")]
        {
            let app = stage(&Install::MacApp(top.join("ShapeCraft.app")), &release, &top.join("mac"), &stop, &|_, _| {}).unwrap();
            assert!(app.join("Contents/MacOS").is_dir(), "{app:?}");
        }
        let _ = std::fs::remove_dir_all(&top);
    }
}
