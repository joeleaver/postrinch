# Checks that programs carry their codecs (docs/calls-codecs.md): none of
# them imports a libvpx, OpenH264 or Opus DLL, which are built in (OpenH264
# and Opus from source, libvpx linked statically). Needs LLVM's
# llvm-readobj (the Windows runners carry LLVM).
#
# Usage: tools/codecs/check-windows.ps1 <program>...
$ErrorActionPreference = "Stop"
$readobj = (Get-Command llvm-readobj -ErrorAction SilentlyContinue).Source
if (-not $readobj) { $readobj = "$env:ProgramFiles\LLVM\bin\llvm-readobj.exe" }
if (-not (Test-Path $readobj)) { throw "no llvm-readobj" }
$bad = @()
foreach ($program in $args) {
    $imports = & $readobj --coff-imports $program
    if ($LASTEXITCODE -ne 0) { throw "llvm-readobj could not read $program" }
    $dlls = @($imports | Select-String -Pattern '^\s*Name: (.+\.dll)$' | ForEach-Object { $_.Matches[0].Groups[1].Value } | Sort-Object -Unique)
    Write-Host "$(Split-Path -Leaf $program) imports: $($dlls -join ' ')"
    $bad += $dlls | Where-Object { $_ -match '^(lib)?(vpx|openh264|opus)' } | ForEach-Object { "$program imports $_" }
}
if ($bad.Count -gt 0) { throw "codecs must be built in: $($bad -join '; ')" }
