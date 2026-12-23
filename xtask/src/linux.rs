//! A self-contained Linux bundle from a release build: the app, the CLI (MCP server), the OpenCASCADE libraries they
//! link (so the target needs no OCCT of its own, whatever version its distribution ships), the launcher entry and
//! icons, and an installer; then, from that folder, an AppImage.
//!
//!   cargo build --release -p shapecraft -p shapecraft-cli -p shapecraft-update && cargo xtask bundle-linux
//!   → the bundle folder (target/bundle/…; its path in target/bundle/STAGE) that the next two read
//!   cargo xtask appimage   (APPIMAGETOOL=path, else appimagetool on PATH)
//!   → target/shapecraft-<version>-linux-<arch>.AppImage
//!   cargo xtask linux-packages   (nfpm on PATH)
//!   → target/shapecraft-<version>-linux-<arch>.deb and .rpm
//!
//! Needs patchelf. The programs run on the glibc they were built against or newer, so build on the OLDEST system to
//! support. On the other machine: extract the bundle, cd into its folder, ./install.sh.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::util::{clear, copy, has, mb, output, root, run, s, target, version};

/// The system's own C runtime, graphics and windowing libraries: they must come from the target, not the bundle.
/// Name prefixes, exactly as the shell version matched them.
const SYSTEM: [&str; 32] = [
    "libc",
    "libm",
    "libdl",
    "librt",
    "libpthread",
    "ld-linux",
    "libX",
    "libxcb",
    "libwayland",
    "libGL",
    "libEGL",
    "libvulkan",
    "libdrm",
    "libgbm",
    "libudev",
    "libdbus",
    "libfontconfig",
    "libfreetype",
    "libexpat",
    "libz.",
    "libsystemd",
    "libcap",
    "libgcrypt",
    "liblzma",
    "libzstd",
    "liblz4",
    "libselinux",
    "libpcre",
    "libbsd",
    "libmd",
    "libffi",
    "libxkbcommon",
];
/// The C++ runtime: left to the system unless BUNDLE_CXX_RUNTIME=1 (conda's OCCT needs a newer one than older
/// distributions ship).
const CXX: [&str; 2] = ["libgcc_s", "libstdc++"];

/// `ldd`'s (soname, path) pairs for a program.
fn linked(exe: &Path) -> Result<Vec<(String, PathBuf)>> {
    Ok(output("ldd", &[s(exe)])?
        .lines()
        .filter_map(|l| {
            let (name, rest) = l.trim().split_once(" => ")?;
            let path = rest.split(" (").next()?.trim();
            path.starts_with('/').then(|| (name.trim().to_string(), PathBuf::from(path)))
        })
        .collect())
}

pub fn bundle() -> Result<()> {
    if !has("patchelf") {
        bail!("bundle-linux needs patchelf (sudo apt install patchelf)");
    }
    let release = target().join("release");
    // shapecraft-update: the update helper (crates/update/src/helper.rs).
    let exes = ["shapecraft", "shapecraft-cli", "shapecraft-update"];
    for e in exes {
        if !release.join(e).exists() {
            bail!(
                "no release build at {} (cargo build --release -p shapecraft -p shapecraft-cli -p shapecraft-update)",
                release.join(e).display()
            );
        }
    }
    let version = version()?;
    let arch = std::env::consts::ARCH;
    let name = format!("shapecraft-{version}-linux-{arch}");
    let folder = format!("ShapeCraft-{version}");
    let bundle_dir = target().join("bundle");
    let stage = bundle_dir.join(&folder);
    clear(&bundle_dir)?;
    for d in ["bin", "lib", "share/icons", "licenses"] {
        std::fs::create_dir_all(stage.join(d))?;
    }
    let bins: Vec<PathBuf> = exes.iter().map(|e| stage.join("bin").join(e)).collect();
    for (e, b) in exes.iter().zip(&bins) {
        copy(&release.join(e), b)?;
        set_exec(b)?;
        let _ = std::process::Command::new("strip").arg(b).status();
    }

    // OpenCASCADE (libTK*) and what it brings that a desktop install may lack (TBB, FreeImage, …).
    let cxx = std::env::var("BUNDLE_CXX_RUNTIME").is_ok_and(|v| v == "1");
    let mut libs: BTreeSet<(String, PathBuf)> = BTreeSet::new();
    for b in &bins {
        for (soname, path) in linked(b)? {
            let system = SYSTEM.iter().any(|p| soname.starts_with(p)) || (!cxx && CXX.iter().any(|p| soname.starts_with(p)));
            if !system {
                libs.insert((soname, path));
            }
        }
    }
    for (soname, path) in &libs {
        let to = stage.join("lib").join(soname);
        if !to.exists() {
            // `cp -L`: the file itself, not a link to it.
            copy(&path.canonicalize().unwrap_or_else(|_| path.clone()), &to)?;
        }
    }
    // The libraries find each other next to themselves; the programs find them in ../lib.
    for entry in std::fs::read_dir(stage.join("lib"))? {
        run("patchelf", &["--set-rpath", "$ORIGIN", s(&entry?.path())])?;
    }
    for b in &bins {
        run("patchelf", &["--set-rpath", "$ORIGIN/../lib", s(b)])?;
    }

    let here = root().join("packaging/linux");
    copy(&here.join("shapecraft.desktop"), &stage.join("share/shapecraft.desktop"))?;
    copy(&root().join("assets/icon/shapecraft.svg"), &stage.join("share/icons/shapecraft.svg"))?;
    for n in [16, 32, 48, 64, 128, 256, 512] {
        let f = format!("shapecraft-{n}.png");
        copy(&root().join("assets/icon/png").join(&f), &stage.join("share/icons").join(&f))?;
    }
    copy(&here.join("install.sh"), &stage.join("install.sh"))?;
    set_exec(&stage.join("install.sh"))?;
    copy(&here.join("README-bundle.md"), &stage.join("README.md"))?;
    for f in ["LICENSE", "LICENSE-MIT", "LICENSE-APACHE", "ATTRIBUTION.md"] {
        if root().join(f).exists() {
            copy(&root().join(f), &stage.join(f))?;
        }
    }

    // The bundled libraries' own licences (OpenCASCADE is LGPL-2.1 with an exception), from their packages.
    if has("dpkg-query") {
        let mut list = String::new();
        for (soname, path) in &libs {
            let real = path.canonicalize().unwrap_or_else(|_| path.clone());
            let Ok(owner) = output("dpkg-query", &["-S", s(&real)]) else { continue };
            let Some(pkg) = owner.lines().next().and_then(|l| l.split(':').next()).map(str::to_string) else { continue };
            let copyright = PathBuf::from(format!("/usr/share/doc/{pkg}/copyright"));
            if copyright.exists() {
                copy(&copyright, &stage.join(format!("licenses/{pkg}.copyright")))?;
                let ver = output("dpkg-query", &["-W", "-f=${Version}", &pkg]).unwrap_or_default();
                list.push_str(&format!("{soname}  {pkg}  {ver}\n"));
            }
        }
        if !list.is_empty() {
            std::fs::write(stage.join("licenses/LIBRARIES.txt"), list)?;
        }
    }

    // Every bundled program must start with only what the bundle carries.
    let missing: Vec<String> = bins
        .iter()
        .map(|b| {
            std::process::Command::new("ldd")
                .arg(b)
                .env("LD_LIBRARY_PATH", "")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        })
        .collect::<std::io::Result<Vec<_>>>()?
        .iter()
        .flat_map(|t| t.lines().filter(|l| l.contains("not found")).map(str::to_string).collect::<Vec<_>>())
        .collect();
    if !missing.is_empty() {
        bail!("unresolved libraries in the bundle:\n{}", missing.join("\n"));
    }
    let glibc = newest_glibc(&stage)?;
    std::fs::write(bundle_dir.join("STAGE"), s(&stage))?;
    println!("{} ({name}), needs {} or newer", stage.display(), glibc.as_deref().unwrap_or("an unknown glibc"));
    Ok(())
}

/// The newest GLIBC_x.y symbol version any bundled file asks for.
fn newest_glibc(stage: &Path) -> Result<Option<String>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(stage.join("bin"))?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    files.extend(std::fs::read_dir(stage.join("lib"))?.filter_map(|e| e.ok().map(|e| e.path())));
    let mut best: Option<(u32, u32)> = None;
    for f in files {
        let Ok(text) = output("objdump", &["-T", s(&f)]) else { continue };
        for word in text.split_whitespace() {
            let Some(v) = word.strip_prefix("GLIBC_").or_else(|| word.strip_prefix("(GLIBC_")) else { continue };
            let v = v.trim_end_matches(')');
            let mut parts = v.split('.').map(|p| p.parse::<u32>().ok());
            if let (Some(Some(a)), Some(Some(b))) = (parts.next(), parts.next())
                && best.is_none_or(|x| (a, b) > x)
            {
                best = Some((a, b));
            }
        }
    }
    Ok(best.map(|(a, b)| format!("GLIBC_{a}.{b}")))
}

pub fn appimage() -> Result<()> {
    let bundle_dir = target().join("bundle");
    let stage = PathBuf::from(std::fs::read_to_string(bundle_dir.join("STAGE")).context("run cargo xtask bundle-linux first")?.trim());
    let tool = std::env::var("APPIMAGETOOL").unwrap_or_else(|_| "appimagetool".into());
    let version = version()?;
    let arch = std::env::consts::ARCH;
    let app = bundle_dir.join("ShapeCraft.AppDir");
    clear(&app)?;
    std::fs::create_dir_all(app.join("usr/share/licenses/shapecraft"))?;
    run("cp", &["-a", s(&stage.join("bin")), s(&stage.join("lib")), s(&app.join("usr"))])?;
    if let Ok(entries) = std::fs::read_dir(stage.join("licenses")) {
        for e in entries.flatten() {
            copy(&e.path(), &app.join("usr/share/licenses/shapecraft").join(e.file_name()))?;
        }
    }
    for f in ["LICENSE-MIT", "LICENSE-APACHE"] {
        if stage.join(f).exists() {
            copy(&stage.join(f), &app.join("usr/share/licenses/shapecraft").join(f))?;
        }
    }
    // The launcher entry and icon sit at the top of an AppDir; Exec is the program inside it.
    let desktop = std::fs::read_to_string(root().join("packaging/linux/shapecraft.desktop"))?;
    let desktop: String = desktop
        .lines()
        .map(|l| {
            if l.starts_with("Exec=") {
                "Exec=shapecraft %F".to_string()
            } else if l.starts_with("Icon=") {
                "Icon=shapecraft".to_string()
            } else if l.starts_with("TryExec=") {
                String::new()
            } else {
                l.to_string()
            }
        })
        .map(|l| l + "\n")
        .collect();
    std::fs::write(app.join("shapecraft.desktop"), desktop)?;
    let icon = root().join("assets/icon/png/shapecraft-256.png");
    copy(&icon, &app.join("shapecraft.png"))?;
    copy(&icon, &app.join(".DirIcon"))?;
    std::fs::write(
        app.join("AppRun"),
        "#!/bin/sh\n# `shapecraft-cli` as the first argument runs the CLI (the MCP server) instead of the app.\n\
         here=\"$(dirname \"$(readlink -f \"$0\")\")\"\n\
         if [ \"${1:-}\" = \"shapecraft-cli\" ]; then shift; exec \"$here/usr/bin/shapecraft-cli\" \"$@\"; fi\n\
         exec \"$here/usr/bin/shapecraft\" \"$@\"\n",
    )?;
    set_exec(&app.join("AppRun"))?;
    let out = target().join(format!("shapecraft-{version}-linux-{arch}.AppImage"));
    let status = std::process::Command::new(&tool)
        .args(["--no-appstream", s(&app), s(&out)])
        .env("ARCH", arch)
        .status()
        .with_context(|| format!("couldn't start {tool}"))?;
    if !status.success() {
        bail!("{tool} failed ({status})");
    }
    println!("{} ({})", out.display(), mb(&out));
    Ok(())
}

/// A .deb and an .rpm of bundle-linux's folder (nfpm: https://nfpm.goreleaser.com), what the Craft App Suite's
/// launcher installs on Debian/Ubuntu and Fedora/openSUSE. The folder goes to /opt/shapecraft as it is (the programs
/// find their libraries beside them), with links in /usr/bin, the menu entry and the icons. installed-by-package.txt
/// tells ShapeCraft's updater that the package manager owns this copy (crates/update/src/install.rs).
pub fn packages() -> Result<()> {
    if !has("nfpm") {
        bail!("linux-packages needs nfpm (https://nfpm.goreleaser.com/install/)");
    }
    let bundle_dir = target().join("bundle");
    let stage = PathBuf::from(std::fs::read_to_string(bundle_dir.join("STAGE")).context("run cargo xtask bundle-linux first")?.trim());
    let version = version()?;
    let arch = std::env::consts::ARCH;
    let (deb_arch, glibc) = (
        match arch {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            other => bail!("no package architecture for {other}"),
        },
        newest_glibc(&stage)?.and_then(|g| g.strip_prefix("GLIBC_").map(str::to_string)),
    );
    let tree = bundle_dir.join("package");
    clear(&tree)?;
    let opt = tree.join("opt/shapecraft");
    std::fs::create_dir_all(&opt)?;
    run("cp", &["-a", s(&stage.join("bin")), s(&stage.join("lib")), s(&stage.join("licenses")), s(&opt)])?;
    for f in ["LICENSE-MIT", "LICENSE-APACHE", "ATTRIBUTION.md"] {
        if stage.join(f).exists() {
            copy(&stage.join(f), &opt.join(f))?;
        }
    }
    copy(&root().join("packaging/linux/installed-by-package.txt"), &opt.join("installed-by-package.txt"))?;
    let share = tree.join("usr/share");
    copy(&root().join("packaging/linux/shapecraft.desktop"), &share.join("applications/shapecraft.desktop"))?;
    // Reading a 3D mouse without spacenavd (docs/3d-mouse.md).
    let rule = "70-shapecraft-spacemouse.rules";
    copy(&root().join("packaging/linux").join(rule), &tree.join("usr/lib/udev/rules.d").join(rule))?;
    copy(&root().join("assets/icon/shapecraft.svg"), &share.join("icons/hicolor/scalable/apps/shapecraft.svg"))?;
    for n in [16, 32, 48, 64, 128, 256, 512] {
        copy(
            &root().join("assets/icon/png").join(format!("shapecraft-{n}.png")),
            &share.join(format!("icons/hicolor/{n}x{n}/apps/shapecraft.png")),
        )?;
    }

    let libc = glibc.map(|g| format!(" (>= {g})")).unwrap_or_default();
    let (deb_depends, rpm_depends) = package_depends(&system_needed(&opt)?, &libc)?;
    let config = format!(
        r#"name: shapecraft
arch: {deb_arch}
platform: linux
version: {version}
version_schema: semver
release: 1
section: graphics
priority: optional
maintainer: ShapeCraft contributors <https://github.com/jackharvest/shapecraft/issues>
vendor: ShapeCraft contributors
homepage: https://jackharvest.com/shapecraft/
license: MIT OR Apache-2.0
description: |-
  Local-first direct-modeling CAD: sketch, push and pull, fillet and combine solids
  with a pencil, a touchscreen or a mouse. Opens and writes STEP, IGES, STL, OBJ and 3MF.
  Includes shapecraft-cli, a headless runner and MCP server.
overrides:
  deb:
    depends:
{deb_depends}
    recommends:
      - libwayland-client0
      - libxcursor1
      - libxi6
      - libxrandr2
      - xdg-desktop-portal
  rpm:
    # By library rather than package name: Fedora and openSUSE name the packages differently (vulkan-loader and
    # libvulkan1, libxkbcommon and libxkbcommon0), and an unknown name can't be installed at all.
    depends:
{rpm_depends}
    recommends:
      - libwayland-client.so.0()(64bit)
      - libXcursor.so.1()(64bit)
      - libXi.so.6()(64bit)
      - libXrandr.so.2()(64bit)
      - xdg-desktop-portal
contents:
  - src: {opt}/
    dst: /opt/shapecraft/
    type: tree
  - src: /opt/shapecraft/bin/shapecraft
    dst: /usr/bin/shapecraft
    type: symlink
  - src: /opt/shapecraft/bin/shapecraft-cli
    dst: /usr/bin/shapecraft-cli
    type: symlink
  - src: {share}/
    dst: /usr/share/
    type: tree
  - src: {rules}/
    dst: /usr/lib/udev/rules.d/
    type: tree
"#,
        opt = opt.display(),
        share = share.display(),
        rules = tree.join("usr/lib/udev/rules.d").display(),
        deb_depends = deb_depends.iter().map(|d| format!("      - {d}")).collect::<Vec<_>>().join("\n"),
        rpm_depends = rpm_depends.iter().map(|d| format!("      - {d}")).collect::<Vec<_>>().join("\n"),
    );
    let yaml = bundle_dir.join("nfpm.yaml");
    std::fs::write(&yaml, config)?;
    for kind in ["deb", "rpm"] {
        let out = target().join(format!("shapecraft-{version}-linux-{arch}.{kind}"));
        let _ = std::fs::remove_file(&out);
        run("nfpm", &["package", "-f", s(&yaml), "-p", kind, "-t", s(&out)])?;
        println!("{} ({})", out.display(), mb(&out));
    }
    Ok(())
}

/// The Debian package for each library the programs or a bundled library link but the bundle leaves to the system
/// (SYSTEM). The packages' Depends are made from what is actually linked (`system_needed`), so a new one can't be
/// forgotten: 0.14.2's .deb and .rpm left out fontconfig, freetype, X11, lzma, zlib and zstd, and the CLI didn't
/// start on a minimal Debian or Ubuntu.
const DEBIAN_PACKAGES: [(&str, &str); 19] = [
    ("libgcc_s.so.1", "libgcc-s1"),
    ("libstdc++.so.6", "libstdc++6"),
    ("libX11.so.6", "libx11-6"),
    ("libxcb.so.1", "libxcb1"),
    ("libfontconfig.so.1", "libfontconfig1"),
    ("libfreetype.so.6", "libfreetype6"),
    ("libexpat.so.1", "libexpat1"),
    ("liblzma.so.5", "liblzma5"),
    ("libz.so.1", "zlib1g"),
    ("libzstd.so.1", "libzstd1"),
    ("liblz4.so.1", "liblz4-1"),
    ("libxkbcommon.so.0", "libxkbcommon0"),
    ("libGL.so.1", "libgl1"),
    ("libEGL.so.1", "libegl1"),
    ("libvulkan.so.1", "libvulkan1"),
    ("libwayland-client.so.0", "libwayland-client0"),
    ("libdbus-1.so.3", "libdbus-1-3"),
    ("libudev.so.1", "libudev1"),
    ("libdrm.so.2", "libdrm2"),
];
/// glibc's own libraries: libc6 (and every rpm distribution's glibc) brings them.
const GLIBC: [&str; 7] =
    ["libc.so.6", "libm.so.6", "libdl.so.2", "librt.so.1", "libpthread.so.0", "ld-linux-x86-64.so.2", "ld-linux-aarch64.so.1"];

/// Every library the folder's programs and libraries link that isn't inside it (patchelf --print-needed).
fn system_needed(folder: &Path) -> Result<Vec<String>> {
    let lib = folder.join("lib");
    let bundled: BTreeSet<String> =
        std::fs::read_dir(&lib)?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder.join("bin"))?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    files.extend(bundled.iter().map(|n| lib.join(n)));
    let mut needed = BTreeSet::new();
    for f in files {
        for n in output("patchelf", &["--print-needed", s(&f)])?.lines().map(str::trim).filter(|n| !n.is_empty()) {
            if !bundled.contains(n) {
                needed.insert(n.to_string());
            }
        }
    }
    Ok(needed.into_iter().collect())
}

/// The .deb's and the .rpm's Depends for these linked system libraries, plus what is opened at run time (Vulkan or
/// EGL, xkbcommon). `libc` is the glibc version suffix (" (>= 2.35)"). A library DEBIAN_PACKAGES doesn't know stops
/// the build.
fn package_depends(needed: &[String], libc: &str) -> Result<(Vec<String>, Vec<String>)> {
    let mut deb = vec![format!("libc6{libc}"), "libxkbcommon0".into(), "libvulkan1 | libegl1".into()];
    let mut rpm = vec!["libxkbcommon.so.0()(64bit)".to_string(), "(libvulkan.so.1()(64bit) or libEGL.so.1()(64bit))".into()];
    let mut unknown = Vec::new();
    for n in needed.iter().filter(|n| !GLIBC.contains(&n.as_str())) {
        let Some((_, pkg)) = DEBIAN_PACKAGES.iter().find(|(so, _)| so == n) else {
            unknown.push(n.clone());
            continue;
        };
        if !deb.iter().any(|d| d == pkg) {
            deb.push((*pkg).to_string());
        }
        let cap = format!("{n}()(64bit)");
        if !rpm.contains(&cap) {
            rpm.push(cap);
        }
    }
    if !unknown.is_empty() {
        bail!("no package known for {} (add it to DEBIAN_PACKAGES in xtask/src/linux.rs)", unknown.join(", "));
    }
    Ok((deb, rpm))
}

#[cfg(test)]
mod tests {
    #[test]
    fn linked_libraries_become_dependencies() {
        let needed: Vec<String> = ["libc.so.6", "libX11.so.6", "libfontconfig.so.1", "libz.so.1"].map(String::from).to_vec();
        let Ok((deb, rpm)) = super::package_depends(&needed, " (>= 2.35)") else { panic!("known libraries") };
        for d in ["libc6 (>= 2.35)", "libx11-6", "libfontconfig1", "zlib1g", "libvulkan1 | libegl1"] {
            assert!(deb.iter().any(|x| x == d), "{d} in {deb:?}");
        }
        assert!(rpm.iter().any(|d| d == "libfontconfig.so.1()(64bit)"), "{rpm:?}");
        assert!(!rpm.iter().chain(&deb).any(|d| d.starts_with("libc.so")), "glibc's own come with libc6");
        assert!(super::package_depends(&["libmystery.so.3".to_string()], "").is_err(), "an unknown library stops the build");
    }
}

#[cfg(unix)]
fn set_exec(p: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_exec(_: &Path) -> Result<()> {
    Ok(())
}
