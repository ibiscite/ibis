"""Check the public stdio protocol against an installed or built ibis executable."""

import argparse
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path


CASE = Path(__file__).resolve().parents[3] / "fixtures/cases/05-unicode-key.json"


def request(request_id, method, params=None):
    message = {"jsonrpc": "2.0", "id": request_id, "method": method}
    if params is not None:
        message["params"] = params
    body = json.dumps(message, ensure_ascii=False).encode("utf-8")
    return f"Content-Length: {len(body)}\r\n\r\n".encode("ascii") + body


class StdioProof(unittest.TestCase):
    def exchange(self, data, exit_code=0, *, library=None):
        command = [self.ibis, "serve", "--stdio"]
        if library is not None:
            command.extend(["--file", str(library)])
        # Passing input to run closes stdin, drains both output pipes, and
        # kills and reaps the server if it does not exit by the deadline.
        with tempfile.TemporaryDirectory() as config:
            (Path(config) / ".ibis-test-profile").touch(exist_ok=False)
            process = subprocess.run(
                command,
                input=data,
                capture_output=True,
                timeout=15,
                env={
                    **os.environ,
                    "HOME": config,
                    "USERPROFILE": config,
                    "APPDATA": config,
                    "LOCALAPPDATA": config,
                    "XDG_CONFIG_HOME": config,
                    "XDG_CACHE_HOME": config,
                    "XDG_DATA_HOME": config,
                    "XDG_RUNTIME_DIR": config,
                    "IBIS_CONFIG_DIR": config,
                    "IBIS_TEST_PROFILE": "1",
                },
            )
        self.assertEqual(process.returncode, exit_code, process.stderr)
        replies = []
        pending = process.stdout
        while pending:
            headers, separator, pending = pending.partition(b"\r\n\r\n")
            self.assertTrue(separator, f"Incomplete reply headers: {headers!r}")
            fields = {}
            for line in headers.split(b"\r\n"):
                name, value = line.split(b":", 1)
                fields[name.lower()] = value
            size = int(fields[b"content-length"])
            self.assertTrue(0 < size <= len(pending), f"Invalid reply body length: {size}")
            reply = json.loads(pending[:size].decode("utf-8"))
            self.assertEqual(reply["jsonrpc"], "2.0")
            replies.append(reply)
            pending = pending[size:]
        return replies

    def assert_rpc_error(self, reply, code, message, ibis_code):
        self.assertNotIn("result", reply)
        error = reply["error"]
        self.assertEqual(
            (error["code"], error["message"], error["data"]["code"]),
            (code, message, ibis_code),
        )

    def test_records_and_unknown_method(self):
        case = json.loads(CASE.read_text(encoding="utf-8"))
        record = case["library"]["objects"][0]["object"]["data"]
        csl = {
            **record["csl"],
            "id": record["id"]["key"],
            "citation-key": record["citation_keys"][0]["value"],
        }
        params = {key: case["request"][key] for key in ("output", "form", "output_locale")}
        params["records"] = [csl]
        replies = self.exchange(request(1, "records", params) + request(2, "example/unsupported"))
        # Match replies by ID. A refusal can arrive while the citation renders.
        self.assertCountEqual([reply["id"] for reply in replies], [1, 2])
        by_id = {reply["id"]: reply for reply in replies}
        self.assertNotIn("error", by_id[1])
        self.assertEqual(by_id[1]["result"]["text"], case["expected"]["data"]["text"])
        self.assert_rpc_error(by_id[2], -32601, "Method not found", "usage")

    def test_check_reports_the_missing_citation(self):
        with tempfile.TemporaryDirectory() as directory:
            # The document reader refuses symlinked paths, including macOS's
            # usual temporary directory alias.
            root = Path(directory).resolve()
            manuscript = root / "invented.md"
            manuscript.write_text(
                "The atlas [@lantern2024] and the missing chart [@unlisted2025].\n",
                encoding="utf-8",
            )
            library = root / "invented.bib"
            library.write_text(
                "@book{lantern2024, title={Invented Lantern Atlas}, author={Vale, Ada}, year={2024}}\n",
                encoding="utf-8",
            )
            (reply,) = self.exchange(
                request(6, "check", {"document": str(manuscript)}), library=library
            )
        self.assertEqual(reply["id"], 6)
        self.assertNotIn("error", reply)
        checked = reply["result"]
        self.assertEqual(checked["outcome"], "checked", checked)
        self.assertIs(checked["complete"], True)
        self.assertEqual((checked["citations"], checked["keys"]), (2, 2))
        (finding,) = checked["findings"]
        self.assertEqual((finding["key"], finding["problem"]), ("unlisted2025", "missing"))
        self.assertEqual((finding["place"]["line"], finding["place"]["column"]), (1, 48))

    def test_search_rejects_zero_limit(self):
        replies = self.exchange(
            request(4, "search", {"query": "synthetic", "limit": 0})
            + request(5, "search", {"query": "synthetic", "limit": 1})
        )
        self.assertCountEqual([reply["id"] for reply in replies], [4, 5])
        by_id = {reply["id"]: reply for reply in replies}
        self.assert_rpc_error(by_id[4], -32602, "Invalid parameters", "bad-input")
        self.assertEqual(by_id[5]["result"]["hits"], [])

    def test_truncated_frame(self):
        # Drop one byte from the payload while keeping its advertised length.
        (reply,) = self.exchange(request(3, "libraries")[:-1], exit_code=3)
        self.assertIsNone(reply["id"])
        self.assert_rpc_error(reply, -32700, "Parse error", "bad-input")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ibis", nargs="?", default="ibis", help="path to the ibis executable")
    StdioProof.ibis = parser.parse_args().ibis
    unittest.main(argv=[__file__], verbosity=2)
