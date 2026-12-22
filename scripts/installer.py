"""Make a self-extractor with the verified ZIP's contents and executable-relative offsets."""
from pathlib import Path
import shutil
import sys
import zipfile


def build(stub, archive, output):
    with output.open("xb") as target, stub.open("rb") as binary:
        shutil.copyfileobj(binary, target)
    # The ZIP reader needs absolute offsets in the central directory. Write
    # through the already positioned stream so bytes in the stub are ignored.
    with output.open("r+b") as stream, zipfile.ZipFile(archive) as payload:
        stream.seek(0, 2)
        with zipfile.ZipFile(stream, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as setup:
            for entry in payload.infolist():
                if not entry.is_dir():
                    with payload.open(entry) as source, setup.open(entry.filename, "w") as target:
                        shutil.copyfileobj(source, target)


if __name__ == "__main__":
    build(*map(Path, sys.argv[1:]))
