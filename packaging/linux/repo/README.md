# Installing ShapeCraft with your package manager (Linux)

ShapeCraft has its own apt, dnf/zypper and pacman repositories, so it updates with the rest of your system. The
AppImage, .deb and .rpm stay on the [releases page](https://github.com/jackharvest/shapecraft/releases) as before.

A copy installed this way leaves updating to the package manager: ShapeCraft still tells you when a new version is
out, then `apt upgrade` (or `dnf upgrade`, `zypper update`, `pacman -Syu`) installs it.

## Debian, Ubuntu, Linux Mint, Pop!_OS (apt)

```sh
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://jackharvest.github.io/shapecraft/shapecraft.asc | sudo tee /etc/apt/keyrings/shapecraft.asc > /dev/null
curl -fsSL https://jackharvest.github.io/shapecraft/shapecraft.sources | sudo tee /etc/apt/sources.list.d/shapecraft.sources > /dev/null
sudo apt update && sudo apt install shapecraft
```

## Fedora (dnf)

```sh
sudo curl -fsSLo /etc/yum.repos.d/shapecraft.repo https://jackharvest.github.io/shapecraft/shapecraft.repo
sudo dnf install shapecraft
```

## openSUSE (zypper)

```sh
sudo zypper addrepo https://jackharvest.github.io/shapecraft/shapecraft.repo
sudo zypper install shapecraft
```

## Arch, CachyOS, EndeavourOS, Manjaro (pacman)

```sh
curl -fsSLO https://jackharvest.github.io/shapecraft/shapecraft.asc
sudo pacman-key --add shapecraft.asc
sudo pacman-key --lsign-key 736CADF40E714D74D9A0088E7CA2D397402FE627
printf '\n[shapecraft]\nServer = https://jackharvest.github.io/shapecraft/arch/$arch\n' | sudo tee -a /etc/pacman.conf
sudo pacman -Syu shapecraft-bin
```

A ShapeCraft package you converted from the .deb yourself (debtap) goes first: `sudo pacman -R` it, then install
this one. Your projects and settings stay.

## Removing it

`sudo apt remove shapecraft` (and delete `/etc/apt/sources.list.d/shapecraft.sources` and
`/etc/apt/keyrings/shapecraft.asc`), `sudo dnf remove shapecraft` (and `/etc/yum.repos.d/shapecraft.repo`),
`sudo zypper removerepo shapecraft`, `sudo pacman -R shapecraft-bin` (and the `[shapecraft]` lines in
`/etc/pacman.conf`). Your projects stay where they are.

## For maintainers

The release workflow builds all of this from each release's .deb and .rpm (`build-repo.sh`, `build-pacman.sh`), signs it with the key in
the `PACKAGES_GPG_PRIVATE_KEY` secret and publishes it on GitHub Pages. The AUR package (`packaging/aur`) and the snap
(`packaging/snap`) are pushed by the same workflow once their secrets are set; until then neither exists. `packages.yml` installs each of them in a clean container of
every distribution above. The checklist and the decisions behind it: docs/linux-packages.md.
