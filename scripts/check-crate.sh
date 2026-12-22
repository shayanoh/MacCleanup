#!/bin/sh
# What a user gets from `cargo install maccleanup`, with and without the
# window (`--features gui`), checked before anything is published. Extra arguments go to
# `cargo package` (--allow-dirty while working). RUSTUP_TOOLCHAIN picks the
# compiler; CI uses the oldest one Cargo.toml allows.
#   RUSTUP_TOOLCHAIN=1.100 scripts/check-crate.sh
# CHECK_CRATE_TARGET=/some/dir keeps the build folder (absolute path).
set -eu
cd "$(dirname "$0")/.."

fail() {
  echo "check-crate: $*" >&2
  exit 1
}

echo "== a default build compiles no window crate"
tree=$(cargo tree --locked -e normal,build --prefix none --format '{p}')
if printf '%s\n' "$tree" | grep -E '^(nsh-platform-macos|objc2-app-kit) v'; then
  fail "the default features pull in the crates above"
fi

echo "== the crate holds the files the window needs"
list=$(cargo package --locked --list "$@")
for f in LICENSE README.md icons/icon.png; do
  printf '%s\n' "$list" | grep -qxF "$f" || fail "$f is not in the crate"
done

echo "== the unpacked crate installs, with and without the window"
cargo package --locked --no-verify "$@"
version=$(cargo pkgid | sed 's/.*[#@]//')
crate="${CARGO_TARGET_DIR:-target}/package/maccleanup-$version.crate"
[ -f "$crate" ] || fail "$crate was not made"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# CI keeps this between runs, so only what changed is compiled again.
target="${CHECK_CRATE_TARGET:-$tmp/target}"
tar -xzf "$crate" -C "$tmp"
# As a user's first install: no lock file, nothing already built.
rm "$tmp/maccleanup-$version/Cargo.lock"
# A .crate dates every file 2006, so a kept build folder would look current and
# nothing of ours would be compiled.
find "$tmp/maccleanup-$version" -type f -exec touch {} +
for features in "" "--features gui"; do
  rm -rf "$tmp/root"
  # shellcheck disable=SC2086
  CARGO_TARGET_DIR="$target" cargo install \
    --path "$tmp/maccleanup-$version" $features --root "$tmp/root"
  [ -x "$tmp/root/bin/maccleanup" ] || fail "maccleanup was not installed ($features)"
  "$tmp/root/bin/maccleanup" --version
  # the old window program's name exists only with the window, and still starts the app
  if [ -n "$features" ]; then
    [ -x "$tmp/root/bin/maccleanup-gui" ] || fail "maccleanup-gui was not installed ($features)"
    "$tmp/root/bin/maccleanup-gui" --version
  elif [ -e "$tmp/root/bin/maccleanup-gui" ]; then
    fail "maccleanup-gui was installed without the gui feature"
  fi
done
echo "CRATE OK"
