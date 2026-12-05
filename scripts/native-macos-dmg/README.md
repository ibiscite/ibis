# Native Mac Nightly disk image layout

`native-macos-dmg.sh` copies the two checked-in assets to the image. Finder uses
`FinderLayout.dsstore` for the icon positions and window settings, and draws
`Background.tiff` behind its own app and Applications icons. The instruction
uses the same artwork in both appearances.

After editing the layout, generate both assets on a Mac and commit them together.

```sh
python3 -m venv /tmp/ibis-dmg-layout-tools
/tmp/ibis-dmg-layout-tools/bin/pip install 'ds-store==1.3.2' 'mac-alias==2.2.2'
/tmp/ibis-dmg-layout-tools/bin/python scripts/native-macos-dmg/generate.py
```

The Python packages are needed only to regenerate the assets. The alias points
to the background inside the volume. Keep the image's volume name, app name and
background filename in sync with the Finder records. Mount a new build and
check both appearances. Finder can use the size of an existing tabbed window.
