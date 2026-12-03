#!/bin/sh
# What a user gets from `cargo install maccleanup`, with and without the
# desktop app, checked before anything is published. Extra arguments go to
# `cargo package` (--allow-dirty while working). RUSTUP_TOOLCHAIN picks the
# compiler; CI uses the oldest one Cargo.toml allows.
#   RUSTUP_TOOLCHAIN=1.95 scripts/check-crate.sh
set -eu
cd "$(dirname "$0")/.."

fail() {
  echo "check-crate: $*" >&2
  exit 1
}

echo "== a default build compiles no Tauri crate"
tree=$(cargo tree --locked -e normal,build --prefix none --format '{p}')
if printf '%s\n' "$tree" | grep -E '^(tauri[a-z-]*|wry|tao) v'; then
  fail "the default features pull in the crates above"
fi

echo "== the crate holds every file the desktop app is built from"
list=$(cargo package --locked --list "$@")
for f in build.rs tauri.conf.json LICENSE README.md \
  $(find gui-web/dist gen/schemas capabilities icons -type f ! -name .DS_Store); do
  printf '%s\n' "$list" | grep -qxF "$f" || fail "$f is not in the crate"
done

echo "== the unpacked crate installs both programs"
cargo package --locked --no-verify "$@"
version=$(cargo pkgid | sed 's/.*[#@]//')
crate="${CARGO_TARGET_DIR:-target}/package/maccleanup-$version.crate"
[ -f "$crate" ] || fail "$crate was not made"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tar -xzf "$crate" -C "$tmp"
# As a user's first install: no lock file, nothing already built.
rm "$tmp/maccleanup-$version/Cargo.lock"
CARGO_TARGET_DIR="$tmp/target" cargo install \
  --path "$tmp/maccleanup-$version" --features gui --root "$tmp/root"
for program in maccleanup maccleanup-gui; do
  [ -x "$tmp/root/bin/$program" ] || fail "$program was not installed"
  "$tmp/root/bin/$program" --version
done
echo "CRATE OK"
