#!/bin/sh
# Stellt das Docker-Image bereit. Erwartet image-amd64.tar.gz und image-arm64.tar.gz im Ordner.
# Aufruf: image.sh NAME VERSION, z. B. image.sh ghcr.io/besitzer/projekt 1.2.3
# Die Dateien gehen direkt zum Ziel, ohne den Umweg über den Speicher von Docker.
# Die letzte Zeile der Ausgabe ist die Prüfsumme des Images.
set -eu

image=${1:?Name fehlt}
version=${2:?Version fehlt}
echo "$version" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+(-rc\.[1-9][0-9]*)?$' || { echo "$version ist keine Version." >&2; exit 1; }

for arch in amd64 arm64; do
    skopeo copy --insecure-policy --quiet --retry-times 3 \
        "docker-archive:image-$arch.tar.gz" "docker://$image:$version-$arch" >&2
done
# Eine Vorabversion bekommt ausschließlich ihren vollständigen Namen.
set -- --tag "$image:$version"
case "$version" in
    *-rc.*) ;;
    *) set -- "$@" --tag "$image:${version%.*}" --tag "$image:${version%%.*}" --tag "$image:latest" ;;
esac
docker buildx imagetools create "$@" "$image:$version-amd64" "$image:$version-arm64" >&2
docker buildx imagetools inspect "$image:$version" --format '{{.Manifest.Digest}}'
