"""Generate the Finder layout and its standard/Retina background on macOS."""
import datetime
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from ds_store import DSStore
from mac_alias import Alias, TargetInfo, VolumeInfo

layout = Path(__file__).resolve().parent
width, height = 560, 270
icon_y = 153
product = "Ibis Nightly"
background = ".background.tiff"

colors = json.loads((layout.parent.parent / "brand/exports/colors.json").read_text())["scarlet"]
with TemporaryDirectory() as work:
    subprocess.run(
        ["swift", str(layout / "background.swift"), work, str(width), str(height), str(icon_y),
         f"Drag {product} to Applications", *(colors[key] for key in ("50", "200", "900", "500"))],
        check=True,
    )
    subprocess.run(
        ["tiffutil", "-cathidpicheck", str(Path(work) / "background-1.tiff"),
         str(Path(work) / "background-2.tiff"), "-out", str(layout / "Background.tiff")],
        check=True,
    )

# Use a volume-relative alias so packaging can create a new HFS+ volume each time.
epoch = datetime.datetime(1904, 1, 1, tzinfo=datetime.timezone.utc)
volume = VolumeInfo(product, epoch, b"H+", 5, 0, b"\0\0", posix_path=f"/Volumes/{product}")
target = TargetInfo(
    0, background, 2, 0xffffffff, epoch, b"\0" * 4, b"\0" * 4,
    folder_name=product, posix_path=f"/{background}", carbon_path=f"{product}:{background}",
)
with DSStore.open(str(layout / "FinderLayout.dsstore"), "w+") as store:
    root = store["."]
    root["vSrn"] = ("long", 1)
    root["icvl"] = ("type", "icnv")
    root["bwsp"] = {
        "ShowSidebar": False, "ContainerShowSidebar": False, "ShowToolbar": False,
        "ShowStatusBar": False, "ShowPathbar": False, "ShowTabView": False,
        "PreviewPaneVisibility": False, "SidebarWidth": 0.0,
        "WindowBounds": f"{{{{240, 200}}, {{{width}, {height}}}}}",
    }
    root["icvp"] = {
        "viewOptionsVersion": 1, "backgroundType": 2,
        "backgroundColorRed": 1.0, "backgroundColorGreen": 1.0, "backgroundColorBlue": 1.0,
        "backgroundImageAlias": Alias(volume=volume, target=target).to_bytes(),
        "arrangeBy": "none", "gridOffsetX": 0.0, "gridOffsetY": 0.0, "gridSpacing": 72.0,
        "showIconPreview": False, "showItemInfo": False, "labelOnBottom": True,
        "textSize": 14.0, "iconSize": 96.0, "scrollPositionX": 0.0, "scrollPositionY": 0.0,
    }
    store[f"{product}.app"]["Iloc"] = (164, icon_y)
    store["Applications"]["Iloc"] = (width - 164, icon_y)
