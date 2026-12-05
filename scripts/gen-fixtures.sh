#!/bin/bash
# Regenerates the small synthetic test fixtures used by folio-core integration tests.
# Needs: ffmpeg (with libx265), perl + ExifTool (path in $EXIFTOOL), macOS `sips` for HEIC.
# Output: $1 (default src-tauri/crates/folio-core/tests/fixtures). All content is synthetic (ffmpeg test pattern).
set -euo pipefail
OUT="${1:-src-tauri/crates/folio-core/tests/fixtures}"
ET=(perl "${EXIFTOOL:?set EXIFTOOL to the exiftool script}" -overwrite_original -q)
mkdir -p "$OUT"; T=$(mktemp -d)
jpg() { ffmpeg -loglevel error -y -f lavfi -i "testsrc2=size=$2:rate=1" -frames:v 1 -q:v 8 "$1"; }

# 1. portrait_tagged.jpg: rating 5, +02:00 time, GPS, hierarchical tags, MWG-RS face (Elena) + MS-Photo face (Marco)
jpg "$OUT/portrait_tagged.jpg" 320x240
"${ET[@]}" "$OUT/portrait_tagged.jpg" \
  -XMP:Rating=5 -DateTimeOriginal="2025:05:10 14:30:00" -OffsetTimeOriginal=+02:00 \
  -GPSLatitude=41.8897 -GPSLatitudeRef=N -GPSLongitude=12.4694 -GPSLongitudeRef=E \
  -XMP-lr:HierarchicalSubject="Travel|Italy|Rome" -XMP-lr:HierarchicalSubject="Family|Summer" \
  -struct '-XMP-mwg-rs:RegionInfo={AppliedToDimensions={W=320,H=240,Unit=pixel},RegionList=[{Area={X=0.5,Y=0.4,W=0.2,H=0.3,Unit=normalized},Name=Elena,Type=Face}]}' \
  -struct '-XMP-MP:RegionInfoMP={Regions=[{PersonDisplayName=Marco,Rectangle=0.1|, 0.2|, 0.15|, 0.25}]}'

# 2. IMG_1001.JPG + IMG_1001.MOV (Live Photo pair by basename)
jpg "$OUT/IMG_1001.JPG" 320x240
"${ET[@]}" "$OUT/IMG_1001.JPG" -Make=Apple -Model="iPhone 15" -DateTimeOriginal="2025:06:01 09:00:00"
ffmpeg -loglevel error -y -f lavfi -i testsrc2=size=160x120:rate=10 -t 1 -c:v libx264 -pix_fmt yuv420p "$OUT/IMG_1001.MOV"

# 3. Samsung-style Motion Photo: JPEG + "MotionPhoto_Data" + MP4 trailer
jpg "$T/m.jpg" 320x240
ffmpeg -loglevel error -y -f lavfi -i testsrc2=size=64x64:rate=10 -t 1 -c:v libx264 -pix_fmt yuv420p -movflags +faststart "$T/m.mp4"
cat "$T/m.jpg" > "$OUT/20250515_191000_Motion.jpg"; printf 'MotionPhoto_Data' >> "$OUT/20250515_191000_Motion.jpg"; cat "$T/m.mp4" >> "$OUT/20250515_191000_Motion.jpg"

# 4. Portrait HEVC MOV: stored 160x96, Rotation=90 (=> 96x160), -07:00 time, GPS
ffmpeg -loglevel error -y -f lavfi -i testsrc2=size=160x96:rate=10 -t 1 -c:v libx265 -tag:v hvc1 -pix_fmt yuv420p -x265-params log-level=error "$OUT/IMG_2002_portrait.MOV"
"${ET[@]}" "$OUT/IMG_2002_portrait.MOV" -api QuickTimeUTC=1 -Rotation=90 \
  "-Keys:CreationDate=2025:08:10 21:15:30-07:00" "-QuickTime:CreateDate=2025:08:11 04:15:30" \
  "-Keys:GPSCoordinates=+37.7749-122.4194+015.0/"

# 5. PNG screenshot
ffmpeg -loglevel error -y -f lavfi -i testsrc2=size=128x256:rate=1 -frames:v 1 "$OUT/Screenshot_20250615-143022.png"

# 6. HEIC still: stored 320x240 + Orientation=6, +02:00, GPS (Rome)
jpg "$T/h.jpg" 320x240
sips -s format heic "$T/h.jpg" --out "$OUT/IMG_3003.HEIC" >/dev/null
"${ET[@]}" "$OUT/IMG_3003.HEIC" -Orientation#=6 -DateTimeOriginal="2025:07:04 12:00:00" -OffsetTimeOriginal=+02:00 \
  -GPSLatitude=41.9028 -GPSLatitudeRef=N -GPSLongitude=12.4964 -GPSLongitudeRef=E

rm -rf "$T"; ls -l "$OUT"
