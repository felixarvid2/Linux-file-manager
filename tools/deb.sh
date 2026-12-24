#!/bin/bash
# Bygger ett deb-paket av Stowfold i target/deb. Paketet går att installera där
# glibc är minst lika nytt som här: bygg på Ubuntu 24.04 för Pop!_OS och
# Ubuntu 24.04, Debian 13 och nyare.
#
#   sudo apt install libxkbcommon-dev libwayland-dev dpkg-dev
#   tools/deb.sh
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(dpkg --print-architecture)
# Samma källkod ger samma tider i paketet
SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}
export SOURCE_DATE_EPOCH
umask 022

cargo build --release --locked

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
root=$work/stowfold
install -Dm755 target/release/stowfold "$root/usr/bin/stowfold"
install -Dm644 -t "$root/usr/share/applications" data/io.github.felixarvid2.Stowfold.desktop
install -Dm644 -t "$root/usr/share/metainfo" data/io.github.felixarvid2.Stowfold.metainfo.xml
install -Dm644 -t "$root/usr/share/icons/hicolor/scalable/apps" data/io.github.felixarvid2.Stowfold.svg
install -Dm644 -t "$root/usr/share/icons/hicolor/symbolic/apps" data/io.github.felixarvid2.Stowfold-symbolic.svg
cat > "$work/copyright" <<'EOF'
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Stowfold
Source: https://github.com/felixarvid2/Linux-file-manager

Files: *
Copyright: 2026 felixarvid2
License: GPL-3.0-or-later
 On Debian systems, the full text of the GNU General Public License version 3
 can be found in the file /usr/share/common-licenses/GPL-3.
EOF
install -Dm644 "$work/copyright" "$root/usr/share/doc/stowfold/copyright"
maintainer='felixarvid2 <felixarvid2@users.noreply.github.com>'
printf 'stowfold (%s) stable; urgency=medium\n\n  * %s\n\n -- %s  %s\n' "$version" \
    'See https://github.com/felixarvid2/Linux-file-manager/releases' "$maintainer" \
    "$(LC_ALL=C date -uRd "@$SOURCE_DATE_EPOCH")" | gzip -9n > "$work/changelog.gz"
install -Dm644 -t "$root/usr/share/doc/stowfold" "$work/changelog.gz"

# Det som länkas in, med de versioner som krävs
mkdir "$work/debian"
printf 'Source: stowfold\n\nPackage: stowfold\nArchitecture: any\n' > "$work/debian/control"
depends=$(cd "$work" && dpkg-shlibdeps -O "$root/usr/bin/stowfold" | sed -n 's/^shlibs:Depends=//p')

mkdir "$root/DEBIAN"
# Wayland öppnas först när programmet startar, så shlibdeps ser det inte
cat > "$root/DEBIAN/control" <<EOF
Package: stowfold
Version: $version
Architecture: $arch
Maintainer: $maintainer
Installed-Size: $(du -sk --apparent-size "$root/usr" | cut -f1)
Depends: $depends, libwayland-client0
Recommends: libegl1, libvulkan1, mesa-vulkan-drivers, xdg-utils, udisks2, ffmpeg, poppler-utils
Suggests: git, libarchive-tools
Conflicts: hylla
Replaces: hylla
Section: utils
Priority: optional
Homepage: https://github.com/felixarvid2/Linux-file-manager
Description: file manager for the COSMIC desktop
 Columns, split view, quick look, tabs, undo, tags, batch rename and a map of
 what takes up space. Files from different folders are collected on a shelf,
 and then copied or moved all at once.
EOF
(cd "$root" && find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums)

mkdir -p target/deb
deb=target/deb/stowfold_${version}_$arch.deb
dpkg-deb --root-owner-group -Zxz --build "$root" "$deb"
(cd target/deb && sha256sum "$(basename "$deb")" | tee "$(basename "$deb").sha256")
