#!/bin/sh
# Builder only: binary silhouette, then half blocks; one foreground colour.
set -eu
export LC_ALL=C TERM=xterm-256color
rsvg-convert --width 800 --height 832 /brand/vej-pod.svg -o /tmp/vej-pod.png
magick /tmp/vej-pod.png -background black -alpha remove -alpha off \
    -colorspace gray -resize '20x20!' -threshold 40% -transparent black /tmp/vej-pod-mask.png
chafa --format symbols --symbols vhalf+solid+space --colors none --size 20x10 \
    --stretch --animate off --polite on --dither none --fg-only --preprocess off \
    /tmp/vej-pod-mask.png > /tmp/vej-pod-glyphs.txt
# Add exactly one 24-bit foreground SGR per line; no background or shaded colours.
: > /vej-pod-preview.txt
while IFS= read -r line; do
    line=${line%"${line##*[! ]}"}
    printf '%s\n' "$line" >> /vej-pod-preview.txt
    printf '\033[38;2;124;190;142m%s\033[0m\n' "$line"
done < /tmp/vej-pod-glyphs.txt > /vej-pod.txt
test "$(cat /vej-pod-preview.txt)" = "$(cat /brand/vej-pod-preview.txt)"
