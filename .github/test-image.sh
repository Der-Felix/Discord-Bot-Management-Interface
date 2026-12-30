#!/bin/bash
# Trockenlauf ohne Registry oder Docker. image.sh ist ein POSIX-Shellskript.
set -eu
cd "$(dirname "$0")"
function skopeo() { :; }
function docker() { echo "$*"; }
export -f skopeo docker
check_tags() {
    local version=$1 expected=$2 output
    output=$(bash image.sh example/bmi "$version" 2>&1)
    grep -Fx "buildx imagetools create $expected example/bmi:$version-amd64 example/bmi:$version-arm64" <<< "$output"
    grep -F "buildx imagetools inspect example/bmi:$version " <<< "$output"
}
check_tags 1.0.0-rc.1 "--tag example/bmi:1.0.0-rc.1"
check_tags 1.0.0 "--tag example/bmi:1.0.0 --tag example/bmi:1.0 --tag example/bmi:1 --tag example/bmi:latest"
if bash image.sh example/bmi 1.0.0-rc.0 2>/dev/null; then exit 1; fi
