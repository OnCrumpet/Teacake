#!/bin/sh
# Puts a clip, a song, a picture and a PDF page where apps look for them.
set -eu
mkdir -p ~/Videos ~/Music ~/Pictures ~/Downloads ~/Documents
if command -v xdg-user-dirs-update >/dev/null; then xdg-user-dirs-update; fi
ffmpeg -v error -y -f lavfi -i testsrc=size=640x360:rate=25 -f lavfi -i sine=440 -t 90 \
    -c:v libx264 -pix_fmt yuv420p -c:a aac ~/Videos/testclip.mp4
ffmpeg -v error -y -f lavfi -i sine=440 -t 60 -metadata title=testsong ~/Music/testsong.mp3
ffmpeg -v error -y -f lavfi -i testsrc=size=1280x720 -frames:v 1 ~/Pictures/testpicture.png
# a gallery puts the folder with the newest file first: always the picture's
touch -d "1 minute ago" ~/Videos/testclip.mp4
python3 - ~/Documents/testpage.pdf <<'P'
import sys
page = b"BT /F1 36 Tf 60 720 Td (Teacake test page) Tj ET .8 .1 .1 rg 60 400 300 200 re f"
parts = [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
         b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>",
         b"<</Length %d>>stream\n%s\nendstream" % (len(page), page),
         b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>"]
pdf, places = b"%PDF-1.4\n", []
for number, part in enumerate(parts, 1):
    places.append(len(pdf))
    pdf += b"%d 0 obj\n%s\nendobj\n" % (number, part)
table = len(pdf)
pdf += b"xref\n0 6\n0000000000 65535 f \n" + b"".join(b"%010d 00000 n \n" % place for place in places)
pdf += b"trailer<</Size 6/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF\n" % table
open(sys.argv[1], "wb").write(pdf)
P
