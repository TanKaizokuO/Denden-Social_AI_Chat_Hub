#!/usr/bin/env bash
# Build installable packages into dist/.
# Usage: scripts/package.sh [deb|rpm|arch|all]
# deb is built on this system, which has to be Debian-based. rpm and arch are
# built in Docker containers of those systems, against their own libraries.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
for file in packaging/arch/PKGBUILD packaging/fedora/denden.spec; do
  grep -qE "^(pkgver=|Version: +)$version\$" "$file" || { echo "$file is not at version $version" >&2; exit 1; }
done
repo=Denden-Social_AI_Chat_Hub
mkdir -p dist
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The files as they are now, laid out like GitHub's archive of a tag.
source_archive() {
  git ls-files -co --exclude-standard -z |
    tar -czf "$1/denden-$version.tar.gz" --null -T - --transform "s|^|$repo-$version/|"
}

deb() {
  cargo build --release --locked
  local root="$work/deb/root" arch
  arch=$(dpkg --print-architecture)
  scripts/stage.sh "$root"
  install -Dm644 LICENSE "$root/usr/share/doc/denden/copyright"
  # dpkg-shlibdeps turns the libraries the program uses into package names.
  mkdir -p "$work/deb/debian" "$root/DEBIAN"
  printf 'Source: denden\n\nPackage: denden\nArchitecture: any\nDescription: x\n' > "$work/deb/debian/control"
  local needs
  needs=$(cd "$work/deb" && dpkg-shlibdeps -O root/usr/bin/denden 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
  cat > "$root/DEBIAN/control" <<CONTROL
Package: denden
Version: $version
Architecture: $arch
Maintainer: TanKaizokuO <TanKaizokuO@users.noreply.github.com>
Section: net
Priority: optional
Installed-Size: $(du -sk --exclude=DEBIAN "$root" | cut -f1)
Depends: $needs, hicolor-icon-theme
Recommends: gstreamer1.0-plugins-good, gstreamer1.0-libav
Homepage: https://github.com/TanKaizokuO/Denden-Social_AI_Chat_Hub
Description: chat and social websites as tabs in one window
 Denden keeps WhatsApp, Instagram, LinkedIn, X, Claude and Gemini as tabs in
 one window. Every account has its own name, login, unread count and
 notification choice.
CONTROL
  dpkg-deb --root-owner-group --build "$root" "dist/denden_${version}_$arch.deb"
}

# in_container <image> <folder> <commands>: runs them with the folder at /work.
in_container() {
  docker run --rm -v "$2:/work" -w /work "$1" bash -ec "$3"
}

rpm() {
  mkdir -p "$work/rpm"
  source_archive "$work/rpm"
  cp packaging/fedora/denden.spec "$work/rpm/"
  in_container fedora:latest "$work/rpm" "
    dnf -yq install rpm-build cargo gcc 'pkgconfig(gtk4)' 'pkgconfig(webkitgtk-6.0)'
    rpmbuild -bb --define '_sourcedir /work' --define '_topdir /tmp/rpm' --define '_rpmdir /work/out' denden.spec
    chown -R $(id -u):$(id -g) /work"
  cp "$work"/rpm/out/*/denden-*.rpm dist/
}

arch() {
  mkdir -p "$work/arch"
  source_archive "$work/arch"
  cp packaging/arch/PKGBUILD "$work/arch/"
  in_container archlinux:base-devel "$work/arch" "
    pacman -Syu --noconfirm --needed cargo gtk4 webkitgtk-6.0 >/dev/null
    useradd -m builder && chown -R builder /work
    runuser -u builder -- makepkg
    chown -R $(id -u):$(id -g) /work"
  cp "$work"/arch/denden-*.pkg.tar.zst dist/
}

case "${1:-all}" in
  deb|rpm|arch) "$1" ;;
  all) deb; rpm; arch ;;
  *) echo "usage: scripts/package.sh [deb|rpm|arch|all]" >&2; exit 2 ;;
esac
ls -1 dist
