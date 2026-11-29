"""Drive the private engine broker against the invented fixtures."""
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import time


def broker(action, key):
    return [executable, action, extractor, library, key, "brass lantern"]


def catalog(key):
    return json.loads(subprocess.check_output(broker("catalog", key), timeout=15))


def request(key, load, page):
    result = catalog(key)
    entry, = result["entries"]
    return {"attachment": entry["attachment"], "generation": result["generation"],
            "load": load, "page": page}


def read_page(key, load, page, cancellation=None, stalled=False, **invalid):
    query = request(key, load, page) | invalid
    with subprocess.Popen(broker("page", key), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as child:
        try:
            child.stdin.write(json.dumps(query).encode() + b"\n")
            child.stdin.flush()
            if cancellation is not None:
                assert select.select([child.stderr], [], [], 15)[0], "broker did not start load"
                assert child.stderr.readline() == b"reader load started\n"
                time.sleep(cancellation)
                assert child.poll() is None, "load completed before cancellation"
                child.stdin.close()
                child.stdin = None
                output, error = child.communicate(timeout=3)
                assert (child.returncode, output) == (1, b""), "cancelled load emitted output"
                assert b"Cancelled" in error, error
                return
            if invalid:
                assert select.select([child.stderr], [], [], 15)[0], "broker did not reject request"
                assert child.stderr.readline() == b"reader load started\n"
                assert select.select([child.stderr], [], [], 15)[0]
                assert b"NotFound" in child.stderr.readline()
                assert child.wait(timeout=3) == 1
                assert child.stdout.read() == b""
                return
            assert select.select([child.stdout], [], [], 15)[0], "broker did not emit page"
            frame = child.stdout.readline()
            assert frame, child.stderr.read()
            header = json.loads(frame)
            if stalled:
                assert child.poll() is None and header["bytes"] >= 48 * 1024 * 1024
                child.stdin.close()
                assert child.wait(timeout=3) == 1, "stalled response could not cancel"
                assert b"Cancelled" in child.stderr.read()
                assert len(child.stdout.read()) < header["bytes"]
                return
            expected_path = Path(library).with_name(key + ".pdf")
            assert header == {"generation": query["generation"], "load": load, "page": page,
                              "total_pages": 3 if key == "atlas" else 1,
                              "cite_page": {2: "1", 3: "2"}.get(page),
                              "bytes": expected_path.stat().st_size}
            assert child.stdout.read() == expected_path.read_bytes()
            assert child.wait(timeout=3) == 0
        finally:
            if child.poll() is None:
                child.kill()


executable, extractor, library = sys.argv[1:]
atlas, = catalog("atlas")["entries"]
assert [(m["pdf_page"], m["cite_page"]) for m in atlas["matches"]] == [(2, "1"), (3, "2")]
assert catalog("scan")["entries"][0]["matches"] == []
read_page("atlas", 1, 2)
read_page("atlas", 2, 3)
read_page("scan", 3, 1)
read_page("atlas", 4, 3, generation="0" * 64)
read_page("atlas", 5, 3, attachment=atlas["attachment"][:-1] + ("b" if atlas["attachment"][-1] == "a" else "a"))
read_page("atlas", 6, 2, cancellation=0)
read_page("large", 7, 1, cancellation=0.01)
read_page("large", 8, 1, stalled=True)

path = Path(library).with_name("atlas.pdf")
saved = path.read_bytes()
stamp = path.stat()
patched = saved.replace(b"0.23 0.15 0.10", b"0.13 0.25 0.10")
assert len(patched) == len(saved) and patched != saved
try:
    path.write_bytes(patched)
    os.utime(path, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
    # The exact same text, labels, length and modification time cannot make
    # the reader accept a changed page drawing for this previously valid ID.
    assert catalog("atlas")["entries"][0]["matches"] == atlas["matches"]
    read_page("atlas", 9, 3, attachment=atlas["attachment"])
finally:
    path.write_bytes(saved)
    os.utime(path, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))
print("engine verified exact bytes and labels, revised artwork, and small, large, and stalled cancellation")
