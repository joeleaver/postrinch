#!/usr/bin/env bash
# Checks what the library asks of the system and what it shows to the app.
# Usage: check-linux.sh libmpv.so.2
set -euo pipefail
export LC_ALL=C
lib="$1"
fail() { echo "check: $*" >&2; exit 1; }

# Only glibc. libpulse is opened by name when sound is first played.
needed="$(readelf -dW "$lib" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | sort | tr '\n' ' ')"
echo "needs: $needed"
for n in $needed; do
  case "$n" in
    libc.so.6 | libm.so.6 | ld-linux-x86-64.so.2) ;;
    *) fail "needs $n" ;;
  esac
done

newest="$(readelf --dyn-syms -W "$lib" | grep -oE 'GLIBC_[0-9.]+' | sort -uV | tail -1)"
echo "newest glibc symbol: $newest"
[[ "$(printf '%s\n' GLIBC_2.39 "$newest" | sort -V | tail -1)" == GLIBC_2.39 ]] \
  || fail "needs $newest, newer than 2.39"

exports="$(nm -D --defined-only "$lib" | awk '{ print $3 }' | sed 's/@.*//' | sort -u)"
echo "exports: $(wc -l <<< "$exports") symbols"
others="$(grep -v '^mpv_' <<< "$exports" || true)"
[[ -z "$others" ]] || fail "exports $(tr '\n' ' ' <<< "$others" | cut -c1-400)"

# glibc 2.41 and later refuse to dlopen a library with an executable stack.
stack="$(readelf -lW "$lib" | awk '$1 == "GNU_STACK" { print $7 }')"
[[ "$stack" == RW ]] || fail "the stack is '$stack'"
if readelf -dW "$lib" | grep -qE 'TEXTREL|RPATH|RUNPATH'; then
  fail "has text relocations or a search path"
fi
[[ "$(readelf -dW "$lib" | sed -n 's/.*(SONAME).*\[\(.*\)\]/\1/p')" == libmpv.so.2 ]] || fail "wrong soname"

# mpv's configuration is in the file; ffmpeg's is checked when it is compiled
# (compile.sh), as nothing keeps it in the library.
text="$(strings -n 8 "$lib")"
grep -q -- '-Dgpl=false' <<< "$text" || fail "mpv was not built with -Dgpl=false"
echo "check: ok"
