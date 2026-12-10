# Checks that programs carry their codecs (docs/calls-codecs.md): none of
# them imports a libvpx, OpenH264 or Opus DLL, which are built in (OpenH264
# and Opus from source, libvpx linked statically). Needs LLVM's
# llvm-readobj (the Windows runners carry LLVM).
#
# Every program must import KERNEL32.dll, so a program llvm-readobj read
# nothing of fails rather than passing on an empty list. A program named
# after -calls links calls' media, so it must also carry libvpx's VP8
# encoder and OpenH264 inside it: their own strings, which are in the
# program only when the code is (a libvpx DLL would hold them). The
# shipped programs don't link calls until the window does (PR 4), so until
# then they are checked without it.
#
# Usage: tools/codecs/check-windows.ps1 [-calls] <program> [[-calls] <program>]...
$ErrorActionPreference = "Stop"
$readobj = (Get-Command llvm-readobj -ErrorAction SilentlyContinue).Source
if (-not $readobj) { $readobj = "$env:ProgramFiles\LLVM\bin\llvm-readobj.exe" }
if (-not (Test-Path $readobj)) { throw "no llvm-readobj" }
if ($args.Count -eq 0) { throw "usage: check-windows.ps1 [-calls] <program>..." }

# Text the codecs' own code uses: libvpx's VP8 encoder's name, and what
# OpenH264's encoder and decoder log as they start. Each is in the program
# only when that code is linked. Never a string the code doesn't use, such
# as OpenH264's "OpenH264 version:" constant: a compiler keeps or drops
# unused data as it likes (GCC keeps it in a debug build, MSVC doesn't).
$carried = @(
    "WebM Project VP8 Encoder",
    "CWelsH264SVCEncoder::InitEncoder(), openh264 codec version",
    "CWelsDecoder::init_decoder(), openh264 codec version"
)

$bad = @()
$calls = $false
foreach ($arg in $args) {
    if ($arg -eq "-calls") { $calls = $true; continue }
    $program = $arg
    $imports = & $readobj --coff-imports $program
    if ($LASTEXITCODE -ne 0) { throw "llvm-readobj could not read $program" }
    $dlls = @($imports | Select-String -Pattern '^\s*Name: (.+\.dll)$' | ForEach-Object { $_.Matches[0].Groups[1].Value } | Sort-Object -Unique)
    Write-Host "$(Split-Path -Leaf $program) imports: $($dlls -join ' ')"
    if (-not ($dlls | Where-Object { $_ -ieq "KERNEL32.dll" })) {
        $bad += "$program imports no KERNEL32.dll: not a program this can check"
    }
    $bad += $dlls | Where-Object { $_ -match '^(lib)?(vpx|openh264|opus)' } | ForEach-Object { "$program imports $_" }
    if ($calls) {
        # Latin-1 maps each byte to one character, so the strings are found
        # wherever they sit in the file.
        $text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes((Resolve-Path $program).Path))
        foreach ($name in $carried) {
            if ($text.Contains($name)) {
                Write-Host "$(Split-Path -Leaf $program) carries `"$name`""
            } else {
                $bad += "$program does not carry `"$name`": that codec is not built in"
            }
        }
        $text = $null
    }
    $calls = $false
}
if ($calls) { $bad += "-calls names no program" }
if ($bad.Count -gt 0) { throw "codecs must be built in: $($bad -join '; ')" }
