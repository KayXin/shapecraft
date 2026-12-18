# Updates

ShapeCraft keeps itself up to date. Nobody has to visit a download page.

## What the user sees

- **Nothing, most of the time.** A few seconds after starting, and once a day while it stays open, ShapeCraft asks
  GitHub whether a newer version exists. A check that fails (offline, rate limited) stays silent and is tried again
  an hour later.
- **A quiet pill in the bottom-right corner** while a new version downloads ("Downloading ShapeCraft 0.4.1 · 42%"),
  then "ShapeCraft 0.4.1 is ready · Restart". Clicking its text opens a card with the release notes, Restart Now,
  Later and Skip This Version. Its × hides it for the session; the update still waits.
- **Closing with an update ready asks once**: Update and Close, Update and Reopen, or Not Now, with a box to always
  update when closing (Preferences ▸ ShapeCraft ▸ Updates ▸ When Closing: Always Update). Work is saved first.
- **Help ▸ Check for Updates…** and **Preferences ▸ ShapeCraft ▸ Updates ▸ Check Now** check at once and say the
  result even when nothing is new. Preferences also turns off automatic checks or background downloads.

## What it does

`crates/update` (`shapecraft-update`, no UI) holds the flow; `crates/ui-egui/src/updates.rs` draws it.

1. **Check:** one request to `api.github.com/repos/jackharvest/shapecraft/releases`. Nothing else is sent: no
   identifiers, no usage data. The newest release with a higher `MAJOR.MINOR.PATCH` is offered (a label such as the
   `-alpha` that tags carried up to 0.14.21 isn't compared). Drafts, and any release page or file outside this repository, are ignored.
2. **Download** in the background into `<cache>/ShapeCraft/updates/<version>/`: the one file this installation
   updates from, checked against the release's `SHA256SUMS.txt`. A file that doesn't match is deleted.
3. **Unpack** there: the `.app` out of the disk image, a portable copy's files out of the MSI (`msiexec /a`, which
   installs nothing), or an unpacked Linux folder's files out of the .deb.
4. **Install when ShapeCraft closes:** the update helper, `shapecraft-update` (a small Rust program shipped beside
   ShapeCraft, crates/update/src/helper.rs), is copied into the updates folder and started with a plan file. It waits
   for ShapeCraft to exit (ShapeCraft holds `running.lock` there until it does), swaps the new version in, and
   starts it again if asked. Its log is `<cache>/ShapeCraft/updates/update.log`. Up to 0.14.21 this was a shell or
   PowerShell script: no script host is started any more (antivirus tools flag hidden, encoded PowerShell), and
   every program the helper runs (`msiexec`, `pkexec` with the package tool, `open`) gets its full path and its
   arguments as a list. Windows Installer is asked through its own API (msi.dll) which installed copy is this one.

| Installed as | Downloads | Swap |
|---|---|---|
| macOS `ShapeCraft.app` (anywhere writable, usually Applications) | `…-macos-universal.dmg` (up to 0.8.5: `…-macos-<arch>.dmg`, see below) | old bundle aside, new one in, old removed |
| Windows MSI (`installed-by-msi.txt` beside the program) | `…-windows-x64.msi` | `msiexec /i` with a progress bar only (a major upgrade of the same product), into the same folder and for the same users (per-user or everyone, as Windows Installer reports for this copy) |
| Windows, by the old setup program (up to 0.7.10) | `…-windows-x64.msi` | the MSI into the same folder, then the setup program's uninstaller, Apps & features entry and Start menu folder are removed |
| Windows portable (unzipped, no installer) | `…-windows-x64.msi`, unpacked with `msiexec /a` (up to 0.14.3: the portable zip) | new files copied over the folder; it stays portable |
| Windows on Arm (native Arm64 build, MSI or portable) | `…-windows-arm64.msi` | as above (an x64 copy running under emulation keeps updating from x64) |
| Linux AppImage | `…-linux-x86_64.AppImage` | new file moved over the old one |
| Linux folder (`bin/`, `lib/`, unpacked from the old tarball or put in `~/.local/lib/shapecraft` by `install.sh`) | `…-linux-x86_64.deb`, its `opt/shapecraft` (up to 0.14.3: the tarball) | old folder aside, new one in (the folder's own extras, such as `share/`, kept), old removed |
| Linux .deb (`/opt/shapecraft`, `installed-by-package.txt` there, dpkg lists the package) | `…-linux-x86_64.deb` | `pkexec apt-get install` (or `dpkg -i`) of the new package: the desktop asks for the password |
| Linux .rpm (the same, without dpkg's list) | `…-linux-x86_64.rpm` | `pkexec dnf install` (or `zypper install`, or `rpm -U`) of the new package |

**What a release carries** (from 0.14.5): the universal Mac `.dmg`, the x64 and Arm64 `.msi`, the AppImage, `.deb`
and `.rpm`, the Android `.apk` and the iPhone `.ipa`, plus `SHA256SUMS.txt`. 0.14.4 was the bridge: it still carried
the Windows setup program and portable zips, the Linux tarball and the Mac disk image's two extra per-chip names, and
taught every copy to update from the files above. A copy older than 0.14.4 that skips it finds no file of its kind in
0.14.5 and offers the download page instead.

A copy that can't update in place says why and offers the download page instead: one running from its disk image
or from App Translocation (macOS: move it to Applications), or a .deb or .rpm copy on a system without `pkexec` to
ask for the password (install the next version's package by hand).

Development builds (anything not built by the release workflow, which sets `SHAPECRAFT_RELEASE=1`) never check on
their own. `SHAPECRAFT_UPDATE_CHECK=1` makes one check, `=0` stops a release build from checking.
`SHAPECRAFT_PRETEND_VERSION=0.4.0` makes a copy report that version for one run, to try an update against a
published release.

## Launchers

A launcher that installs and updates ShapeCraft itself (the ArtCraft Launcher, if ShapeCraft joins it as a community
app) sets `SHAPECRAFT_MANAGED_BY=<its name>` when it starts ShapeCraft, or records the installation in its
`installed.json` (in its data folder: `%LOCALAPPDATA%\ArtCraft Launcher`, `~/Library/Application Support/ArtCraft
Launcher`, `~/.local/share/artcraft-launcher`): `apps.shapecraft.path` for a `.app`, AppImage or unpacked folder it put
somewhere, `releases.shapecraft.package` (the MSI's product code) for an MSI it installed. ShapeCraft then still
checks, but says to update in that launcher and never downloads or replaces files. A copy installed any other way
keeps updating itself, launcher or not. (The launcher's portable copy keeps its record beside itself, where
ShapeCraft can't know to look: such a copy keeps updating itself too, which the launcher shows as a newer version.)

The ArtCraft Launcher's stable channel takes only versions without a pre-release label (`0.15.0`, not `0.15.0-alpha`),
and on macOS installs only a disk image signed with the Developer ID its catalog names. Release files already follow the Craft App Suite's naming
(`shapecraft-<version>-<os>-<arch>[-portable].<ext>` and `SHA256SUMS.txt`), so a launcher can pick them as it picks
the suite's own.

## Control channel (for tests)

`update.state`, `update.check`, `update.download`, `app.close` (as the window's close button), and
`update.answer {choice: update | reopen | not_now | cancel}` for the closing question.
