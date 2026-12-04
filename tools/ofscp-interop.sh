#!/usr/bin/env bash
# Runs the OFSCP interop test (crates/postrinch-ofscp/tests/interop/)
# against real providers, at the revs tools/ofscp-interop.pin names
# (docs/ofscp.md, "Tests"):
#
# - Forumall, two instances on loopback: the one-provider test against the
#   first, and the federation test across both. Run from source on Bun,
#   which is downloaded once and checked against the pinned SHA-256.
# - re-ofscp, on its rhypedb: the one-provider test, registering with an
#   account invite made for the run (tools/re-ofscp-invite.py). Built from
#   source with its own toolchain.
#
# Sources, Bun and the built binaries are kept in
# ~/.cache/postrinch/ofscp-interop (CI caches it, keyed on the pin). Each
# run starts the providers on fresh data and stops them when done. CI runs
# this script.
#
# A provider forgets the nonces it has seen when it restarts, so for its
# first 300 s it refuses requests signed before then (§4.5 "Restarts").
# re-ofscp keeps its nonces in rhypedb and has no such wait on fresh data;
# Forumall's are in memory, so its tests wait out the 300 s. The providers
# start first, so the builds after them use most of that time.
#
# Needs git, curl, unzip, python3 and rustup.
#
# Usage: tools/ofscp-interop.sh [forumall|re-ofscp ...]   (default: both)
#   CARGO=cargo-alt tools/ofscp-interop.sh   (build Postrinch in the second dir)
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=ofscp-interop.pin
. "$repo_root/tools/ofscp-interop.pin"
cache="${XDG_CACHE_HOME:-$HOME/.cache}/postrinch/ofscp-interop"
cargo="${CARGO:-cargo}"

providers=("$@")
[ ${#providers[@]} -gt 0 ] || providers=(forumall re-ofscp)
for p in "${providers[@]}"; do
  case "$p" in
    forumall | re-ofscp) ;;
    *) echo "unknown provider $p: forumall or re-ofscp" >&2; exit 2 ;;
  esac
done
wants() {
  local p
  for p in "${providers[@]}"; do [ "$p" = "$1" ] && return 0; done
  return 1
}

# Ports: each provider's DOMAIN is where the test's TLS proxy listens, and
# the provider serves plain HTTP on the next port.
forumall_a=8443 forumall_b=8445 re_ofscp=8447
rhypedb_http=8449 rhypedb_tcp=8450

work="$(mktemp -d)"
pids=()
stop() {
  local status=$?
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
  wait 2>/dev/null || true
  if [ "$status" -ne 0 ]; then
    for log in "$work"/*.log; do
      [ -f "$log" ] || continue
      echo "--- the end of $(basename "$log")" >&2
      tail -n 40 "$log" >&2
    done
  fi
  rm -rf "$work"
}
trap stop EXIT

# `git checkout` of `rev` from `repo` into `dir`, once.
fetch() {
  local repo="$1" rev="$2" dir="$3"
  if [ "$(git -C "$dir" rev-parse HEAD 2>/dev/null)" != "$rev" ]; then
    rm -rf "$dir"
    git init -q "$dir"
    git -C "$dir" fetch -q --depth 1 "$repo" "$rev"
    git -C "$dir" checkout -q --detach FETCH_HEAD
  fi
}

# Wait until `url` answers, while `pid` lives.
await() {
  local url="$1" pid="$2" name="$3"
  for _ in $(seq 120); do
    if curl --silent --fail --max-time 5 --output /dev/null "$url"; then return 0; fi
    if ! kill -0 "$pid" 2>/dev/null; then
      echo "$name exited before it answered" >&2
      return 1
    fi
    sleep 0.5
  done
  echo "$name did not answer $url in 60 s" >&2
  return 1
}

# Run the interop test binary with `args`, and check that `count` tests
# passed: a filter that matches nothing passes with none run.
interop() {
  local count="$1"
  shift
  local log="$work/test-$RANDOM.out"
  (cd "$repo_root" && "$cargo" test -p postrinch-ofscp --test interop -- --ignored "$@") \
    | tee "$log"
  if ! grep -Eq "^test result: ok\. $count passed" "$log"; then
    echo "expected $count interop tests to pass: check the filter in $0" >&2
    return 1
  fi
}

# --- Forumall ---------------------------------------------------------------

bun_install() {
  bun="$cache/bun-$bun_version/bun"
  if [ ! -x "$bun" ]; then
    local zip="$work/bun.zip"
    echo "Downloading Bun $bun_version from GitHub" >&2
    curl --proto =https --proto-redir =https --fail --silent --show-error --location \
      --retry 5 --output "$zip" \
      "https://github.com/oven-sh/bun/releases/download/bun-v$bun_version/bun-linux-x64.zip"
    if ! echo "$bun_linux_x64_sha256  $zip" | sha256sum --check --status; then
      echo "the downloaded Bun does not have the SHA-256 pinned in tools/ofscp-interop.pin" >&2
      exit 1
    fi
    unzip -q -o "$zip" -d "$work/bun"
    mkdir -p "$(dirname "$bun")"
    mv "$work/bun/bun-linux-x64/bun" "$bun"
  fi
}

forumall_start() {
  local name="$1" port="$2"
  mkdir -p "$work/$name"
  # The production entry point. Rate limits are off: every request comes
  # from 127.0.0.1. FEDERATION_INSECURE_LOCALHOST lets the two fetch each
  # other's keys in plain HTTP over loopback (the proxy passes it on).
  (cd "$forumall" && exec env PORT="$((port + 1))" DOMAIN="localhost:$port" \
    DATA_DIR="$work/$name" SERVE_STATIC=false RATE_LIMIT_ENABLED=false \
    FEDERATION_INSECURE_LOCALHOST=true \
    "$bun" run packages/server/src/index.ts) >"$work/$name.log" 2>&1 &
  pids+=($!)
  await "http://127.0.0.1:$((port + 1))/.well-known/ofscp-provider" $! "$name"
}

if wants forumall; then
  bun_install
  forumall="$cache/forumall-$forumall_rev"
  fetch "$forumall_repo" "$forumall_rev" "$forumall"
  if [ "$(cat "$forumall/.tool-versions")" != "bun $bun_version" ]; then
    echo "Forumall at $forumall_rev wants $(cat "$forumall/.tool-versions"): update tools/ofscp-interop.pin" >&2
    exit 1
  fi
  if [ ! -f "$forumall/node_modules/.installed" ]; then
    (cd "$forumall" && "$bun" install --frozen-lockfile --production)
    touch "$forumall/node_modules/.installed"
  fi
  forumall_start forumall-a "$forumall_a"
  forumall_start forumall-b "$forumall_b"
  forumall_warm=$(($(date +%s) + 301))
fi

# --- re-ofscp ---------------------------------------------------------------

if wants re-ofscp; then
  re_src="$cache/re-ofscp-$re_ofscp_rev"
  fetch "$re_ofscp_repo" "$re_ofscp_rev" "$re_src/src"
  toolchain="$(sed -n 's/^channel = "\(.*\)"/\1/p' "$re_src/src/rust-toolchain.toml")"
  re_bin="$re_src/bin/re-ofscp"
  if [ ! -x "$re_bin" ]; then
    rustup toolchain install "$toolchain" --profile minimal >&2
    (cd "$re_src/src" && cargo "+$toolchain" install --locked --path crates/re-ofscp-server \
      --root "$re_src" --target-dir "$work/re-ofscp-target")
    rm -rf "$work/re-ofscp-target"
  fi
  rhypedb_bin="$(cd "$re_src/src" && RUSTUP_TOOLCHAIN="$toolchain" \
    RHYPEDB_ROOT="$re_src/rhypedb" scripts/install-rhypedb.sh)"

  mkdir -p "$work/re-ofscp"
  # re-ofscp needn't wait for rhypedb here: it keeps retrying the connection
  # in the background until rhypedb answers, and await() below waits for it.
  "$rhypedb_bin" --schema "$re_src/src/schema.rhype" --data-dir "$work/re-ofscp/rhypedb" \
    --listen "127.0.0.1:$rhypedb_http" --tcp-listen "127.0.0.1:$rhypedb_tcp" \
    >"$work/rhypedb.log" 2>&1 &
  pids+=($!)
  # Throwaway secrets for a provider on loopback, made for this run.
  setup_token="$(python3 -I -c 'import secrets; print(secrets.token_urlsafe(32))')"
  env DOMAIN="localhost:$re_ofscp" BIND="127.0.0.1:$((re_ofscp + 1))" \
    RHYPEDB_ADDR="127.0.0.1:$rhypedb_tcp" \
    PROVIDER_SIGNING_KEY="$(python3 -I -c 'import base64, os; print(base64.b64encode(os.urandom(32)).decode())')" \
    ADMIN_SECRET_KEY="$(python3 -I -c 'import base64, os; print(base64.b64encode(os.urandom(32)).decode())')" \
    ADMIN_SETUP_TOKEN="$setup_token" ADMIN_LOOPBACK_HTTP=true \
    "$re_bin" >"$work/re-ofscp.log" 2>&1 &
  pids+=($!)
  await "http://127.0.0.1:$((re_ofscp + 1))/.well-known/ofscp-provider" $! re-ofscp
fi

# --- The tests --------------------------------------------------------------

# Built now, while Forumall warms up.
(cd "$repo_root" && "$cargo" test -p postrinch-ofscp --test interop --no-run)

if wants re-ofscp; then
  invite="$(python3 -I "$repo_root/tools/re-ofscp-invite.py" \
    "127.0.0.1:$((re_ofscp + 1))" "localhost:$re_ofscp" "$setup_token")"
  echo "== re-ofscp" >&2
  OFSCP_INTEROP_DOMAIN="localhost:$re_ofscp" OFSCP_INTEROP_UPSTREAM="127.0.0.1:$((re_ofscp + 1))" \
    OFSCP_INTEROP_INVITE="$invite" \
    interop 1 --exact one_provider::a_real_provider_speaks_with_this_client
fi

if wants forumall; then
  wait_s=$((forumall_warm - $(date +%s)))
  if [ "$wait_s" -gt 0 ]; then
    echo "Waiting ${wait_s}s for Forumall's replay store to warm up (§4.5)" >&2
    sleep "$wait_s"
  fi
  echo "== Forumall, and federation between two" >&2
  OFSCP_INTEROP_DOMAIN="localhost:$forumall_a" OFSCP_INTEROP_UPSTREAM="127.0.0.1:$((forumall_a + 1))" \
    OFSCP_INTEROP_PEER_DOMAIN="localhost:$forumall_b" OFSCP_INTEROP_PEER_UPSTREAM="127.0.0.1:$((forumall_b + 1))" \
    interop 2
fi
