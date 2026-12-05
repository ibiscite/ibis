"""Adapt the final brand master to desktop formats; only Python and librsvg are needed."""

from pathlib import Path
import argparse
import importlib.util
import re
import struct
import subprocess

ROOT = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("ibis_brand", ROOT / "build.py")
brand = importlib.util.module_from_spec(spec)
spec.loader.exec_module(brand)


def tile(small=False):
    if not small:
        return brand.app_icon(False, "a")
    defs, body = brand.background(1024, 1024, brand.TILE, "a",
                                 brand.L["app_icon_radius"] * 1024, brand.C["tile_edge"])
    mark_defs, mark = brand.centred("mark", 1024, brand.CONTAINER * 1024,
                                   brand.SCARLET_MID, "a", False, brand.SMALL_NECK)
    return brand.doc(1024, 1024, defs + mark_defs, body + mark)


def inset(svg, x, y, size):
    # Keep the brand's own viewBox, gradients and filter region when adapting a tile.
    content = svg.split(">", 1)[1].rsplit("</svg>", 1)[0]
    return (f'<svg x="{x}" y="{y}" width="{size}" height="{size}" '
            f'viewBox="0 0 1024 1024">{content}</svg>')


def macos(small=False):
    return brand.doc(1024, 1024, "", inset(tile(small), 100, 100, 824))


def tile_mark(svg, share=0.6):
    """The Windows mark centred at SHARE of a square, for the Store's medium tile."""
    head, rest = svg.split(">", 1)
    view = re.search(r'viewBox="([^"]+)"', head).group(1)
    content = rest.rsplit("</svg>", 1)[0]
    edge = (1 - share) * 50
    return brand.doc(100, 100, "", f'<svg x="{edge:g}" y="{edge:g}" width="{share * 100:g}" '
                     f'height="{share * 100:g}" viewBox="{view}">{content}</svg>')


def store_assets():
    """The MSIX package's images (native/windows/package/msix): file name, size and art.
    makepri indexes the scale and target-size names; the taskbar and Start
    use the unplated target sizes."""
    assets = []
    for size in [16, 24, 32, 48, 256]:
        art = "windows-small.svg" if size < 48 else "windows.svg"
        for plate in ["", "_altform-unplated"]:
            assets.append((f"Square44x44Logo.targetsize-{size}{plate}.png", size, art))
    for scale in [100, 200]:
        factor = scale // 100
        assets += [
            (f"Square44x44Logo.scale-{scale}.png", 44 * factor, "windows-small.svg" if factor == 1 else "windows.svg"),
            (f"Square150x150Logo.scale-{scale}.png", 150 * factor, "windows-tile.svg"),
            (f"StoreLogo.scale-{scale}.png", 50 * factor, "windows.svg"),
        ]
    return assets


def render(svg, size):
    return subprocess.run(
        ["rsvg-convert", "--width", str(size), "--height", str(size)],
        input=svg.encode(), capture_output=True, check=True, env=brand.RENDER_ENV,
    ).stdout


def main(mac_icon, assets):
    windows = brand.mark(brand.GRADIENT, "m")
    art = {
        "windows.svg": windows,
        "windows-small.svg": brand.favicon(brand.SCARLET_MID),
        "windows-tile.svg": tile_mark(windows),
    }
    assets.mkdir(parents=True, exist_ok=True)
    for name, size, source in store_assets():
        (assets / name).write_bytes(render(art[source], size))
    # The unpackaged app's own icon (exe, title bars, Alt+Tab), drawn as the taskbar's unplated art.
    images = [(size, render(art["windows-small.svg" if size < 48 else "windows.svg"], size))
              for size in (16, 20, 24, 32, 40, 48, 64, 256)]
    entries, payload = bytearray(), bytearray()
    for size, data in images:
        entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data),
                               6 + len(images) * 16 + len(payload))
        payload += data
    (assets / "Ibis.ico").write_bytes(struct.pack("<HHH", 0, 1, len(images)) + entries + payload)

    payload = bytearray()
    for kind, size in [("icp4", 16), ("icp5", 32), ("icp6", 64), ("ic07", 128),
                       ("ic08", 256), ("ic09", 512), ("ic10", 1024), ("ic11", 32),
                       ("ic12", 64), ("ic13", 256), ("ic14", 512)]:
        data = render(macos(size <= 32), size)
        payload += kind.encode() + struct.pack(">I", len(data) + 8) + data
    mac_icon.parent.mkdir(parents=True, exist_ok=True)
    mac_icon.write_bytes(b"icns" + struct.pack(">I", len(payload) + 8) + payload)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mac-icon", type=Path, required=True)
    parser.add_argument("--msix-assets", type=Path, required=True)
    args = parser.parse_args()
    main(args.mac_icon, args.msix_assets)
