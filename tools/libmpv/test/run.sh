#!/bin/sh
# Everything the harness can ask of the library, in one distribution. Run by
# matrix.sh in a container: /t/lib, /t/harness and /t/clips are mounted.
# Usage: run.sh <pulse|no-server|none>
#   none       no libpulse installed
#   no-server  libpulse, and nothing to play to
#   pulse      libpulse and a sound server whose only output is a null sink
set -u
sound="$1"
lib=/t/lib/libmpv.so.2
failed=0
export LC_ALL=C

check() {
  echo "- $*"
  if ! timeout 60 /t/harness "$lib" "$@"; then
    echo "  FAILED: $*"
    failed=1
  fi
}

# What it needs is here (ldd says "not found" otherwise).
echo "- ldd"
ldd "$lib" > /tmp/ldd 2>&1 || failed=1
if grep -q 'not found' /tmp/ldd; then
  cat /tmp/ldd
  failed=1
fi

check load
for clip in h264-aac.mp4 h264-aac.mov h264-mp3.mkv h264-flac.mkv hevc-aac.mp4 \
  hevc10-ac3.mp4 vp8-vorbis.webm vp9-opus.webm av1-opus.webm av1-aac.mp4 \
  mpeg4-mp3.avi mjpeg-pcm.mov prores-alac.mov; do
  check picture "/t/clips/$clip" 320 180 lr
  check sound "/t/clips/$clip"
done
# Turned a quarter: blue, the right half, is on top.
check picture /t/clips/rotated.mp4 180 320 bt
check text /t/clips/text.mkv
check text /t/clips/text.mp4
check protocols
check refuse /t/clips/text.srt.missing
# Nothing serves this here: `protocols` is what shows there is no network.
# (run-windows.ps1 serves it for real.)
check refuse http://127.0.0.1:9/h264-aac.mp4
# A file that names another is refused; let through, it plays, so the check
# can fail.
printf '# mpv EDL v0\n/t/clips/h264-aac.mp4\n' > /tmp/reference.edl
check refuse /tmp/reference.edl
HARNESS_REFERENCES=yes
export HARNESS_REFERENCES
check picture /tmp/reference.edl 320 180 lr
unset HARNESS_REFERENCES

case "$sound" in
  none)
    if [ -n "$(find / -xdev -name 'libpulse.so.0*' 2> /dev/null)" ]; then
      echo "  FAILED: libpulse is installed"
      failed=1
    fi
    check output /t/clips/h264-aac.mp4 none
    ;;
  no-server)
    check output /t/clips/h264-aac.mp4 none
    ;;
  pulse)
    XDG_RUNTIME_DIR=/tmp/run
    export XDG_RUNTIME_DIR
    mkdir -m 700 "$XDG_RUNTIME_DIR"
    pulseaudio -n --daemonize=yes --exit-idle-time=-1 --disallow-exit \
      -L "module-null-sink sink_name=out" -L module-native-protocol-unix || failed=1
    parec -d out.monitor --latency-msec=20 --format=s16le --rate=48000 --channels=1 > /tmp/heard &
    parec=$!
    # A null sink first sleeps for two seconds; until it has been asked for
    # sound in smaller pieces, nothing it is played moves.
    waited=0
    while [ ! -s /tmp/heard ] && [ "$waited" -lt 20 ]; do
      sleep 1
      waited=$((waited + 1))
    done
    check output /t/clips/h264-aac.mp4 pulse
    kill "$parec"
    wait "$parec" 2> /dev/null
    # What reached the server.
    check tone /tmp/heard 0
    pulseaudio --kill
    ;;
esac

# With the desktop's own copies of these libraries in the process first, as
# in the app's: GTK brings freetype, harfbuzz, fribidi, fontconfig and zlib.
gtk=$(find /usr/lib /usr/lib64 -name libgtk-3.so.0 2> /dev/null | head -1)
if [ "$sound" = pulse ]; then
  if [ -z "$gtk" ]; then
    echo "  FAILED: no GTK to test with"
    failed=1
  else
    LD_PRELOAD="$gtk"
    export LD_PRELOAD
    check picture /t/clips/h264-aac.mp4 320 180 lr
    check text /t/clips/text.mkv
    unset LD_PRELOAD
  fi
fi

if [ "$failed" = 0 ]; then echo "RESULT: pass"; else echo "RESULT: FAIL"; fi
exit "$failed"
