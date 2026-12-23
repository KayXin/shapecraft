# Linux package managers

ShapeCraft ships to Linux as an AppImage, .deb and .rpm on every GitHub release. On top of those it is
published to the package managers people use to install and update everything else (#133). Install instructions:
[packaging/linux/repo/README.md](../packaging/linux/repo/README.md), also served at
https://jackharvest.github.io/shapecraft/.

| Channel | Who it serves | Made from | Updated by | One-time setup |
|---|---|---|---|---|
| apt repository (GitHub Pages) | Debian 12+, Ubuntu 22.04+, Mint, Pop!_OS | the release's .deb | release.yml `linux-repos` | `setup-publishing.sh repos` |
| rpm repository (GitHub Pages) | Fedora (dnf), openSUSE Tumbleweed and Leap 16 (zypper) | the release's .rpm | release.yml `linux-repos` | (same key) |
| pacman repository (GitHub Pages) | Arch, CachyOS, EndeavourOS, Manjaro | the release's .deb | release.yml `linux-repos` | (same key) |
| AUR `shapecraft-bin` (not yet) | Arch, CachyOS, EndeavourOS, Manjaro | the release's .deb | release.yml `aur` | `setup-publishing.sh aur` |
| Snap Store `shapecraft` (beta, edge; not yet) | Ubuntu and any distribution with snapd | the release's .deb | release.yml `snap` | `setup-publishing.sh snap` |

All of them repackage the same programs as the GitHub release (built once on Ubuntu 22.04, glibc 2.35), so there is
nothing new to build or keep in step per release: tagging a release publishes all of them. `packages.yml` installs
each one in a clean container of every distribution in the table and runs the CLI's kernel smoke test; run it
before changing anything here.

## Updates

A copy installed by a package manager leaves updating to it. ShapeCraft still checks for new versions and says
"Update it in your package manager" (crates/update/src/install.rs):

- apt/dnf/zypper repository: the source file (`/etc/apt/sources.list.d/shapecraft.sources`,
  `/etc/yum.repos.d/shapecraft.repo`, `/etc/zypp/repos.d/shapecraft.repo`) is there.
- pacman repository or AUR: `/opt/shapecraft/installed-by-pacman.txt` (the PKGBUILD writes it instead of the .deb's marker).
- Snap: `$SNAP`. Flatpak, if it ever comes: `$FLATPAK_ID`.
- A .deb or .rpm installed by hand still updates itself through pkexec, as before. A package converted to pacman's
  format on Arch (debtap) is left to pacman and points at the pacman repository.

## Dependencies

The .deb and .rpm Depends are made from what the programs and their bundled libraries actually link
(`patchelf --print-needed`, xtask `package_depends`). A library xtask doesn't know a package for stops the build.
The rpm names libraries, not packages (`libX11.so.6()(64bit)`), so one .rpm installs on Fedora and openSUSE alike.
Vulkan, EGL, Wayland and X11 always come from the system, never from the bundle.

Not supported: RHEL, Rocky and Alma 9 (glibc 2.34, older than the 2.35 the programs need), Debian 11 and Ubuntu 20.04
for the same reason.

## Not now, and why

- **Flathub.** Three rules stand in the way today: every app must be built from source inside Flathub's builder (our
  OCCT, Rust and C++ shim would have to build there offline from vendored sources); only stable software is accepted,
  and ShapeCraft is an alpha; and Flathub's policy refuses AI-generated or AI-assisted manifests and submission pull
  requests, while ShapeCraft is built with AI coding help (README). Revisit once ShapeCraft leaves alpha, with a
  manifest and submission written by a person. The updater already defers to Flatpak.
- **A PPA or Fedora COPR.** Both build from source packages on their own servers. The Pages repositories reach the
  same people with the binaries we already test, with no second build to keep green.
- **Nix (nixpkgs).** Built from source against nixpkgs' own OCCT. Worth doing when someone who uses Nix offers to
  maintain it; the repository's flake.nix is a start.
- **Homebrew cask (macOS).** Homebrew disables casks that fail Gatekeeper since September 2026, and the macOS app
  isn't signed or notarized. A cask follows signing.
- **winget / Scoop (Windows).** Cheap to add (a manifest per release, opened by a bot). Next, if Windows users ask.

## Keys and secrets

| Secret | What | Expires |
|---|---|---|
| `PACKAGES_GPG_PRIVATE_KEY` | RSA 4096 key signing the apt Release files, the rpm packages and repomd.xml, the pacman package and database | 5 years |
| `AUR_SSH_PRIVATE_KEY` | ssh key of the AUR account that owns shapecraft-bin | never |
| `SNAPCRAFT_STORE_CREDENTIALS` | `snapcraft export-login`, shapecraft only, beta and edge only | 1 year |

The repository key's public half is `packaging/linux/repo/shapecraft.asc` and is served beside the repositories.
The same key signs every release's `SHA256SUMS.txt` (`SHA256SUMS.txt.asc` beside it, release.yml `publish`), so any
download can be checked: `gpg --import shapecraft.asc && gpg --verify SHA256SUMS.txt.asc SHA256SUMS.txt`, then
`sha256sum -c --ignore-missing SHA256SUMS.txt`. Key 736CADF40E714D74D9A0088E7CA2D397402FE627 (created 2026-12-18,
expires 2031-12-17).
Replacing it means every user re-downloads the key, so extend it instead: `setup-publishing.sh repos` leaves a backup
of the private key for the owner's password manager; `gpg --import` it, `gpg --quick-set-expire`, and set the secret
again.
