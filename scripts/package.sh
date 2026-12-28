#!/usr/bin/env bash
# Build installable packages into dist/.
# Usage: scripts/package.sh [deb|rpm|arch|flatpak|all|mac]
# deb is built on this system, which has to be Debian-based. rpm and arch are
# built in Docker containers of those systems, against their own libraries.
# flatpak needs org.flatpak.Builder, org.gnome.Sdk and the rust-stable extension.
# mac is built on a Mac, for both Apple Silicon and Intel. The rest is for Linux.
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

flatpak_bundle() {
  local id=io.github.TanKaizokuO.Denden
  mkdir -p "$work/flatpak"
  source_archive "$work/flatpak"
  mv "$work/flatpak/denden-$version.tar.gz" "$work/flatpak/denden.tar.gz"
  cp "packaging/flatpak/$id.yml" "$work/flatpak/"
  (cd "$work/flatpak" && flatpak run --filesystem="$work" org.flatpak.Builder \
    --user --disable-rofiles-fuse --force-clean --repo=repo build "$id.yml")
  flatpak build-bundle "$work/flatpak/repo" "dist/denden-$version-$(uname -m).flatpak" "$id" \
    --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
}

mac() {
  export MACOSX_DEPLOYMENT_TARGET=14.0 # the same as in Info.plist
  local target app="$work/mac/Denden.app"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  for target in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release --locked --target "$target"
  done
  lipo -create -output "$app/Contents/MacOS/denden" \
    target/{aarch64,x86_64}-apple-darwin/release/denden
  sed "s/@VERSION@/$version/" packaging/mac/Info.plist > "$app/Contents/Info.plist"
  cp packaging/mac/Denden.icns "$app/Contents/Resources/"
  # "-" signs without an Apple developer account. Apple Silicon runs nothing unsigned.
  codesign --force --sign - "$app"
  codesign --verify --strict "$app"
  ln -s /Applications "$work/mac/Applications"
  hdiutil create -quiet -volname Denden -srcfolder "$work/mac" -format UDZO -ov "dist/Denden-$version-mac.dmg"
}

case "${1:-all}" in
  deb|rpm|arch|mac) "$1" ;;
  flatpak) flatpak_bundle ;;
  all) deb; rpm; arch; flatpak_bundle ;;
  *) echo "usage: scripts/package.sh [deb|rpm|arch|flatpak|all|mac]" >&2; exit 2 ;;
esac
ls -1 dist
