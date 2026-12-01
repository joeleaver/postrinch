#!/usr/bin/env bash
# Makes the test's clips with Ubuntu's ffmpeg (which has the GPL encoders;
# nothing of it goes into the library). Usage: clips.sh <folder>. Needs docker.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
into="${1:?usage: clips.sh <folder>}"
mkdir -p "$into"
into="$(cd "$into" && pwd)"
base="$(sed -n 's/^FROM //p' "$here/../Dockerfile")"

image="postrinch-libmpv-clips"
docker build -q -t "$image" - > /dev/null <<EOF
FROM $base
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends ffmpeg
EOF

docker run --rm -i --network none --user "$(id -u):$(id -g)" -e SVT_LOG=1 \
  -v "$into:/clips" -w /clips "$image" bash -euo pipefail <<'EOF'
# Red on the left, blue on the right, and a 440 Hz tone.
make_clip() {
  local name="$1"; shift
  ffmpeg -v error -y -f lavfi -i "color=red:s=160x180:r=25:d=2[l];color=blue:s=160x180:r=25:d=2[r];[l][r]hstack" \
    -f lavfi -i "sine=440:r=48000:d=2,volume=4" "$@" "$name" < /dev/null
}
yuv=(-pix_fmt yuv420p)
make_clip h264-aac.mp4 "${yuv[@]}" -c:v libx264 -c:a aac
make_clip h264-aac.mov "${yuv[@]}" -c:v libx264 -c:a aac
make_clip h264-mp3.mkv "${yuv[@]}" -c:v libx264 -c:a libmp3lame
make_clip h264-flac.mkv "${yuv[@]}" -c:v libx264 -c:a flac
make_clip hevc-aac.mp4 "${yuv[@]}" -c:v libx265 -x265-params log-level=error:pools=none -tag:v hvc1 -c:a aac
make_clip hevc10-ac3.mp4 -pix_fmt yuv420p10le -c:v libx265 -x265-params log-level=error:pools=none -c:a ac3
make_clip vp8-vorbis.webm "${yuv[@]}" -c:v libvpx -c:a libvorbis
make_clip vp9-opus.webm "${yuv[@]}" -c:v libvpx-vp9 -c:a libopus
make_clip av1-opus.webm "${yuv[@]}" -c:v libsvtav1 -c:a libopus
make_clip av1-aac.mp4 "${yuv[@]}" -c:v libsvtav1 -c:a aac
make_clip mpeg4-mp3.avi "${yuv[@]}" -c:v mpeg4 -c:a libmp3lame
make_clip mjpeg-pcm.mov -pix_fmt yuvj420p -c:v mjpeg -c:a pcm_s16le
make_clip prores-alac.mov -c:v prores -c:a alac
# As a phone films upright: a wide picture, and a note to turn it.
ffmpeg -v error -y -display_rotation 90 -i h264-aac.mp4 -c copy rotated.mp4 < /dev/null
printf '1\n00:00:00,000 --> 00:00:02,000\nWords to read\n' > text.srt
ffmpeg -v error -y -i h264-aac.mp4 -i text.srt -map 0 -map 1 -c copy -c:s mov_text text.mp4 < /dev/null
ffmpeg -v error -y -i h264-aac.mp4 -i text.srt -map 0 -map 1 -c copy -c:s ass text.mkv < /dev/null
EOF
