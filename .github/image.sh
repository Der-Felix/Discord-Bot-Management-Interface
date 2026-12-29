#!/bin/sh
# Stellt das Docker-Image bereit. Erwartet beide Fassungen als image:amd64 und image:arm64.
# Aufruf: image.sh NAME VERSION, z. B. image.sh ghcr.io/besitzer/projekt 1.2.3
# Die letzte Zeile der Ausgabe ist die Prüfsumme des Images.
set -eu

image=${1:?Name fehlt}
version=${2:?Version fehlt}
echo "$version" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$' || { echo "$version ist keine Version." >&2; exit 1; }

for arch in amd64 arm64; do
    docker tag "image:$arch" "$image:$version-$arch"
    docker push --quiet "$image:$version-$arch" >&2
done
# latest ist immer die neueste Version, 1.2 und 1 bleiben in ihrer Reihe.
docker buildx imagetools create \
    --tag "$image:$version" --tag "$image:${version%.*}" --tag "$image:${version%%.*}" --tag "$image:latest" \
    "$image:$version-amd64" "$image:$version-arm64" >&2
docker buildx imagetools inspect "$image:latest" --format '{{.Manifest.Digest}}'
