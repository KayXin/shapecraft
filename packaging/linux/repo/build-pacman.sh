#!/usr/bin/env bash
# ShapeCraft's pacman repository, built from one release's .deb with packaging/aur's PKGBUILD. Goes beside the apt and
# rpm ones (build-repo.sh). Runs as root on Arch (archlinux:base-devel): makepkg and repo-add aren't packaged elsewhere.
#
#   packaging/linux/repo/build-pacman.sh DEB TAG OUT KEYID
#
# KEYID is a secret key already in gpg's keyring. OUT/x86_64 gets shapecraft-bin-<version>-1-x86_64.pkg.tar.zst with
# its .sig, and the signed database (shapecraft.db, shapecraft.files).
set -euo pipefail
deb=$(realpath "$1") tag=$2 out=$3 key=$4
here=$(cd "$(dirname "$0")" && pwd)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
id builder > /dev/null 2>&1 || useradd -m builder
cp "$deb" "$work/"
sha=$(sha256sum "$deb" | cut -d' ' -f1)
bash "$here/../../aur/render.sh" "$tag" "$sha" > "$work/PKGBUILD"
chown -R builder "$work"
# -d: only repackaging, so what it needs to run isn't needed here.
su builder -c "cd '$work' && PACKAGER='ShapeCraft <https://github.com/jackharvest/shapecraft>' makepkg -df --noconfirm"

mkdir -p "$out/x86_64"
cp "$work"/shapecraft-bin-*.pkg.tar.zst "$out/x86_64/"
cd "$out/x86_64"
for p in *.pkg.tar.zst; do
  gpg --batch --yes --local-user "$key" --detach-sign --no-armor -o "$p.sig" "$p"
done
repo-add --sign --key "$key" shapecraft.db.tar.gz ./*.pkg.tar.zst
# Plain files where repo-add leaves links: a static host has no links.
for f in db files; do
  for s in '' .sig; do
    rm -f "shapecraft.$f$s"
    mv "shapecraft.$f.tar.gz$s" "shapecraft.$f$s"
  done
done
rm -f ./*.old ./*.old.sig
ls -l
