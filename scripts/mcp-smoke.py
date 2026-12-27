#!/usr/bin/env python3
"""Exercise the built Ibis on macOS/Linux with an invented library.

Use --clients to replay the same tools through the installed Codex app server.
Only temporary profiles are used. No sign-in, provider key or model turn.
"""

import argparse
import contextlib
import json
import os
from pathlib import Path
import select
import signal
import socket
import subprocess
import sys
import tempfile
import time

TIMEOUT = 20
QUERY = "teacup tides"
TITLE = "Measuring Teacup Tides on the Moon"
CITATION = "(Wick, 2024, p. 12)"
ATTACHMENT = "Lunar Tide Field Notes"
PASSAGE = "The copper umbrella turned violet at dawn."
MEASUREMENTS = ("At dawn the tank held 30 litres.", "By dusk the level fell 30 percent.")


def pdf(path, pages=(PASSAGE, *MEASUREMENTS)):
    """Write invented PDF pages with extractable text and no printed labels."""
    kids = " ".join(f"{4 + 2 * index} 0 R" for index in range(len(pages)))
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        f"<< /Type /Pages /Count {len(pages)} /Kids [{kids}] >>".encode(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    for text in pages:
        stream = f"BT /F1 12 Tf 72 720 Td ({text}) Tj ET\n".encode()
        objects.extend([
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
            b"/Resources << /Font << /F1 3 0 R >> >> "
            + f"/Contents {len(objects) + 2} 0 R >>".encode(),
            f"<< /Length {len(stream)} >>\nstream\n".encode() + stream + b"endstream",
        ])
    data = bytearray(b"%PDF-1.4\n")
    offsets = []
    for number, body in enumerate(objects, 1):
        offsets.append(len(data))
        data.extend(f"{number} 0 obj\n".encode() + body + b"\nendobj\n")
    start = len(data)
    data.extend(f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode())
    for offset in offsets:
        data.extend(f"{offset:010d} 00000 n \n".encode())
    data.extend(f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R >>\n"
                f"startxref\n{start}\n%%EOF\n".encode())
    path.write_bytes(data)


def fixture(root):
    library = root / "invented.bib"
    library.write_text(
        f"@article{{wick2024, title={{{TITLE}}}, author={{Wick, Fern}}, year={{2024}}, "
        f"journal={{Journal of Invented Tides}}, file={{{ATTACHMENT}:tides.pdf:application/pdf}}}}\n",
        encoding="utf-8",
    )
    pdf(root / "tides.pdf")
    return library


def isolated_env(root):
    env = {name: os.environ[name] for name in ("PATH", "LANG", "LC_ALL") if name in os.environ}
    for name, folder in {
        "HOME": "home", "XDG_CONFIG_HOME": "config", "XDG_CACHE_HOME": "cache",
        "XDG_DATA_HOME": "data", "XDG_STATE_HOME": "state", "IBIS_CONFIG_DIR": "settings",
        "CLAUDE_CONFIG_DIR": "claude", "CODEX_HOME": "codex",
    }.items():
        directory = root / folder
        directory.mkdir()
        env[name] = str(directory)
    (root / "settings/.ibis-test-profile").touch(exist_ok=False)
    env.update(TMPDIR=str(root), XDG_RUNTIME_DIR=str(root), IBIS_TEST_PROFILE="1")
    return env


@contextlib.contextmanager
def process(command, root, env, **kwargs):
    child = subprocess.Popen(command, cwd=root, env=env, **kwargs)
    try:
        yield child
    finally:
        if child.poll() is None:
            child.kill()
        child.wait(timeout=TIMEOUT)
        for stream in (child.stdin, child.stdout):
            if stream is not None:
                stream.close()


def daemon(stack, ibis, root, env):
    child = stack.enter_context(process(
        [ibis, "daemon"], root, env, stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    ))
    deadline = time.monotonic() + TIMEOUT
    while child.poll() is None and time.monotonic() < deadline:
        for endpoint in root.glob("ibis*/*.sock"):
            with socket.socket(socket.AF_UNIX) as probe:
                try:
                    probe.connect(str(endpoint))
                except (FileNotFoundError, ConnectionRefusedError):
                    continue
                return child
        time.sleep(0.02)
    raise RuntimeError("Private Ibis daemon did not start")


class Rpc:
    def __init__(self, child):
        self.child = child
        self.modern = False
        self.next_id = 0
        self.buffer = b""
        self.received = {}
        os.set_blocking(child.stdin.fileno(), False)

    def send(self, method, notify=False, **params):
        message = {"jsonrpc": "2.0", "method": method, "params": params}
        if self.modern:
            params.setdefault("_meta", {}).update({
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
            })
        if not notify:
            self.next_id += 1
            message["id"] = self.next_id
        remaining = memoryview(json.dumps(message).encode() + b"\n")
        fd = self.child.stdin.fileno()
        deadline = time.monotonic() + TIMEOUT
        while remaining:
            _, writable, _ = select.select([], [fd], [], max(0, deadline - time.monotonic()))
            if not writable:
                raise TimeoutError("MCP server stopped reading stdin")
            remaining = remaining[os.write(fd, remaining):]
        return self.next_id

    def receive(self, request_id):
        deadline = time.monotonic() + TIMEOUT
        while request_id not in self.received:
            wire, newline, rest = self.buffer.partition(b"\n")
            if not newline:
                fd = self.child.stdout.fileno()
                readable, _, _ = select.select([fd], [], [], max(0, deadline - time.monotonic()))
                if not readable:
                    raise TimeoutError(f"No MCP reply for request {request_id}")
                chunk = os.read(fd, 65536)
                assert chunk, "MCP stdout closed before the reply"
                self.buffer += chunk
                continue
            self.buffer = rest
            reply = json.loads(wire)
            if isinstance(self, Stdio):
                assert reply.get("jsonrpc") == "2.0"
            if "id" not in reply and "method" in reply:
                continue
            assert ("result" in reply) != ("error" in reply)
            self.received[reply["id"]] = (reply, len(wire) + 1)
        return self.received.pop(request_id)

    def call(self, method, **params):
        reply, size = self.receive(self.send(method, **params))
        assert "result" in reply, reply.get("error", {}).get("message", "MCP request failed")
        return reply["result"], size

    def tool(self, name, **arguments):
        result = self.invoke(name, arguments)
        assert result["isError"] is False, result["content"][0]["text"]
        return result["structuredContent"], result["content"][0]["text"]


class Stdio(Rpc):
    def __init__(self, child, modern=False):
        super().__init__(child)
        self.modern = modern
        if modern:
            found, _ = self.call("server/discover")
            assert "2026-07-28" in found["supportedVersions"]
        else:
            found, _ = self.call("initialize", protocolVersion="2025-06-18",
                                 capabilities={}, clientInfo={"name": "smoke", "version": "1"})
            assert found["protocolVersion"] == "2025-06-18"
            self.send("notifications/initialized", notify=True)

    def invoke(self, name, arguments):
        return self.call("tools/call", name=name, arguments=arguments)[0]


class Codex(Rpc):
    def __init__(self, stack, server, root, env):
        command = ["codex", "app-server", "-c", "mcp_servers.ibis.required=true",
                   "-c", f"mcp_servers.ibis.command={json.dumps(server[0])}",
                   "-c", f"mcp_servers.ibis.args={json.dumps(server[1:])}"]
        for key, value in env.items():
            if key != "PATH":
                command.extend(["-c", f"mcp_servers.ibis.env.{key}={json.dumps(value)}"])
        super().__init__(stack.enter_context(process(
            command, root, env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        )))
        self.call("initialize", clientInfo={"name": "ibis-smoke", "version": "1"},
                  capabilities={"experimentalApi": True})
        self.send("initialized", notify=True)
        started, _ = self.call("thread/start", approvalPolicy="never", sandbox="read-only", ephemeral=True)
        self.thread = started["thread"]["id"]
        status, _ = self.call("mcpServerStatus/list", threadId=self.thread)
        assert any(row["name"] == "ibis" and "quote" in row["tools"] for row in status["data"])

    def invoke(self, name, arguments):
        return self.call("mcpServer/tool/call", threadId=self.thread, server="ibis",
                         tool=name, arguments=arguments)[0]


@contextlib.contextmanager
def check(rows, task):
    try:
        yield
    except (AssertionError, KeyError, IndexError, ValueError, OSError, RuntimeError, StopIteration,
            subprocess.SubprocessError) as error:
        rows[task] = f"FAIL {error}".rstrip()
    else:
        rows[task] = "PASS"


def evidence_table(client, attachment):
    """The number alone is ambiguous. Reopen each row and check the complete observation."""
    found, _ = client.tool("find", attachment=attachment, query="30")
    assert found["complete"] and not found.get("notice")
    assert [p["pdf_page"] for p in found["passages"]] == [2, 3]
    rows = []
    for passage, sentence in zip(found["passages"], MEASUREMENTS, strict=True):
        page = passage["pdf_page"]
        data, _ = client.tool("read", attachment=attachment, first_page=page, last_page=page)
        source, = data["pages"]
        assert source["pdf_page"] == page and sentence in source["text"]
        quote, _ = client.tool("quote", attachment=attachment, pdf_page=page, quote=sentence)
        assert quote["quote"] == sentence and quote["pdf_page"] == page
        assert quote["cite_page"] is None and quote["text"] is None
        rows.append(dict(attachment=attachment, pdf_page=page, quote=quote["quote"]))
    for row, other in zip(json.loads(json.dumps(rows)), reversed(rows), strict=True):
        reopened, _ = client.tool("quote", **row)
        assert reopened["quote"] == row["quote"] and reopened["pdf_page"] == row["pdf_page"]
        wrong = client.invoke("quote", {**row, "pdf_page": other["pdf_page"]})
        assert wrong["isError"], "Accepted the right number on the wrong page"
    return rows


def exercise(client, settings, library, title):
    rows = {}
    before = library.read_bytes()
    with check(rows, "Search and cite the checked ref"):
        found, _ = client.tool("search", query=QUERY)
        hit, = found["hits"]
        assert hit["title"] == TITLE and found["provenance"]
        data, _ = client.tool("cite", items=[{"ref": hit["ref"], "locator": "12"}], style="apa")
        assert data["text"] == CITATION
    if rows["Search and cite the checked ref"] != "PASS":
        return rows
    with check(rows, "Quote the confirmed printed page"):
        data, summary = client.tool("attachments", ref=hit["ref"])
        item, = data["attachments"]
        assert item["title"] == ATTACHMENT and "tides.pdf" not in summary + json.dumps(data)
        found, _ = client.tool("find", attachment=item["id"], query="copper umbrella")
        match, = found["passages"]
        assert PASSAGE in match["text"]
        data, summary = client.tool("quote", attachment=item["id"], quote=match["quote"],
                                    pdf_page=match["pdf_page"], page="12")
        assert data["text"] == f"“copper umbrella” {CITATION}" and data["text"] in summary
    if rows["Quote the confirmed printed page"] != "PASS":
        return rows
    evidence = []
    with check(rows, "Reopen both rows with distinct units"):
        evidence = evidence_table(client, item["id"])
    settings.write_text(json.dumps({"schema_version": 2, "online_actions": False}))
    with check(rows, "Refuse the PDF after revocation"):
        reply = client.invoke("attachment_file", {"attachment": item["id"]})
        assert reply["isError"] and reply["structuredContent"]["error"]["code"] == "invalid-attachment-text"
        assert len(reply["content"]) == 1 and PASSAGE not in json.dumps(reply)
        for row in evidence:
            denied = client.invoke("quote", row)
            assert denied["isError"] and row["quote"] not in json.dumps(denied)
    with check(rows, "Propose and await review"):
        data, _ = client.tool("add_reference", fields={"type": "book", "title": title})
        assert data["status"] == "pending" and "key" not in data and data["title"] == title
        history, _ = client.tool("additions")
        assert any(row["addition"] == data["addition"] and row["status"] == "pending"
                   for row in history["additions"])
        assert library.read_bytes() == before
    return rows


def local_checks(ibis, library, root, env, settings, clients, standalone):
    results = {}
    with contextlib.ExitStack() as stack:
        if not standalone:
            engine = daemon(stack, ibis, root, env)
        server = [ibis, "mcp", "--file", str(library), "--settings-client", "codex"]
        listed = subprocess.check_output([ibis, "libraries", "--file", str(library), "--json"],
                                         cwd=root, env=env, timeout=TIMEOUT)
        selected, = json.loads(listed)["data"]["libraries"]
        consent = json.dumps({"schema_version": 2, "attachment_text": [selected["id"]], "online_actions": False})
        launch = dict(stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        settings.write_text(consent)
        modern = Stdio(stack.enter_context(process(server, root, env, **launch)), modern=True)
        rows = exercise(modern, settings, library, "Invented violet moons")
        results["Ibis stdio"] = rows
        # A build with only the underlying tools can pass the row checks.
        # Require the published prompt too, even with file reading turned off.
        with check(rows, "Discover and request the evidence table after revocation"):
            settings.write_text(json.dumps({"schema_version": 2, "online_actions": False}))
            prompts, _ = modern.call("prompts/list")
            assert "evidence-table" in {p["name"] for p in prompts["prompts"]}, "Missing evidence-table prompt"
            arguments = {"question": 'Compare both observations of "30".', "sources": "wick2024"}
            prompt, _ = modern.call("prompts/get", name="evidence-table", arguments=arguments)
            message, = prompt["messages"]
            text = message["content"]["text"]
            assert message["role"] == "user" and json.loads(text.splitlines()[1]) == arguments
            assert all(term in text for term in ("unit", "quote", "pdf_page", "cite_page", "unverified"))
            assert "tides.pdf" not in text and not any(sentence in text for sentence in MEASUREMENTS)
        if clients:
            settings.write_text(consent)
            codex = Codex(stack, server, root, env)
            results["Codex"] = exercise(codex, settings, library, "Invented copper satellites")

        manuscript = "\n\n".join(f"See [@invented{index:03d}{'x' * 88}]." for index in range(200))
        check_args = {"kind": "markdown", "text": manuscript}
        with check(rows, "Large result and advertised limit"):
            listing, _ = modern.call("tools/list")
            tool = next(tool for tool in listing["tools"] if tool["name"] == "check")
            assert tool["inputSchema"]["type"] == tool["outputSchema"]["type"] == "object"
            bound = tool["_meta"]["anthropic/maxResultSizeChars"]
            result, size = modern.call("tools/call", name="check", arguments=check_args)
            assert not result["isError"] and len(result["structuredContent"]["findings"]) == 200
            assert 50_000 < size <= bound, f"{size} bytes against advertised {bound}"

        with check(rows, "Flag the replaced source on replay"):
            settings.write_text(consent)
            hits, _ = modern.tool("search", query=QUERY)
            source, _ = modern.tool("attachments", ref=hits["hits"][0]["ref"])
            attachment, = source["attachments"]
            row = dict(attachment=attachment["id"], pdf_page=2, quote=MEASUREMENTS[0])
            checked, _ = modern.tool("quote", **row)
            assert checked["quote"] == row["quote"]
            # Same page and same words, different file. The old row must go stale.
            pdf(root / "replacement.pdf", ("A revised field report.", *MEASUREMENTS))
            (root / "replacement.pdf").replace(root / "tides.pdf")
            stale = modern.invoke("quote", row)
            assert stale["isError"] and row["quote"] not in json.dumps(stale)

        if standalone:
            return results
        legacy = Stdio(stack.enter_context(process(server, root, env, **launch)))

        def fence_relay(client):
            # The relay reads one full request before reading the next. Writing
            # past the stdin pipe capacity proves prior requests reached it.
            client.send("tools/list", _meta={"smoke/padding": "x" * (512 * 1024)})

        with check(rows, "Stdio server killed mid-call"):
            engine.send_signal(signal.SIGSTOP)
            os.waitpid(engine.pid, os.WUNTRACED)
            try:
                modern.send("tools/call", name="search", arguments={"query": QUERY})
                fence_relay(modern)
                modern.child.kill()
                modern.child.wait(timeout=TIMEOUT)
            finally:
                engine.send_signal(signal.SIGCONT)
            reopened = Stdio(stack.enter_context(process(server, root, env, **launch)), modern=True)
            data, _ = reopened.tool("search", query=QUERY)
            assert data["hits"][0]["title"] == TITLE
            reopened.child.stdin.close()
            assert reopened.child.wait(timeout=TIMEOUT) == 0, "MCP server failed to shut down on EOF"

        with check(rows, "Daemon killed mid-call"):
            engine.send_signal(signal.SIGSTOP)
            os.waitpid(engine.pid, os.WUNTRACED)
            try:
                call = legacy.send("tools/call", name="search", arguments={"query": QUERY})
                malformed = legacy.send("notifications/cancelled", requestId=call)
                fence_relay(legacy)
            finally:
                engine.kill()
                engine.wait(timeout=TIMEOUT)
            interrupted, _ = legacy.receive(call)
            rejected, _ = legacy.receive(malformed)
            daemon(stack, ibis, root, env)
            data, _ = legacy.tool("search", query=QUERY)
            assert data["hits"][0]["title"] == TITLE
            assert "Retry a read-only call" in interrupted["error"]["message"]
            assert "error" in rejected
            legacy.child.stdin.close()
            assert legacy.child.wait(timeout=TIMEOUT) == 0, "MCP server failed to shut down on EOF"
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ibis", type=Path, default=Path(__file__).resolve().parents[1] / "target/debug/ibis")
    parser.add_argument("--clients", action="store_true", help="also run Codex with a temporary home")
    parser.add_argument("--standalone", action="store_true", help="Linux only, run without the daemon")
    args = parser.parse_args()
    ibis = str(args.ibis.resolve())
    if not os.access(ibis, os.X_OK):
        parser.error("build ibis first or pass --ibis")
    with tempfile.TemporaryDirectory(prefix="ibis-mcp-", dir="/private/tmp" if sys.platform == "darwin" else None) as tmp:
        root = Path(tmp)
        env = isolated_env(root)
        library = fixture(root)
        profile = "com.ibiscite.ibis.native" if sys.platform == "darwin" else "com.ibiscite.ibis.nightly"
        settings = Path(env["IBIS_CONFIG_DIR"]) / profile / "settings.json"
        settings.parent.mkdir()
        if args.standalone:
            if not sys.platform.startswith("linux"):
                parser.error("--standalone requires Linux")
            env.pop("XDG_RUNTIME_DIR")
        results = local_checks(ibis, library, root, env, settings, args.clients, args.standalone)
    print(f"{'Client':<12} {'Task':<35} Result")
    for client, rows in results.items():
        for task, outcome in rows.items():
            print(f"{client:<12} {task:<35} {outcome}")
    return any(outcome.startswith("FAIL") for rows in results.values() for outcome in rows.values())


if __name__ == "__main__":
    sys.exit(main())
