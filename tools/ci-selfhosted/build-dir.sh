# shellcheck shell=bash
# Sourced, not run: the one place the runner tools learn where cargo puts
# build dirs. install.sh copies it next to the hooks and the logger in the
# trial's bin folder, and they source it from their own folder.
#
# The machine's ~/.cargo/config.toml (the runners use it too: their units set
# CARGO_HOME to Joe's ~/.cargo) sets
#   build-dir = "<root>{workspace-root}/target"
# so every workspace's build dir sits under one root, at the workspace's own
# path. Nothing here writes that root down: it is read from cargo itself, so
# when the data disk moves (on 2026-12-07 /mnt/data2 became /mnt/data) only
# the cargo config changes. A build-dir of any other shape fails loudly.

# The cargo the runners use: CARGO_HOME's, not ~/.local/bin's wrapper.
build_dir_cargo() {
    local c="${CARGO_HOME:-$HOME/.cargo}/bin/cargo"
    if [ -x "$c" ]; then printf '%s\n' "$c"; else command -v cargo; fi
}

# cargo_build_dir WORKSPACE: the build dir cargo uses for the workspace at
# WORKSPACE (a directory with a Cargo.toml), as `cargo metadata` reports it.
cargo_build_dir() {
    local cargo
    cargo=$(build_dir_cargo) || { echo "build-dir: cargo not found" >&2; return 1; }
    (cd -- "$1" && "$cargo" metadata --format-version 1 --no-deps --offline) \
        | jq -er '.build_directory // empty' \
        || { echo "build-dir: cargo metadata gave no build_directory for $1" >&2; return 1; }
}

# cargo_build_root: prints <root>, read from cargo with a throwaway crate.
# Fails unless build-dir has the "<root>{workspace-root}/target" shape.
cargo_build_root() {
    local tmp ws bd root
    tmp=$(mktemp -d) || return 1
    mkdir -p "$tmp/src"
    printf '[package]\nname = "build-dir-probe"\nversion = "0.0.0"\nedition = "2021"\n[workspace]\n' >"$tmp/Cargo.toml"
    : >"$tmp/src/lib.rs"
    ws=$(cd -- "$tmp" && pwd -P)
    bd=$(cargo_build_dir "$ws")
    rm -rf -- "$tmp"
    [ -n "$bd" ] || return 1
    case "$bd" in
        ?*"$ws/target") root="${bd%"$ws/target"}"; root="${root%/}" ;;
        *) echo "build-dir: cargo's build dir for $ws is $bd, not <root>$ws/target;" \
                "the cargo config's build-dir must be \"<root>{workspace-root}/target\"" >&2
           return 1 ;;
    esac
    [ -n "$root" ] && [ -d "$root" ] || { echo "build-dir: the build dir root $root does not exist" >&2; return 1; }
    printf '%s\n' "$root"
}
