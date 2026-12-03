#!/bin/sh
# Build and pack the release files of one target: the terminal app (tar.gz,
# default features) and the desktop app (zip), each with a .sha256.
#   scripts/package.sh x86_64-apple-darwin v0.11.0 [OUTPUT_DIR]
set -eu

usage() {
  echo "usage: $0 aarch64-apple-darwin|x86_64-apple-darwin vX.Y.Z [OUTPUT_DIR]" >&2
  exit 2
}

[ $# -ge 2 ] && [ $# -le 3 ] || usage
target=$1
tag=$2
case $target in
aarch64-apple-darwin | x86_64-apple-darwin) ;;
*) usage ;;
esac
case $tag in
*/* | *' '*) usage ;;
v[0-9]*) ;;
*) usage ;;
esac

# A relative OUTPUT_DIR means relative to where the caller is.
mkdir -p "${3:-dist}"
out=$(cd "${3:-dist}" && pwd)
cd "$(dirname "$0")/.."
built="${CARGO_TARGET_DIR:-target}/$target/release"

# The staging folder is ours: emptied, so nothing from an earlier run is packed.
stage() {
  rm -rf "${out:?}/$1"
  mkdir "$out/$1"
  cp "$built/$2" LICENSE README.md "$out/$1/"
}

sum() {
  (cd "$out" && shasum -a 256 "$1" >|"$1.sha256")
}

cargo build --release --locked --target "$target"
name="maccleanup-$tag-$target"
stage "$name" maccleanup
tar -C "$out" -czf "$out/$name.tar.gz" "$name"
sum "$name.tar.gz"

# Built on its own, so the terminal binary above stays free of the GUI.
cargo build --release --locked --target "$target" --features gui --bin maccleanup-gui
name="maccleanup-gui-$tag-$target"
stage "$name" maccleanup-gui
cp -R gui-web/dist/licenses "$out/$name/licenses"
rm -f "$out/$name.zip" # zip would add to an old archive
(cd "$out" && zip -qrX "$name.zip" "$name" -x '*.DS_Store')
sum "$name.zip"

ls -l "$out"/*"$tag-$target".*
