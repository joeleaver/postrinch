# Everything the harness can ask of the library, on Windows. Run by CI on
# windows-latest (.github/workflows/libmpv.yml).
# Usage: run-windows.ps1 <build.sh --windows's out folder> <clips folder>
param([Parameter(Mandatory)] [string] $Out, [Parameter(Mandatory)] [string] $Clips)
$ErrorActionPreference = 'Stop'
$failed = $false

# Everything under a folder whose name is not ASCII (Cyrillic, Japanese and an
# accent), as a user's own folder may be. Written by code point, so this file's
# encoding does not matter.
$name = -join ([char[]] (0x0412, 0x0438, 0x0434, 0x0435, 0x043E, 0x20, 0x6620, 0x50CF, 0x20, 0xE9))
$root = Join-Path ([IO.Path]::GetTempPath()) $name
Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path "$root\lib", "$root\clips" | Out-Null
Copy-Item "$Out\libmpv-2.dll", "$Out\harness.exe" "$root\lib"
Copy-Item "$Clips\*" "$root\clips"
$lib = "$root\lib\libmpv-2.dll"
$harness = "$root\lib\harness.exe"
$clip = "$root\clips"

# Arguments reach the harness as UTF-16, whatever the console's code page.
function Check {
  Write-Output "- $args"
  & $harness $lib @args
  if ($LASTEXITCODE -ne 0) {
    Write-Output "  FAILED ($LASTEXITCODE): $args"
    $script:failed = $true
  }
}

Write-Output "$((Get-CimInstance Win32_OperatingSystem).Caption) $([Environment]::OSVersion.Version)"
Write-Output "in $root"
Check load
foreach ($file in 'h264-aac.mp4', 'h264-aac.mov', 'h264-mp3.mkv', 'h264-flac.mkv', 'hevc-aac.mp4',
  'hevc10-ac3.mp4', 'vp8-vorbis.webm', 'vp9-opus.webm', 'av1-opus.webm', 'av1-aac.mp4',
  'mpeg4-mp3.avi', 'mjpeg-pcm.mov', 'prores-alac.mov') {
  Check picture "$clip\$file" 320 180 lr
  Check sound "$clip\$file"
}
# Turned a quarter: blue, the right half, is on top.
Check picture "$clip\rotated.mp4" 180 320 bt
# Subtitles' letters come from Windows' own fonts (DirectWrite).
Check text "$clip\text.mkv"
Check text "$clip\text.mp4"
Check protocols
Check refuse "$clip\text.srt.missing"
# A remote URL is refused although a server on it really serves the clip.
$server = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$server.Start()
$port = $server.LocalEndpoint.Port
$serving = Start-ThreadJob -ArgumentList $server, "$clip\h264-aac.mp4" -ScriptBlock {
  param($server, $file)
  $body = [IO.File]::ReadAllBytes($file)
  $head = [Text.Encoding]::ASCII.GetBytes(
    "HTTP/1.1 200 OK`r`nContent-Type: video/mp4`r`nContent-Length: $($body.Length)`r`nConnection: close`r`n`r`n")
  try {
    while ($true) {
      $client = $server.AcceptTcpClient()
      $stream = $client.GetStream()
      $request = [byte[]]::new(8192)
      $null = $stream.Read($request, 0, $request.Length)
      $stream.Write($head, 0, $head.Length)
      $stream.Write($body, 0, $body.Length)
      $client.Close()
    }
  } catch {}
}
$url = "http://127.0.0.1:$port/h264-aac.mp4"
$served = (Invoke-WebRequest -UseBasicParsing $url).RawContentLength
Write-Output "- the server serves $served bytes at $url"
if ($served -ne (Get-Item "$clip\h264-aac.mp4").Length) { Write-Output '  FAILED: it does not'; $failed = $true }
Check refuse $url
$server.Stop()
Remove-Job -Force $serving
# A file that names another is refused; let through, it plays, so the check
# can fail. mpv reads the file as UTF-8.
$edl = "$root\clips\reference.edl"
[IO.File]::WriteAllText($edl, "# mpv EDL v0`n$clip\h264-aac.mp4`n", [Text.UTF8Encoding]::new($false))
Check refuse $edl
$env:HARNESS_REFERENCES = 'yes'
Check picture $edl 320 180 lr
Remove-Item Env:HARNESS_REFERENCES

# mpv answers NULL unless LC_NUMERIC is "C", on Windows too. Nothing sets it
# unless the process's own code calls setlocale.
Check locale 'de-DE'

# The sound output mpv chooses itself. A runner usually has no sound device:
# then WASAPI fails and the video plays silently ("none").
$devices = @(Get-CimInstance Win32_SoundDevice -ErrorAction SilentlyContinue)
Write-Output "  sound devices: $($devices.Count)"
Check output "$clip\h264-aac.mp4" 'wasapi,none'

# A file another program has open, as one being downloaded: mpv still plays it.
$open = [IO.File]::Open("$clip\h264-aac.mp4", 'Open', 'ReadWrite', 'ReadWrite')
Check picture "$clip\h264-aac.mp4" 320 180 lr
$open.Close()
$open = [IO.File]::Open("$clip\h264-aac.mp4", 'Open', 'Read', 'Read')
Check picture "$clip\h264-aac.mp4" 320 180 lr
$open.Close()

# And while mpv has a file open, the app can still delete or replace it.
Copy-Item "$clip\h264-aac.mp4" "$clip\held.mp4"
$signal = "$root\signal"
$log = "$root\hold.log"
$hold = Start-Process -FilePath $harness -ArgumentList "`"$lib`"", hold, "`"$clip\held.mp4`"", "`"$signal`"" `
  -NoNewWindow -PassThru -RedirectStandardOutput $log -RedirectStandardError "$log.err"
# Without its handle taken now, PowerShell may not know the exit code later.
$null = $hold.Handle
for ($i = 0; $i -lt 300 -and -not (Select-String -Quiet -Path $log -Pattern '^held' -ErrorAction SilentlyContinue); $i++) {
  Start-Sleep -Milliseconds 100
}
Write-Output "- hold, then delete the file"
# mpv has it open: no other program may have it to itself.
try {
  [IO.File]::Open("$clip\held.mp4", 'Open', 'Read', 'None').Close()
  Write-Output '  FAILED: the file is not open'
  $failed = $true
} catch {
  Write-Output '  it is open'
}
try {
  Remove-Item "$clip\held.mp4"
  Write-Output "  deleted while open"
} catch {
  Write-Output "  FAILED: $_"
  $failed = $true
}
New-Item -ItemType File -Path $signal | Out-Null
$hold.WaitForExit(60000) | Out-Null
Get-Content $log, "$log.err"
if (-not $hold.HasExited -or $hold.ExitCode -ne 0) {
  Write-Output "  FAILED: the holding harness ($($hold.ExitCode))"
  $failed = $true
}

Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
if ($failed) { Write-Output 'RESULT: FAIL'; exit 1 }
Write-Output 'RESULT: pass'
