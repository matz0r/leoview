#!/bin/sh
# Build a native release binary, keeping only the executable after the build.
set -eu
if [ "$#" -ne 0 ]; then
    echo "Usage: $0 (native release build; use cargo directly for other options)" >&2
    exit 2
fi
cd "$(dirname "$0")"
mkdir -p target/release
build_dir=$(mktemp -d "$PWD/target/local-build.XXXXXX")
trap 'rm -rf -- "$build_dir"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
host=$(rustc -vV | sed -n 's/^host: //p')
[ -n "$host" ] || { echo "Cannot determine Rust host target" >&2; exit 1; }
# Explicit paths and host keep user Cargo target overrides out of this build.
# Keep release intermediates inside the directory removed by the trap.
CARGO_BUILD_BUILD_DIR="$build_dir" cargo build --locked --release --bin leoview --target "$host" --target-dir "$build_dir"
suffix=
case "$host" in *-windows-*) suffix=.exe ;; esac
# Rename on the same filesystem also permits replacing a running Linux binary.
mv -f -- "$build_dir/$host/release/leoview$suffix" "target/release/leoview$suffix"
echo "Built target/release/leoview$suffix; temporary build files removed on exit."
