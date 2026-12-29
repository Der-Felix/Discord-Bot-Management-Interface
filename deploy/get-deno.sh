#!/bin/sh
# Lädt die neueste Version von Deno in einen Ordner und prüft ihre Prüfsumme. Braucht curl und unzip.
set -eu

target=${1:?Aufruf: get-deno.sh ORDNER}
base=https://github.com/denoland/deno/releases/latest/download

case $(uname -m) in
    x86_64) name=deno-x86_64-unknown-linux-gnu.zip ;;
    aarch64) name=deno-aarch64-unknown-linux-gnu.zip ;;
    *) echo "Für $(uname -m) gibt es kein fertiges Deno." >&2; exit 1 ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
curl -fsSL --retry 3 -O "$base/$name"
curl -fsSL --retry 3 -O "$base/$name.sha256sum"
sha256sum -c --quiet "$name.sha256sum"
unzip -q "$name" deno
install -m 755 deno "$target/deno"
"$target/deno" --version
