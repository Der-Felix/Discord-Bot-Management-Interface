#!/bin/sh
# Lädt die neueste Version von yt-dlp in einen Ordner und prüft ihre Prüfsumme.
set -eu

target=${1:?Aufruf: update-yt-dlp.sh ORDNER}
base=https://github.com/yt-dlp/yt-dlp/releases/latest/download

case $(uname -m) in
    x86_64) name=yt-dlp_linux ;;
    aarch64) name=yt-dlp_linux_aarch64 ;;
    *) echo "Für $(uname -m) gibt es kein fertiges yt-dlp." >&2; exit 1 ;;
esac

# Im Zielordner, damit das Umbenennen am Ende in einem Schritt geht.
work=$(mktemp -d "$target/.yt-dlp.XXXXXX")
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 3 -o "$work/SHA2-256SUMS" "$base/SHA2-256SUMS"
sum=$(awk -v name="$name" '$2 == name { print $1 }' "$work/SHA2-256SUMS")
[ -n "$sum" ] || { echo "Keine Prüfsumme für $name gefunden." >&2; exit 1; }

if [ -f "$target/yt-dlp" ] && echo "$sum  $target/yt-dlp" | sha256sum -c --status; then
    echo "yt-dlp ist aktuell."
    exit 0
fi
curl -fsSL --retry 3 -o "$work/$name" "$base/$name"
echo "$sum  $work/$name" | sha256sum -c --quiet
chmod 755 "$work/$name"
mv -f "$work/$name" "$target/yt-dlp"
echo "yt-dlp ist jetzt auf dem neuesten Stand."
