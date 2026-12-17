#!/usr/bin/env python3
"""Generate every app icon file from assets/icon/source.png.

Requires Python 3 and Pillow (pip install pillow). On macOS it also uses
`iconutil` to build the .icns. Run from anywhere:

    python3 scripts/make-icons.py

The outputs are committed; do not run this in CI. The script is deterministic:
re-running it yields byte-identical files. It never recolours, re-masks or
stretches the artwork: it crops the tile, scales it uniformly and places it.
See docs/app-icon.md for the reasoning behind each number.
"""
import io
import json
import struct
import subprocess
import sys
from pathlib import Path

from PIL import Image, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
ICON_DIR = ROOT / "assets" / "icon"
WEB_DIR = ROOT / "web"
SOURCE = ICON_DIR / "source.png"
NAME = "QCDesigner"

# macOS master geometry (Apple template: 1024 canvas, 824 tile).
CANVAS = 1024
TILE = 824
SHADOW_BLUR = 28      # Gaussian "blur" value; PIL radius is half of it (sigma)
SHADOW_DY = 12
SHADOW_ALPHA = 0.40   # black at 40 %

ICONSET_SIZES = [16, 32, 64, 128, 256, 512, 1024]
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]
LINUX_SIZES = [16, 24, 32, 48, 64, 128, 256, 512]
LINUX_MARGIN = 0.04   # fraction of the edge kept transparent on Linux
TOUCH_INSET = 0.07    # fraction removed from each side for apple-touch-icon


def resample(img, size):
    """High-quality downscale; light sharpening for 64 px and below."""
    out = img.resize((size, size), Image.LANCZOS)
    if size <= 64:
        out = out.filter(ImageFilter.UnsharpMask(radius=0.6, percent=60, threshold=0))
    return out


def tile_crop(src):
    """Crop to the opaque tile (alpha > 50 %), found from the alpha channel."""
    alpha = src.getchannel("A").point(lambda v: 255 if v > 127 else 0)
    return src.crop(alpha.getbbox()), alpha.getbbox()


def scale_to(img, longest):
    w, h = img.size
    k = longest / max(w, h)
    return img.resize((round(w * k), round(h * k)), Image.LANCZOS)


def centre_on(img, canvas, offset=(0, 0)):
    """Paste img (uniformly scaled already) centred on a transparent canvas."""
    out = Image.new("RGBA", (canvas, canvas), (0, 0, 0, 0))
    out.alpha_composite(
        img, ((canvas - img.width) // 2 + offset[0], (canvas - img.height) // 2 + offset[1])
    )
    return out


def macos_master(tile):
    t = scale_to(tile, TILE)
    shadow_alpha = Image.new("L", (CANVAS, CANVAS), 0)
    shadow_alpha.paste(
        t.getchannel("A"),
        ((CANVAS - t.width) // 2, (CANVAS - t.height) // 2 + SHADOW_DY),
    )
    shadow_alpha = shadow_alpha.filter(ImageFilter.GaussianBlur(SHADOW_BLUR / 2))
    shadow_alpha = shadow_alpha.point(lambda v: round(v * SHADOW_ALPHA))
    out = Image.new("RGBA", (CANVAS, CANVAS), (0, 0, 0, 0))
    out.putalpha(shadow_alpha)
    out.alpha_composite(centre_on(t, CANVAS))
    return out


def png_bytes(img):
    buf = io.BytesIO()
    img.save(buf, "PNG", optimize=False)
    return buf.getvalue()


def write_ico(path, frames):
    """Write an .ico with PNG-compressed frames (supported since Vista)."""
    blobs = [png_bytes(f) for f in frames]
    head = struct.pack("<HHH", 0, 1, len(frames))
    offset = 6 + 16 * len(frames)
    entries = b""
    for f, blob in zip(frames, blobs):
        w = f.width % 256  # 256 is stored as 0
        entries += struct.pack("<BBBBHHII", w, w, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
    path.write_bytes(head + entries + b"".join(blobs))


def main():
    src = Image.open(SOURCE).convert("RGBA")
    tile, _ = tile_crop(src)

    # ---- macOS ----
    master = macos_master(tile)
    ICON_DIR.mkdir(parents=True, exist_ok=True)
    master.save(ICON_DIR / f"{NAME}-macos-1024.png")
    iconset = ICON_DIR / f"{NAME}.iconset"
    iconset.mkdir(exist_ok=True)
    names = {
        "icon_16x16.png": 16, "icon_16x16@2x.png": 32,
        "icon_32x32.png": 32, "icon_32x32@2x.png": 64,
        "icon_128x128.png": 128, "icon_128x128@2x.png": 256,
        "icon_256x256.png": 256, "icon_256x256@2x.png": 512,
        "icon_512x512.png": 512, "icon_512x512@2x.png": 1024,
    }
    for fname, size in names.items():
        img = master if size == 1024 else resample(master, size)
        img.save(iconset / fname)
    icns = ICON_DIR / f"{NAME}.icns"
    if sys.platform == "darwin":
        subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(icns)], check=True)
    else:
        print("iconutil not available: skipped .icns", file=sys.stderr)

    # ---- Windows: tight crop, square, no shadow ----
    full = centre_on(scale_to(tile, 1024), 1024)
    write_ico(ICON_DIR / f"{NAME}.ico", [resample(full, s) for s in ICO_SIZES])

    # ---- Linux hicolor ----
    inner = round(1024 * (1 - 2 * LINUX_MARGIN))
    linux_master = centre_on(scale_to(tile, inner), 1024)
    for s in LINUX_SIZES:
        d = ICON_DIR / "linux" / "hicolor" / f"{s}x{s}" / "apps"
        d.mkdir(parents=True, exist_ok=True)
        resample(linux_master, s).save(d / f"{NAME}.png")
    (ICON_DIR / "linux" / f"{NAME}.desktop").write_text(
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=QCDesigner\n"
        "GenericName=Quantum circuit designer\n"
        "Comment=Quantum circuit diagram designer\n"
        f"Exec={NAME}\n"
        f"Icon={NAME}\n"
        "Terminal=false\n"
        "Categories=Education;Science;Physics;\n"
        f"StartupWMClass={NAME}\n"
    )

    # ---- Web ----
    WEB_DIR.mkdir(exist_ok=True)
    resample(full, 192).save(WEB_DIR / "icon-192.png")
    resample(full, 512).save(WEB_DIR / "icon-512.png")
    # Favicon and the 192/512 icons use the tight, transparent-cornered tile.
    fav = [resample(full, s) for s in (16, 32, 48)]
    write_ico(WEB_DIR / "favicon.ico", fav)
    # apple-touch-icon: opaque, full-bleed (iOS masks it); crop inside the tile.
    w, h = tile.size
    ix, iy = round(w * TOUCH_INSET), round(h * TOUCH_INSET)
    inside = tile.crop((ix, iy, w - ix, h - iy))
    side = min(inside.size)
    left, top = (inside.width - side) // 2, (inside.height - side) // 2
    inside = inside.crop((left, top, left + side, top + side))
    flat = Image.new("RGB", inside.size, (255, 255, 255))
    flat.paste(inside, mask=inside.getchannel("A"))
    flat.resize((180, 180), Image.LANCZOS).save(WEB_DIR / "apple-touch-icon.png")
    manifest = {
        "name": "QCDesigner",
        "short_name": "QCDesigner",
        "description": "Quantum circuit diagram designer",
        "start_url": "./",
        "display": "standalone",
        "background_color": "#ffffff",
        "theme_color": "#ffffff",
        "icons": [
            {"src": "icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any"},
            {"src": "icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any"},
        ],
    }
    (WEB_DIR / "manifest.webmanifest").write_text(json.dumps(manifest, indent=2) + "\n")
    print("done")


if __name__ == "__main__":
    main()
