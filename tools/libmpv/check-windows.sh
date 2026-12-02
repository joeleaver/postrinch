#!/usr/bin/env bash
# Checks what the library asks of Windows and what it shows to the app.
# Needs LLVM's llvm-readobj (any version: the build's, or a system's).
# Usage: check-windows.sh libmpv-2.dll
set -euo pipefail
export LC_ALL=C
lib="$1"
fail() { echo "check: $*" >&2; exit 1; }

readobj="$(command -v llvm-readobj \
  || find /usr/lib -maxdepth 3 -path '/usr/lib/llvm-*/bin/llvm-readobj' | sort -V | tail -1)"
[[ -x "$readobj" ]] || fail "no llvm-readobj"

headers="$("$readobj" --file-headers "$lib")"
grep -q 'IMAGE_FILE_MACHINE_AMD64' <<< "$headers" || fail "not x86_64"
grep -q 'IMAGE_FILE_DLL ' <<< "$headers" || fail "not a DLL"
# ASLR (with 64-bit addresses), DEP and Control Flow Guard.
for flag in DYNAMIC_BASE HIGH_ENTROPY_VA NX_COMPAT GUARD_CF; do
  grep -q "IMAGE_DLL_CHARACTERISTICS_$flag " <<< "$headers" || fail "no $flag"
done

# Only Windows' own libraries: the C runtime is the UCRT that Windows 10 has,
# and nothing of the compiler's runtime (libgcc, libc++, winpthread) is a DLL.
imports="$("$readobj" --coff-imports "$lib")"
needed="$(sed -n 's/^ *Name: \(.*\.dll\)$/\1/Ip' <<< "$imports" | sort -fu)"
echo "needs: $(tr '\n' ' ' <<< "$needed")"
while read -r dll; do
  case "${dll,,}" in
    kernel32.dll | user32.dll | gdi32.dll | advapi32.dll | ole32.dll | shell32.dll | \
      shlwapi.dll | avrt.dll | bcrypt.dll | ntdll.dll | api-ms-win-crt-*-l1-1-0.dll | \
      api-ms-win-core-path-l1-1-0.dll) ;;
    *) fail "needs $dll" ;;
  esac
done <<< "$needed"

exports="$("$readobj" --coff-exports "$lib" | sed -n 's/^ *Name: //p' | sort -u)"
echo "exports: $(wc -l <<< "$exports") symbols"
others="$(grep -v '^mpv_' <<< "$exports" || true)"
[[ -z "$others" ]] || fail "exports $(tr '\n' ' ' <<< "$others" | cut -c1-400)"

# mpv's configuration is in the file; ffmpeg's is checked when it is compiled
# (compile.sh), as nothing keeps it in the library.
text="$(strings -n 8 "$lib")"
grep -q -- '-Dgpl=false' <<< "$text" || fail "mpv was not built with -Dgpl=false"
grep -q 'wasapi' <<< "$text" || fail "no WASAPI"
echo "check: ok"
