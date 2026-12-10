#!/bin/sh
# Bench inputs into $1 (default .target/dep-bench/data). Deterministic: fixed seed.
set -e
root=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-$root/.target/dep-bench/data}
mkdir -p "$out"
cd "$out"
convert -seed 7 -size 1920x1080 plasma:fractal photo.png
convert photo.png -quality 85 photo-base.jpg
convert photo.png -quality 85 -interlace plane photo-prog.jpg
convert photo.png -resize 256x256! gif-256.gif
python3 -I -c "from PIL import Image; im=Image.open('photo.png').convert('RGB').resize((1024, 576)); im.save('photo.webp', quality=80); im.save('photo-ll.webp', lossless=True)"
cp "$root/scripts/fixtures/demo-wallpaper.png" wallpaper.png
convert -seed 4 -size 3840x2160 plasma:fractal wallpaper-4k.png
convert -seed 3 -size 7680x4320 plasma:fractal wallpaper-8k.png
convert wallpaper-4k.png -resize 4000x3000! -quality 90 photo-12mp-base.jpg
convert photo-12mp-base.jpg -interlace plane photo-12mp-prog.jpg
cp "$root/libs/toolkit/font/tests/fixtures/NotoSans.ttf" NotoSans.ttf
mkdir -p svg
i=0
for f in $(find /usr/share/icons/Adwaita /usr/share/icons/Humanity /usr/share/icons/hicolor -name '*.svg' -size +1k 2>/dev/null | sort | head -300); do
  i=$((i + 1))
  cp "$f" "svg/$i.svg"
done
ls -la
