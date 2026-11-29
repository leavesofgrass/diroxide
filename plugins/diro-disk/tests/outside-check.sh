#!/usr/bin/env bash
# The made images, checked from outside the plugin (alpha 6, lane DI):
# run in the tools container, which has fsck.fat, mtools, xorriso and
# 7-Zip. The plugin's own test makes one image of each kind into a new
# folder under /target, with a copy of the tree it was made from; each
# checker then lists the image and reads back the long name, the file in
# the subfolder and the file larger than the ISO writer's 64 KiB buffer,
# and compares them with the tree. Nothing is deleted; each run makes a
# new folder.
#
#   MSYS_NO_PATHCONV=1 DIRO_AGENT=di docker compose run --rm tools \
#     timeout 40m bash plugins/diro-disk/tests/outside-check.sh
set -euo pipefail

manifest=plugins/diro-disk/Cargo.toml
out="/target/di-made-$(date +%Y%m%d-%H%M%S)"
long='A file with a long name, for the image test.txt'

echo "Images go to $out"
DIRO_DISK_KEEP="$out" cargo test --manifest-path "$manifest" --all-features --locked \
  --test it -- --exact create::images_for_the_outside_checkers
src="$out/photos"

status=0
check() {
  # check WORDS COMMAND...: says Pass or Fail, words first.
  local words=$1
  shift
  if "$@"; then
    echo "Pass: $words"
  else
    echo "Fail: $words"
    status=1
  fi
}

for img in "$out"/fat*.img; do
  name=$(basename "$img")
  echo "FAT image $name"
  echo "fsck.fat -n says:"
  if fsck.fat -n "$img"; then
    echo "Pass: fsck.fat exit 0 on $name"
  else
    echo "Fail: fsck.fat exit $? on $name"
    status=1
  fi
  mdir -i "$img" ::/
  mdir -i "$img" "::/Sub folder"
  check "mtools reads the long name in $name" \
    sh -c "mtype -i '$img' '::/$long' | cmp - '$src/$long'"
  check "mtools reads the subfolder's file in $name" \
    sh -c "mtype -i '$img' '::/Sub folder/inner note.txt' | cmp - '$src/Sub folder/inner note.txt'"
  if [ "$name" != fat12-floppy.img ]; then
    check "mtools reads large.bin whole in $name" \
      sh -c "mcopy -n -i '$img' ::/large.bin - | cmp - '$src/large.bin'"
  fi
done

iso="$out/made.iso"
echo "ISO image made.iso"
xorriso -indev "$iso" -find / -exec lsdl --
check "xorriso reads the long name" \
  sh -c "osirrox -indev '$iso' -extract '/$long' '$out/x-long.txt' && cmp '$out/x-long.txt' '$src/$long'"
check "xorriso reads the subfolder's file" \
  sh -c "osirrox -indev '$iso' -extract '/Sub folder/inner note.txt' '$out/x-inner.txt' && cmp '$out/x-inner.txt' '$src/Sub folder/inner note.txt'"
check "xorriso reads large.bin whole" \
  sh -c "osirrox -indev '$iso' -extract /large.bin '$out/x-large.bin' && cmp '$out/x-large.bin' '$src/large.bin'"
if command -v 7z >/dev/null; then
  7z l "$iso"
  check "7-Zip reads large.bin whole (Joliet)" \
    sh -c "7z e -so '$iso' large.bin | cmp - '$src/large.bin'"
fi

if [ "$status" -eq 0 ]; then
  echo "Pass: every outside check"
else
  echo "Fail: an outside check, said above"
fi
exit "$status"
