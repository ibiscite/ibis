"""Drive the bundled reader socket with invented files without taking focus."""
from contextlib import contextmanager
import json
from pathlib import Path
import socket
import subprocess
import sys
import time


binary, library = sys.argv[1:]
library = Path(library).resolve()


def frame(value):
    body = json.dumps(value, separators=(",", ":")).encode()
    return f"Content-Length: {len(body)}\r\n\r\n".encode() + body


def receive(stream):
    header = stream.readline(8192).strip()
    prefix = b"Content-Length: "
    assert header.startswith(prefix), header
    length = int(header[len(prefix):])
    assert 0 < length <= 16 * 1024 * 1024
    assert stream.readline(8192) == b"\r\n"
    return json.loads(stream.read(length))


def outline(key):
    response = json.loads(subprocess.check_output([binary, "--file", library, "outline", key, "--json"], timeout=15))
    return response["data"]["attachments"][0]["id"]


endpoint = json.loads(subprocess.check_output([binary, "__reader_endpoint"], timeout=15))


@contextmanager
def connect(command):
    with socket.socket(socket.AF_UNIX) as peer:
        peer.settimeout(8)
        peer.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
        peer.connect(endpoint["socket"])
        with peer.makefile("rb") as stream:
            peer.sendall(frame(endpoint["hello"]))
            assert "ready" in receive(stream)
            peer.sendall(frame({"file": str(library), "command": command}))
            yield peer, stream


def find(key):
    with connect({"kind": "find", "attachment": outline(key), "query": "brass lantern"}) as (_, stream):
        return receive(stream)["Ok"]


def load(match, page, identifier):
    return {"kind": "page", "page": {
        "attachment": match["found"]["attachment"], "generation": match["generation"],
        "load": identifier, "page": page,
    }}


def read_page(match, identifier, page, printed, file):
    with connect(load(match, page, identifier)) as (_, stream):
        header = receive(stream)["Ok"]
        assert header["kind"] == "page"
        assert (header["load"], header["page"], header["cite_page"]) == (identifier, page, printed)
        assert stream.read(header["byte_count"]) == library.with_name(file).read_bytes()
        assert stream.read(1) == b"", "the server held an idle successful transfer open"


atlas = find("atlas")
assert [(item["pdf_page"], item["cite_page"]) for item in atlas["found"]["passages"]] == [(2, "1"), (3, "2")]
read_page(atlas, 1, 2, "1", "atlas.pdf")
read_page(atlas, 2, 3, "2", "atlas.pdf")
scan = find("scan")
assert scan["found"]["passages"] == []
read_page(scan, 3, 1, None, "scan.pdf")

stale = load(atlas, 3, 4)
stale["page"]["generation"] = "0" * 64
with connect(stale) as (_, stream):
    assert receive(stream)["Err"]["code"] == "not-found"

with connect(load(atlas, 3, 5)) as (peer, stream):
    peer.shutdown(socket.SHUT_WR)
    assert stream.read() == b"", "a cancelled small load sent a reply"

large = find("large")
with connect(load(large, 1, 6)) as (first, first_stream):
    assert receive(first_stream)["Ok"]["byte_count"] >= 48 * 1024 * 1024
    with connect(load(large, 1, 7)) as (second, second_stream):
        assert receive(second_stream)["Ok"]["byte_count"] >= 48 * 1024 * 1024
        with connect(load(atlas, 3, 8)) as (_, stream):
            assert receive(stream)["Err"]["code"] == "resource-limit"
        before = time.monotonic()
        second.shutdown(socket.SHUT_WR)
        first.shutdown(socket.SHUT_WR)
        while True:
            with connect(load(atlas, 3, 9)) as (_, stream):
                reply = receive(stream)
                if "Ok" in reply:
                    header = reply["Ok"]
                    assert stream.read(header["byte_count"]) == library.with_name("atlas.pdf").read_bytes()
                    break
            assert time.monotonic() < before + 2, "cancelled transfers kept their permits"
            time.sleep(0.02)
assert time.monotonic() < before + 2
print("Exact bytes and printed labels, image-only page, stale generation, small and stalled 48 MiB cancellation passed.")
