#!/bin/sh
# Build and pack the release files of one target: the terminal-only program
# (tar.gz, default features) and the same program with the window (`--gui`,
# built with `--features gui`; zip), each with a .sha256.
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
  dir=$1
  shift
  for bin in "$@"; do cp "$built/$bin" "$out/$dir/"; done
  cp LICENSE README.md THIRD_PARTY_NOTICES.md "$out/$dir/"
}

sum() {
  (cd "$out" && shasum -a 256 "$1" >|"$1.sha256")
}

cargo build --release --locked --target "$target"
name="maccleanup-$tag-$target"
stage "$name" maccleanup
tar -C "$out" -czf "$out/$name.tar.gz" "$name"
sum "$name.tar.gz"

# Built after the packing above: the same binary name, now with the window.
cargo build --release --locked --target "$target" --features gui
name="maccleanup-gui-$tag-$target"
# `maccleanup-gui` is the old name: it runs the `maccleanup` beside it with --gui
stage "$name" maccleanup maccleanup-gui
rm -f "$out/$name.zip" # zip would add to an old archive
(cd "$out" && zip -qrX "$name.zip" "$name" -x '*.DS_Store')
sum "$name.zip"

ls -l "$out"/*"$tag-$target".*
