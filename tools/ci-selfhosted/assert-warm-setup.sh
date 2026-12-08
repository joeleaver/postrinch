#!/usr/bin/env bash
# The shadow workflow's first step on the self-hosted runner: fails the job
# unless cargo really builds with the machine's warm setup, which is the
# point of the runner. It builds a two-line crate verbosely and checks that
#   - nothing in the environment overrides ~/.cargo/config.toml
#     (RUSTC_WRAPPER, RUSTFLAGS, the target or build dir, incremental);
#   - rustc ran behind the configured wrapper (rustc-threads, which runs kache)
#     and kache recorded the compile;
#   - the binary was linked by mold;
#   - the build dir is the one under the shared build dir root that
#     ~/.cargo/config.toml's build-dir names (build-dir.sh reads it from cargo).
# Before that, it empties this checkout's build dir if the dir was built for
# a checkout at another path (see below).
set -euo pipefail
fail() { echo "warm setup check: $*" >&2; exit 1; }
# shellcheck source-path=SCRIPTDIR source=build-dir.sh
. "$(dirname "$0")/build-dir.sh"

for v in RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER RUSTFLAGS CARGO_ENCODED_RUSTFLAGS \
         CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR CARGO_BUILD_BUILD_DIR CARGO_INCREMENTAL \
         CARGO_BUILD_RUSTC_WRAPPER CARGO_BUILD_RUSTFLAGS; do
    [ -z "${!v:-}" ] || fail "$v is set ('${!v}'), overriding ~/.cargo/config.toml"
done
KACHE="${CI_KACHE:?set in the runner .env by install.sh}"
[ -x "$KACHE" ] || fail "kache is not installed at $KACHE"
command -v cargo >/dev/null || fail "cargo is not on PATH ($PATH; the runner sets it from its .path, written by install.sh)"
command -v mold >/dev/null || fail "mold is not on PATH"
root=$(cargo_build_root) || fail "could not read the build dir root from cargo (see above)"

# The checkout's build dir must have been built at this checkout's path.
# Cargo doesn't rebuild when only the path changes, yet `env!` bakes
# CARGO_MANIFEST_DIR into every test binary, so a build dir moved from
# another path runs tests that read their fixtures from the old one: on
# 2026-12-04 runner 1, whose build dir came from phase 1's runner at
# ~/actions-runner/postrinch, failed every test that reads a fixture with
# NotFound. The stamp names the path the dir was built for; a dir without
# it, or with another, is emptied once and rebuilt (kache keeps that cheap).
# The path follows ~/.cargo/config.toml's build-dir template, and cargo must
# agree that it is this checkout's build dir.
checkout="${GITHUB_WORKSPACE:?}"
own="$root$checkout/target"
reported=$(cargo_build_dir "$checkout") || fail "could not read the checkout's build dir from cargo"
[ "$reported" = "$own" ] || fail "cargo builds $checkout in $reported, not $own"
stamp="$own/.built-for-checkout"
if [ -d "$own" ] && [ "$(cat -- "$stamp" 2>/dev/null)" != "$checkout" ]; then
    echo "build dir $own was not built for $checkout (stamp: '$(cat -- "$stamp" 2>/dev/null)'); emptying it"
    rm -rf -- "$own"
fi
mkdir -p -- "$own"
printf '%s\n' "$checkout" >"$stamp"

dir="${RUNNER_TEMP:?}/warm-check"
mkdir -p "$dir/src"
printf '[package]\nname = "warm-check"\nversion = "0.0.0"\nedition = "2021"\n[workspace]\n' >"$dir/Cargo.toml"
# Written fresh each time: the new mtime makes cargo compile it again, so
# there is always a compile to check.
echo 'fn main() { println!("{}", std::env::args().count()); }' >"$dir/src/main.rs"
start=$(date +%s)
log=$(cd "$dir" && CARGO_TERM_COLOR=never cargo build -v 2>&1) || { echo "$log"; fail "cargo build failed"; }
echo "$log" | grep -E 'Running `' | head -2

echo "$log" | grep -qE 'Running `[^ ]*/rustc-threads ' || fail "rustc did not run behind rustc-threads (the kache wrapper)"
echo "$log" | grep -q -- '-fuse-ld=mold' || fail "the mold link flag is missing"
readelf -p .comment "$dir/target/debug/warm-check" | grep -q mold || fail "the binary was not linked by mold"
build="$root$dir/target"
[ -d "$build/debug" ] || fail "the build dir is not $build"
events=$("$KACHE" stats --json --full --since "$(( $(date +%s) - start + 30 ))s" --root "$root$dir" \
    | jq '(.report // .).summary | (.local_hits // 0) + (.misses // 0)') \
    || fail "could not read kache's records for the check crate"
[ "${events:-0}" -gt 0 ] || fail "kache recorded no compile for the check crate"

echo "warm setup: wrapper rustc-threads -> kache ($events compile(s) recorded), linker mold, build dir $build"
