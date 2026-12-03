#!/bin/bash
# Cuts the recordings from record.sh into App Store app previews (15-30 s each):
# start screen, paste a link, pick a quality (on screen at 5 s, the frame App Store Connect
# uses as the cover), the download running, a program flagged
# "Be careful", settings. Times are seconds in the raw recordings; re-pick them after a
# new recording (sample frames with ffmpeg's trim filter, not -ss: the video has a
# variable frame rate, so it is made a steady 30 fps before cutting).
#   ./preview.sh  ->  previews/iphone-preview.mp4 (886x1920), previews/ipad-preview.mp4 (1200x1600)
set -euo pipefail
cd "$(dirname "$0")/previews"

cut() { # label, size WxH, segments "start:end:speed ..."
  local label=$1 w=${2%x*} h=${2#*x} graph="" n=0 total=0
  for seg in $3; do
    IFS=: read -r a b speed <<< "$seg"
    graph+="[0:v]fps=30,trim=start=$a:end=$b,setpts=(PTS-STARTPTS)/$speed,fps=30,scale=$w:$h:force_original_aspect_ratio=increase,crop=$w:$h,setsar=1[v$n];"
    total=$(python3 -c "print($total + ($b - $a) / $speed)")
    n=$((n + 1))
  done
  for i in $(seq 0 $((n - 1))); do graph+="[v$i]"; done
  local fade=$(python3 -c "print(round($total - 0.4, 2))")
  graph+="concat=n=$n:v=1:a=0,fade=t=in:d=0.3,fade=t=out:st=$fade:d=0.4,format=yuv420p[v]"
  ffmpeg -v error -y -i "raw-$label.mov" -f lavfi -i "anullsrc=channel_layout=stereo:sample_rate=48000" \
    -filter_complex "$graph" -map "[v]" -map 1:a -t "$total" \
    -c:v libx264 -profile:v high -level 4.2 -preset slow -b:v 10M -maxrate 12M -bufsize 20M -r 30 \
    -c:a aac -b:a 256k -movflags +faststart "$label-preview.mp4"
  echo "$label-preview.mp4: $(printf '%.1f' "$total") s"
}

cut iphone 886x1920 "24.5:27:1 34:40.8:2.72 40.8:44.5:1 47:55:3 83.8:85.5:1 85.5:86.4:0.4 86.4:88.4:1 108.9:111.6:1"
cut ipad 1200x1600 "15:17.5:1 23.5:30:2.6 30:34.5:1 37.2:45:3 85.8:87.7:1 87.7:88.2:0.25 88.5:90.5:1 110.8:113.7:1"
