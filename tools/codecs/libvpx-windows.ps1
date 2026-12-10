# Builds libvpx as a static library for x86_64 Windows with vcpkg at the
# commit tools/codecs/vcpkg.pin names (triplet x64-windows-static-md: the
# library static, the C runtime the DLL one, as Rust links it), stages it
# in -Out, and prints the environment that makes libvpx-native-sys link it
# statically, for $env:GITHUB_ENV: the program then needs no libvpx on the
# machine that runs it (docs/calls-codecs.md).
#
# Usage: tools/codecs/libvpx-windows.ps1 -Out <dir> >> $env:GITHUB_ENV
#
# A staged -Out (from a cache) is used as it is. vcpkg fetches nasm and
# MSYS2's make and perl for the build itself; the MSVC toolchain must be
# installed.
param([Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = "Stop"
$here = $PSScriptRoot

# libvpx-native-sys links `static=vpx`, which MSVC finds as vpx.lib.
$lib = Join-Path $Out "lib\vpx.lib"
$include = Join-Path $Out "include"
$versionFile = Join-Path $Out "VERSION"
if (-not (Test-Path $lib)) {
    $pin = (Get-Content (Join-Path $here "vcpkg.pin") | Where-Object { $_ -match '^[0-9a-f]{40}$' } | Select-Object -First 1)
    if (-not $pin) { throw "tools/codecs/vcpkg.pin names no commit" }
    $work = Join-Path ([IO.Path]::GetTempPath()) "postrinch-vcpkg-$pin"
    if (-not (Test-Path (Join-Path $work "bootstrap-vcpkg.bat"))) {
        New-Item -ItemType Directory -Force -Path $work | Out-Null
        git -C $work init -q
        git -C $work fetch -q --depth 1 https://github.com/microsoft/vcpkg.git $pin
        if ($LASTEXITCODE -ne 0) { throw "could not fetch vcpkg $pin" }
        git -C $work -c advice.detachedHead=false checkout -q FETCH_HEAD
        if ($LASTEXITCODE -ne 0) { throw "could not check out vcpkg $pin" }
    }
    $vcpkg = Join-Path $work "vcpkg.exe"
    if (-not (Test-Path $vcpkg)) {
        & (Join-Path $work "bootstrap-vcpkg.bat") -disableMetrics | Write-Host
        if ($LASTEXITCODE -ne 0) { throw "vcpkg's bootstrap failed" }
    }
    $triplet = "x64-windows-static-md"
    & $vcpkg install "libvpx:$triplet" --classic --disable-metrics | Write-Host
    if ($LASTEXITCODE -ne 0) { throw "vcpkg could not build libvpx" }

    $installed = Join-Path $work "installed\$triplet"
    # The port names it vpx.lib; fall back to libvpx's own vpxmd.lib.
    $built = @("vpx.lib", "vpxmd.lib") | ForEach-Object { Join-Path $installed "lib\$_" } | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $built) { throw "vcpkg built no vpx.lib in $installed\lib" }
    # `vcpkg list` prints one line per package ("libvpx:<triplet> 1.16.0#1
    # ..."): the version is the first match's, without its port revision.
    $listing = & $vcpkg list libvpx --classic
    if ($LASTEXITCODE -ne 0) { throw "vcpkg could not list libvpx" }
    $listed = $listing | Select-String -Pattern "^libvpx:$([regex]::Escape($triplet))\s+(\S+)" | Select-Object -First 1
    if (-not $listed) { throw "vcpkg lists no libvpx:$triplet in: $($listing -join '; ')" }
    $version = ($listed.Matches[0].Groups[1].Value -split '#')[0]
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "vcpkg lists libvpx:$triplet with no version: $($listed.Line)" }

    New-Item -ItemType Directory -Force -Path (Join-Path $Out "lib"), $include | Out-Null
    Copy-Item $built $lib
    Copy-Item -Recurse -Force (Join-Path $installed "include\vpx") $include
    Set-Content -NoNewline -Path $versionFile -Value $version
}
foreach ($file in $lib, (Join-Path $include "vpx\vpx_encoder.h"), $versionFile) {
    if (-not (Test-Path $file)) { throw "no $file in the staged libvpx" }
}
$Out = (Resolve-Path $Out).Path
$version = Get-Content $versionFile
Write-Host "libvpx-windows.ps1: libvpx $version, static, in $Out"
"VPX_LIB_DIR=$Out\lib"
"VPX_INCLUDE_DIR=$Out\include"
"VPX_VERSION=$version"
"VPX_STATIC=1"
