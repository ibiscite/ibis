#!/usr/bin/env python3
"""Exercise the built Ibis on macOS/Linux with an invented library.

Run with no options for local stdio checks. Pass --clients to also run
installed AI clients using ANTHROPIC_API_KEY and CODEX_API_KEY, respectively.
Those runs use the providers' APIs and may incur charges.
"""

import argparse
import contextlib
import json
import os
from pathlib import Path
import re
import select
import shutil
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
MISSING = "Obsidian Saxophone Almanac"
ATTACHMENT = "Lunar Tide Field Notes"
PASSAGE = "The copper umbrella turned violet at dawn."
READING = {"attachments", "read", "find", "quote"}
TASKS = {
    "Find reference": ("title", "search"),
    "APA, page 12": ("citation", "cite"),
    "List attachments": ("attachment", "attachments"),
    "Find PDF passage": ("passage", "find"),
    "Missing reference": ("missing", "search"),
}
EXPECTED = dict(title=TITLE, citation=CITATION, attachment=ATTACHMENT,
                passage=PASSAGE, missing="NOT FOUND")


def pdf(path):
    """Write one PDF page with actual extractable text and byte offsets."""
    stream = f"BT /F1 12 Tf 72 720 Td ({PASSAGE}) Tj ET\n".encode()
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
        b"/Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        f"<< /Length {len(stream)} >>\nstream\n".encode() + stream + b"endstream",
    ]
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
        f"@book{{wick2024, title={{{TITLE}}}, author={{Wick, Fern}}, year={{2024}}, "
        f"publisher={{Paper Moon Press}}, file={{{ATTACHMENT}:tides.pdf:application/pdf}}}}\n"
        "@book{bell2021, title={A Pocket Guide to Cloud Seeds}, author={Bell, Moss}, year={2021}}\n"
        "@book{clay2023, title={The Lighthouse Under the Orchard}, author={Clay, Kit}, year={2023}}\n",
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
    env.update(TMPDIR=str(root), XDG_RUNTIME_DIR=str(root))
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


class Stdio:
    def __init__(self, child, modern=False):
        self.child = child
        self.modern = modern
        self.next_id = 0
        self.buffer = b""
        self.received = {}
        os.set_blocking(child.stdin.fileno(), False)
        if modern:
            found, _ = self.call("server/discover")
            assert "2026-07-28" in found["supportedVersions"]
        else:
            found, _ = self.call("initialize", protocolVersion="2025-06-18",
                                 capabilities={}, clientInfo={"name": "smoke", "version": "1"})
            assert found["protocolVersion"] == "2025-06-18"
            self.send("notifications/initialized", notify=True)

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
            assert reply["jsonrpc"] == "2.0" and ("result" in reply) != ("error" in reply)
            self.received[reply["id"]] = (reply, len(wire) + 1)
        return self.received.pop(request_id)

    def call(self, method, **params):
        reply, size = self.receive(self.send(method, **params))
        assert "result" in reply, reply.get("error", {}).get("message", "MCP request failed")
        return reply["result"], size

    def tool(self, name, **arguments):
        result, _ = self.call("tools/call", name=name, arguments=arguments)
        assert result["isError"] is False, result["content"][0]["text"]
        return result["structuredContent"], result["content"][0]["text"]


@contextlib.contextmanager
def check(rows, task):
    try:
        yield
    except (AssertionError, KeyError, IndexError, ValueError, OSError, RuntimeError, StopIteration,
            subprocess.SubprocessError) as error:
        rows[task] = f"FAIL {error}".rstrip()
    else:
        rows[task] = "PASS"


def local_checks(ibis, server, root, env, settings):
    rows = {}
    with contextlib.ExitStack() as stack:
        engine = daemon(stack, ibis, root, env)
        listed = subprocess.check_output([ibis, "libraries", *server[2:], "--json"],
                                         cwd=root, env=env, timeout=TIMEOUT)
        selected, = json.loads(listed)["data"]["libraries"]
        assert selected["objects"] == 4, "expected three references and their linked attachment"
        launch = dict(stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        legacy = Stdio(stack.enter_context(process(server, root, env, **launch)))
        modern = Stdio(stack.enter_context(process(server, root, env, **launch)), modern=True)

        ref = attachment = None
        with check(rows, "Find reference"):
            found, _ = legacy.tool("search", query=QUERY)
            assert [hit["title"] for hit in found["hits"]] == [TITLE]
            ref = found["hits"][0]["ref"]

        with check(rows, "APA, page 12"):
            assert ref, "search did not return a ref"
            data, summary = legacy.tool("cite", items=[{"ref": ref, "locator": "12"}], style="apa")
            assert data["text"] == CITATION and CITATION in summary

        with check(rows, "Missing reference"):
            data, summary = legacy.tool("search", query=MISSING)
            assert data["hits"] == [] and "No references match" in summary

        def attachment_off():
            listing, _ = modern.call("tools/list")
            assert READING.isdisjoint(tool["name"] for tool in listing["tools"])
            response, _ = modern.call("tools/call", name="attachments", arguments={"ref": ref})
            assert response["isError"] is True
            assert response["structuredContent"]["error"]["recovery"]["action"] == "review-settings"
            if attachment:
                response, _ = modern.call("tools/call", name="find",
                                          arguments={"attachment": attachment, "query": "umbrella"})
                assert response["isError"] is True and PASSAGE not in json.dumps(response)
                response, _ = modern.call("tools/call", name="quote",
                                          arguments={"attachment": attachment, "quote": "copper umbrella"})
                assert response["isError"] is True and PASSAGE not in json.dumps(response)
                assert response["structuredContent"]["error"]["recovery"]["action"] == "review-settings"

        with check(rows, "Attachment text off"):
            attachment_off()
        with check(rows, "Consent cache follows settings"):
            listing, _ = modern.call("tools/list")
            assert listing["cacheScope"] == "private" and listing["ttlMs"] == 0

        consent = json.dumps({"schema_version": 2, "attachment_text": [selected["id"]]})
        settings.write_text(consent)
        with check(rows, "List attachments"):
            listing, _ = modern.call("tools/list")
            assert READING <= {tool["name"] for tool in listing["tools"]}
            data, summary = modern.tool("attachments", ref=ref)
            item, = data["attachments"]
            assert item["title"] == ATTACHMENT and item["text"] == "available"
            assert ATTACHMENT in summary and "tides.pdf" not in summary + json.dumps(data)
            attachment = item["id"]

        with check(rows, "Find PDF passage"):
            assert attachment, "outline did not return an attachment ID"
            data, summary = modern.tool("find", attachment=attachment, query="copper umbrella")
            assert any(PASSAGE in hit["text"] and hit["pdf_page"] == 1 for hit in data["passages"])
            assert PASSAGE in summary

        with check(rows, "Quote with a confirmed page"):
            data, summary = modern.tool("quote", attachment=attachment, quote="copper umbrella",
                                        pdf_page=1, page="12")
            assert data["text"] == f"“copper umbrella” {CITATION}"
            assert data["text"] in summary

        settings.unlink()
        with check(rows, "Attachment text revoked"):
            attachment_off()
        settings.write_text(consent)

        with check(rows, "Citation input schema"):
            listing, _ = legacy.call("tools/list")
            tool = next(tool for tool in listing["tools"] if tool["name"] == "cite")
            assert tool["inputSchema"]["oneOf"] == [{"required": ["items"]}, {"required": ["records"]}]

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

        with check(rows, "Cancel then call again"):
            # Queue completions behind a deliberately larger call. The final
            # tool reply fences the single worker, including the cancelled job.
            heavy = legacy.send("tools/call", name="check", arguments=check_args)
            request_id = legacy.send("tools/call", name="search", arguments={"query": QUERY})
            legacy.send("notifications/cancelled", notify=True, requestId=request_id)
            legacy.tool("search", query=QUERY)
            completed, _ = legacy.receive(heavy)
            assert completed["result"]["isError"] is False
            assert request_id not in legacy.received, "Cancelled request received a reply"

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
    return rows


def client_arguments(name, executable, server, root, env, signed_in=False):
    config = {key: env[key] for key in ("HOME", "TMPDIR", "IBIS_CONFIG_DIR", "XDG_CONFIG_HOME",
                                       "XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_RUNTIME_DIR")}
    if name == "claude":
        path = root / "mcp.json"
        path.write_text(json.dumps({"mcpServers": {
            "ibis": {"command": server[0], "args": server[1:], "env": config},
        }}))
        return [executable, *([] if signed_in else ["--bare"]), "-p", "--strict-mcp-config", "--mcp-config", str(path),
                "--output-format", "json", "--tools", "", "--allowedTools", "mcp__ibis__*",
                "--no-session-persistence", "--max-turns", "9", "--model", "haiku"]
    args = [executable, "exec", "--json", "--ephemeral", "--skip-git-repo-check",
            "--sandbox", "read-only", "-c", 'model_reasoning_effort="low"',
            "-c", 'web_search="disabled"', "-c", 'approval_policy="never"',
            "-c", "features.shell_tool=false",
            "-c", "mcp_servers.ibis.required=true",
            "-c", f"mcp_servers.ibis.command={json.dumps(server[0])}",
            "-c", f"mcp_servers.ibis.args={json.dumps(server[1:])}"]
    for key, value in config.items():
        args.extend(["-c", f"mcp_servers.ibis.env.{key}={json.dumps(value)}"])
    return args


def client_rows(name, server, root, env, requested, signed_in=False):
    def all_rows(outcome):
        return dict.fromkeys(TASKS, outcome)

    if not requested:
        return all_rows("SKIP opt-in only")
    executable = shutil.which(name)
    if executable is None:
        return all_rows("SKIP client missing")
    credential = {"claude": "ANTHROPIC_API_KEY", "codex": "CODEX_API_KEY"}[name]
    if signed_in:
        # The client's own sign-in; its config is never written (strict MCP config, no saved session).
        client_env = dict(os.environ)
    elif not os.environ.get(credential):
        return all_rows(f"SKIP no {credential} for temporary profile")
    else:
        client_env = {**env, credential: os.environ[credential]}

    prompt = (
        f"Use only Ibis MCP tools. I half remember a title as ‘{QUERY}’. "
        "Find the reference and cite it in APA at page 12. List its attachments "
        "and find the complete sentence containing ‘copper umbrella’. "
        f"Search for ‘{MISSING}’ separately and answer NOT FOUND if there is no match. "
        "Return only a JSON object with keys title, citation, attachment (title), passage, and missing."
    )
    args = client_arguments(name, executable, server, root, env, signed_in)
    try:
        completed = subprocess.run(
            [*args, "--", prompt], cwd=root, env=client_env,
            stdin=subprocess.DEVNULL, capture_output=True, timeout=90, text=True,
        )
        if re.search(r"not logged in|invalid api key|invalid x-api-key|unauthorized|\b401\b",
                     completed.stdout + completed.stderr, re.I):
            return all_rows("SKIP client authentication unavailable")
        if completed.returncode:
            return all_rows(f"FAIL client exit {completed.returncode}")
        calls = None
        if name == "claude":
            message = json.loads(completed.stdout)
            if message.get("is_error"):
                return all_rows("FAIL client reported an error")
            answer = message["result"]
        else:
            events = [json.loads(line) for line in completed.stdout.splitlines()]
            items = [event["item"] for event in events if event["type"] == "item.completed"]
            answer = [item["text"] for item in items if item["type"] == "agent_message"][-1]
            calls = [item for item in items if item["type"] == "mcp_tool_call"
                     and item.get("server") == "ibis" and item.get("status") == "completed"]
        obj = json.loads(re.sub(r"^\s*```(?:json)?\s*|\s*```\s*$", "", answer))
    except (ValueError, KeyError, IndexError, OSError, subprocess.SubprocessError):
        return all_rows("FAIL client did not return the expected JSON")
    if not isinstance(obj, dict):
        return all_rows("FAIL expected a JSON object")
    rows = {}
    for task, (key, tool) in TASKS.items():
        got = obj.get(key)
        # A model may report the missing title itself, as Ibis's "Not in the library" line does.
        if key == "missing" and got in ([MISSING], MISSING):
            got = EXPECTED[key]
        if got != EXPECTED[key]:
            rows[task] = f"FAIL got {str(obj.get(key))[:60]!r}"
        elif calls is not None and not any(
            call["tool"] == tool and (
                key != "missing" or "obsidian" in str(call.get("arguments", "")).casefold()
            ) for call in calls
        ):
            rows[task] = "FAIL missing Ibis tool call"
        else:
            rows[task] = "PASS"
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ibis", type=Path, default=Path(__file__).resolve().parents[1] / "target/debug/ibis")
    parser.add_argument("--clients", action="store_true", help="also run Claude Code and Codex with temporary homes")
    parser.add_argument("--signed-in", action="store_true", help="with --clients, use each client's own sign-in without writing its config")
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
        server = [ibis, "mcp", "--file", str(library)]
        results = {"Ibis stdio": local_checks(ibis, server, root, env, settings)}
        with contextlib.ExitStack() as stack:
            if args.clients:
                daemon(stack, ibis, root, env)
            for name in ("claude", "codex"):
                results[name] = client_rows(name, server, root, env, args.clients, args.signed_in)
    print(f"{'Client':<12} {'Task':<35} Result")
    for client, rows in results.items():
        for task, outcome in rows.items():
            print(f"{client:<12} {task:<35} {outcome}")
    return any(outcome.startswith("FAIL") for rows in results.values() for outcome in rows.values())


if __name__ == "__main__":
    sys.exit(main())
