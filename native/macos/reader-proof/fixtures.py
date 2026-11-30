"""Write invented PDFs and a BibTeX library for the private reader proof."""
from hashlib import shake_256
from pathlib import Path
import struct
import sys
import zlib


def stream(body, fields=b""):
    return b"<< /Length %d %s >>\nstream\n" % (len(body), fields) + body + b"\nendstream"


def pdf(path, pages, *, labels=b"", raster=None, image_object=None):
    objects = [b"", b"", b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    if raster is not None:
        width, height, pixels, compress = raster
        fields = (
            b"/Type /XObject /Subtype /Image /Width %d /Height %d "
            b"/ColorSpace /DeviceRGB /BitsPerComponent 8" % (width, height)
        )
        if compress:
            pixels = zlib.compress(pixels)
            fields += b" /Filter /FlateDecode"
        image_object = stream(pixels, fields)
    if image_object is not None:
        objects.append(image_object)
    kids = []
    for content in pages:
        page = len(objects) + 1
        kids.append(b"%d 0 R" % page)
        xobjects = b"/XObject << /Scan 4 0 R >>" if image_object is not None else b""
        objects.extend([
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 480 580] "
            b"/Resources << /Font << /F1 3 0 R >> %s >> /Contents %d 0 R >>" % (xobjects, page + 1),
            stream(content),
        ])
    objects[0] = b"<< /Type /Catalog /Pages 2 0 R %s >>" % labels
    objects[1] = b"<< /Type /Pages /Count %d /Kids [%s] >>" % (len(kids), b" ".join(kids))
    with path.open("wb") as output:
        output.write(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
        offsets = [0]
        for index, obj in enumerate(objects, 1):
            offsets.append(output.tell())
            output.write(b"%d 0 obj\n" % index + obj + b"\nendobj\n")
        table = output.tell()
        output.write(b"xref\n0 %d\n0000000000 65535 f \n" % len(offsets))
        for offset in offsets[1:]:
            output.write(b"%010d 00000 n \n" % offset)
        output.write(b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(offsets), table))


def leaf(chapter, body, label, accent):
    return (
        b"0.96 0.94 0.87 rg 0 0 480 580 re f "
        b"%s rg 36 455 408 2 re f "
        b"BT /F1 10 Tf 36 538 Td (FIELD ATLAS OF ALDER REACH) Tj ET "
        b"BT /F1 28 Tf 36 482 Td (%s) Tj ET "
        b"0.15 0.19 0.20 rg BT /F1 15 Tf 36 398 Td (%s) Tj ET "
        b"BT /F1 11 Tf 36 35 Td (Alder Reach survey) Tj 398 0 Td (%s) Tj ET"
        % (accent, chapter, body, label)
    )


root = Path(sys.argv[1])
root.mkdir(parents=True, exist_ok=True)
atlas = [
    leaf(b"Survey preface", b"Field notes from an invented survey.", b"i", b"0.1 0.24 0.23"),
    leaf(b"North Pier", b"The brass lantern marks the north pier.", b"1", b"0.1 0.24 0.23"),
    leaf(b"South Quay", b"The brass lantern marks the south quay.", b"2", b"0.23 0.15 0.10"),
]
pdf(root / "atlas.pdf", atlas, labels=b"/PageLabels << /Nums [0 << /S /r >> 1 << /S /D >>] >>")
long_atlas = [leaf(b"Survey preface", b"An invented catalogue of tidal marks.", b"i", b"0.1 0.24 0.23")]
for number in range(1, 300):
    final = number == 299
    long_atlas.append(leaf(
        b"Outer Inlet" if final else b"Invented tidal mark %d" % number,
        b"The winter beacon marks the outer inlet." if final else b"The survey records a synthetic tide.",
        str(number).encode(),
        b"0.1 0.24 0.23",
    ))
pdf(root / "long.pdf", long_atlas, labels=b"/PageLabels << /Nums [0 << /S /r >> 1 << /S /D >>] >>")
image = b"q 408 0 0 508 36 36 cm /Scan Do Q"
palette = ((29, 66, 73), (232, 219, 182))
tiles = bytes(channel for y in range(240) for x in range(200)
              for channel in palette[int(25 < x < 175 and 25 < y < 215 and (x + y) % 59 < 43)])
pdf(root / "scan.pdf", [image], raster=(200, 240, tiles, True))
# 48 MiB of image data slows actual file reads without real content or a malformed PDF.
large_image = bytes((146, 181, 177)) * (4096 * 4096)
pdf(root / "large.pdf", [image], raster=(4096, 4096, large_image, False))
(root / "atlas.bib").write_text('@book{atlas, author={Rowan, Elin}, title={Invented Field Atlas}, year={2026}, file={atlas.pdf}}\n'
                              '@book{scan, author={Rowan, Elin}, title={Invented Raster Leaf}, year={2026}, file={scan.pdf}}\n'
                              '@book{large, author={Rowan, Elin}, title={Invented Large Raster}, year={2026}, file={large.pdf}}\n'
                              '@book{long, author={Rowan, Elin}, title={Invented Long Atlas}, year={2026}, file={long.pdf}}\n',
                              encoding="utf-8")


# These PDF image objects keep their encoded data small. The JPEG and JPX
# codestream headers advertise intrinsic geometry that disagrees with the PDF.
# The valid Flate stream exercises the cost of unpacking 16-bit RGB samples.
large_dimension = 12_000
jpeg = (
    b"\xff\xd8\xff\xc0"
    + struct.pack(">HBHHB", 11, 8, large_dimension, large_dimension, 1)
    + b"\x01\x11\x00\xff\xd9"
)
jpx = (
    b"\xff\x4f\xff\x51"
    + struct.pack(">HHIIIIIIIIHBBB", 41, 0, large_dimension, large_dimension,
                  0, 0, large_dimension, large_dimension, 0, 0, 1, 7, 1, 1)
    + b"\xff\xd9"
)
fields = b"/Type /XObject /Subtype /Image /ColorSpace /DeviceRGB "
details = b"BT /F1 18 Tf 36 440 Td (The glowing indicator marks the decoder test.) Tj ET "
paint = b"q 320 0 0 320 36 60 cm /Scan Do Q"
for name, encoded, filter_name in (("jpeg", jpeg, b"DCTDecode"), ("jpx", jpx, b"JPXDecode")):
    metadata = fields + b"/Width 1 /Height 1 /BitsPerComponent 8 /Filter /" + filter_name
    pdf(root / (name + "-geometry.pdf"), [details + paint], image_object=stream(encoded, metadata))

compressor = zlib.compressobj()
sample_row = bytes(4096 * 3 * 2)
wide_samples = b"".join(compressor.compress(sample_row) for _ in range(4096)) + compressor.flush()
metadata = fields + b"/Width 4096 /Height 4096 /BitsPerComponent 16 /Filter /FlateDecode"
pdf(root / "wide-samples.pdf", [details + paint], image_object=stream(wide_samples, metadata))
pdf(root / "decoder-control.pdf", [details + paint], raster=(200, 240, tiles, True))


# Exercise both small and larger compressed inputs and the standalone mask
# route. Earlier PDF.js paths disagreed on how much of a Flate block to decode.
tiny_rgb = fields + b"/Width 1 /Height 1 /BitsPerComponent 8 /Filter /FlateDecode"
for variant, pixels in (("short", bytes(4096)), ("long", shake_256(b"invented decoder control").digest(4096))):
    pdf(root / ("flate-" + variant + ".pdf"), [details + paint],
        image_object=stream(zlib.compress(pixels), tiny_rgb))

predicted_pixels = bytes((0, 29, 66, 73, 232, 219, 182)) * 2
prediction = (fields + b"/Width 2 /Height 2 /BitsPerComponent 8 /Filter /FlateDecode "
              b"/DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns 2 >>")
pdf(root / "flate-predictor.pdf", [details + paint],
    image_object=stream(zlib.compress(predicted_pixels), prediction))

inline = b"q 320 0 0 320 36 60 cm BI /W 1 /H 1 /BPC 8 /CS /RGB /F /Fl ID "
pdf(root / "flate-inline.pdf", [details + inline + zlib.compress(bytes(4096)) + b" EI Q"])

mask = b"/Type /XObject /Subtype /Image /Width 1 /Height 1 /ImageMask true /Filter /JPXDecode"
pdf(root / "jpx-mask.pdf", [details + paint], image_object=stream(jpx, mask))

# The free box has a smaller size marker. Only the actual codestream counts.
def box(name, body):
    return struct.pack(">I4s", len(body) + 8, name) + body


small_jpx = (
    b"\xff\x4f\xff\x51"
    + struct.pack(">HHIIIIIIIIHBBB", 41, 0, 1, 1, 0, 0, 1, 1, 0, 0, 1, 7, 1, 1)
    + b"\xff\xd9"
)
jp2 = box(b"jP  ", b"\r\n\x87\n") + box(b"free", small_jpx) + box(b"jp2c", jpx)
pdf(root / "jp2-mask.pdf", [details + paint], image_object=stream(jp2, mask))
