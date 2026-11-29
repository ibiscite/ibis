"""Generate notices for the two Rust binaries in the Linux development package."""
import argparse
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="the checkout used to build both binaries")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    source = args.source.resolve()
    helpers = runpy.run_path(str(source / "scripts/third-party-notices.py"))
    rust_crates = helpers["rust_crates"]
    compiler = subprocess.check_output(["rustc", "-vV"], text=True)
    host = next(line.removeprefix("host: ") for line in compiler.splitlines() if line.startswith("host: "))

    # Select the development package's two manifests in the shared collector.
    rust_crates.__globals__.update(
        SHIPPED=["crates/ibis-cli/Cargo.toml", "native/linux/Cargo.toml"],
        TARGETS=[host],
    )
    with tempfile.TemporaryDirectory() as work:
        crates = rust_crates(os.environ.get("CARGO_ABOUT", "cargo-about"), work)

    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "THIRD-PARTY-NOTICES.txt").write_text(helpers["render"](crates, {}), encoding="utf-8")
    for name in ("LICENSE", "NOTICE.md"):
        shutil.copyfile(source / name, args.output / name)


if __name__ == "__main__":
    main()
