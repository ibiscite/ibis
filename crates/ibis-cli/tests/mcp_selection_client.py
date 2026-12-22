"""Check selected references through the real `ibis mcp` process with Python 3.

Run with a built or installed executable: python3 mcp_selection_client.py /path/to/ibis
"""

import argparse
import itertools
import json
import os
import queue
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path


PROTOCOL = "2026-07-28"
QUERY = "invented lantern"
LOWERCASE_HARBOR = (
    "@book{harbor2024, title={Invented lantern chart}, author={Reed, Ada}, year={2025}}\n"
)


class McpSelectionProof(unittest.TestCase):
    def tool(self, name, arguments):
        request_id = next(self.ids)
        request = {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": arguments,
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": PROTOCOL,
                    "io.modelcontextprotocol/clientCapabilities": {},
                },
            },
        }
        self.child.stdin.write(json.dumps(request).encode("utf-8") + b"\n")
        self.child.stdin.flush()
        line = self.replies.get(timeout=15)
        self.assertIsNotNone(line, f"MCP exited before answering {name}")
        reply = json.loads(line.decode("utf-8"))
        self.assertEqual((reply["jsonrpc"], reply["id"]), ("2.0", request_id))
        self.assertNotIn("error", reply)
        return reply["result"]

    def answer(self, result):
        self.assertIs(result["isError"], False, result)
        return result["structuredContent"]

    def assert_refusal(self, result, code, action):
        self.assertIs(result["isError"], True, result)
        data = result["structuredContent"]
        self.assertNotIn("text", data)
        self.assertEqual(
            (data["error"]["code"], data["error"]["recovery"]["action"]), (code, action)
        )

    def search(self):
        data = self.answer(self.tool("search", {"query": QUERY}))
        self.assertTrue(data["complete"])
        return {hit["title"]: hit["ref"] for hit in data["hits"]}

    def cite(self, ref, **output):
        return self.tool("cite", {"items": [{"ref": ref}], **output})

    def check_selection(self, bib):
        expected = {
            "Invented lantern atlas": "(Vale, 2024)",
            "Invented lantern manual": "(Fen, 2023)",
            "Invented lantern almanac": "(Wren, 2022)",
            "Invented lantern survey": "(Pike, 2024)",
            "Invented lantern chart": "(Reed, 2025)",
        }
        refs = self.search()
        self.assertEqual(refs.keys(), expected.keys())
        self.assertEqual(len(set(refs.values())), len(expected))
        for title, citation in expected.items():
            self.assertEqual(self.answer(self.cite(refs[title], style="apa"))["text"], citation)

        upper = refs["Invented lantern survey"]
        lower = refs["Invented lantern chart"]
        self.assertRegex(upper, r"\AHarbor2024#[0-9a-f]{8}\Z")
        self.assertRegex(lower, r"\Aharbor2024#[0-9a-f]{8}\Z")
        self.assert_refusal(
            self.cite(f"harbor2024#{upper.rsplit('#', 1)[1]}", style="apa"),
            "invalid-stale-reference", "search-references",
        )

        self.assert_refusal(
            self.cite(refs["Invented lantern atlas"], format="pandoc"), "missing-key", "choose-style"
        )
        self.assert_refusal(self.cite("shared2026", style="apa"), "ambiguous-key", "search-references")

        # Wait for the changed title to appear through public search before
        # testing the stale ref. An arbitrary sleep cannot establish refresh.
        replacement = bib.with_name("replacement.bib")
        changed = "Invented lantern index"
        replacement.write_text(
            f"@book{{shared2026, title={{{changed}}}, author={{Moss, Bo}}, year={{2025}}}}\n"
            + LOWERCASE_HARBOR,
            encoding="utf-8",
        )
        replacement.replace(bib)
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            current = self.search()
            if changed in current:
                break
            time.sleep(0.05)
        else:
            self.fail("MCP search did not see the replaced library file")

        self.assert_refusal(
            self.cite(refs["Invented lantern almanac"], style="apa"),
            "invalid-stale-reference", "search-references",
        )
        self.assertEqual(self.answer(self.cite(current[changed], style="apa"))["text"], "(Moss, 2025)")

    def test_search_and_cite_checked_records(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            csl = root / "north.json"
            records = [
                {
                    "id": "atlas",
                    "type": "book",
                    "title": "Invented lantern atlas",
                    "author": [{"family": "Vale", "given": "Ada"}],
                    "issued": {"date-parts": [[2024]]},
                },
                {
                    "id": "manual",
                    "type": "book",
                    "title": "Invented lantern manual",
                    "citation-key": "shared2026",
                    "author": [{"family": "Fen", "given": "Ola"}],
                    "issued": {"date-parts": [[2023]]},
                },
                {
                    "id": "survey",
                    "type": "book",
                    "title": "Invented lantern survey",
                    "citation-key": "Harbor2024",
                    "author": [{"family": "Pike", "given": "Ava"}],
                    "issued": {"date-parts": [[2024]]},
                },
            ]
            csl.write_text(json.dumps(records), encoding="utf-8")
            bib = root / "south.bib"
            bib.write_text(
                "@book{shared2026, title={Invented lantern almanac}, author={Wren, Ada}, year={2022}}\n"
                + LOWERCASE_HARBOR,
                encoding="utf-8",
            )
            with subprocess.Popen(
                [self.ibis, "mcp", "--file", str(csl), "--file", str(bib)],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                env={
                    **os.environ,
                    "HOME": str(root),
                    "USERPROFILE": str(root),
                    "APPDATA": str(root),
                    # Without a Windows cache, MCP serves in the child and
                    # releases the fixture as soon as the client exits.
                    "LOCALAPPDATA": "" if os.name == "nt" else str(root),
                    "XDG_CONFIG_HOME": str(root),
                    "XDG_CACHE_HOME": str(root),
                    "XDG_DATA_HOME": str(root),
                    "XDG_RUNTIME_DIR": str(root),
                    "IBIS_CONFIG_DIR": str(root / "config"),
                    "IBIS_TEST_PROFILE": "1",
                },
            ) as self.child:
                self.ids = itertools.count(1)
                self.replies = queue.Queue()

                def read_replies():
                    for line in self.child.stdout:
                        self.replies.put(line)
                    self.replies.put(None)

                reader = threading.Thread(target=read_replies, daemon=True)
                reader.start()
                try:
                    self.check_selection(bib)
                    self.child.stdin.close()
                    self.assertEqual(self.child.wait(timeout=15), 0)
                finally:
                    if self.child.poll() is None:
                        self.child.kill()
                    reader.join(timeout=5)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ibis", nargs="?", default="ibis", help="path to the ibis executable")
    McpSelectionProof.ibis = parser.parse_args().ibis
    unittest.main(argv=[__file__], verbosity=2)
