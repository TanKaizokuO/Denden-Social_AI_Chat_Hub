#!/usr/bin/env bash
# Put the files of a finished release build where a package wants them.
# Usage: scripts/stage.sh <package root>   (PREFIX is /usr unless set)
set -euo pipefail
root=${1:?usage: stage.sh <package root>}
cd "$(dirname "$0")/.."

id=io.github.TanKaizokuO.Denden
prefix="${root%/}${PREFIX:-/usr}"
share="$prefix/share"
install -Dm755 target/release/denden "$prefix/bin/denden"
install -Dm644 "data/$id.svg" "$share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 "data/$id.metainfo.xml" "$share/metainfo/$id.metainfo.xml"
install -d "$share/applications"
sed "s|@BIN@|denden|" "data/$id.desktop.in" > "$share/applications/$id.desktop"
chmod 644 "$share/applications/$id.desktop"
