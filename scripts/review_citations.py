"""Seed an invented editor's citation in a disposable gallery profile."""

import http.client
import json
import os
import subprocess
import sys
from pathlib import Path
from queue import Empty, Queue
from threading import Thread

CITED_TITLE = "Lantern gardens and the rhythm of imaginary cities"


def seed_cited(cli, environment, library, app="org.example.WritingDesk", name="Writing Desk"):
    profile = Path(environment["IBIS_CONFIG_DIR"])
    if not (profile / ".ibis-test-profile").is_file():
        raise ValueError("citation history requires a marked test profile")
    # Confirm the delivery on a private connection without touching the clipboard.
    with subprocess.Popen([cli, "__picker_stdio"], env=environment, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as engine:
        replies = Queue()

        def read_replies():
            try:
                while length := http.client.parse_headers(engine.stdout).get("Content-Length"):
                    replies.put(json.loads(engine.stdout.read(int(length))))
            finally:
                replies.put(None)

        Thread(target=read_replies, daemon=True).start()

        def write(value):
            body = json.dumps(value).encode("utf-8")
            engine.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode("ascii") + body)
            engine.stdin.flush()

        def receive():
            try:
                frame = replies.get(timeout=10)
            except Empty:
                raise AssertionError("timed out preparing citation history") from None
            assert frame, "the picker connection ended"
            return frame

        def call(turn, method, **params):
            write(dict(jsonrpc="2.0", id=turn, method=method, params=params))
            reply = receive()
            while reply.get("method") == "ibis/changed":
                reply = receive()
            assert reply.get("id") == turn and "result" in reply, f"the cited fixture was refused in {method}"
            return reply["result"]

        def change(kind):
            while True:
                event = receive()["params"]
                if event["kind"] == kind:
                    return event[kind]

        try:
            call(1, "changes/subscribe")
            opened = call(2, "library/open", app=app, file=str(library), language="en-US", presentation={"target_name": name})
            opening = opened["revision"]
            call(3, "picker/typed", opening=opening, number=1, text="lantern gardens")
            while True:
                scene = change("scene")
                if scene["field"]["typed"] == 1 and not scene.get("searching") and scene.get("main"):
                    break
            assert scene["citation"]["references"][0]["label"] == CITED_TITLE
            call(4, "picker/press", opening=opening, scene=scene["number"], what={"touch": "button", "id": "copy"})
            task = change("task")
            delivery = task["task"]["delivery"]
            assert delivery["action"] == "copy" and "Lindqvist" in delivery["text"], "unexpected citation"
            call(5, "picker/done", id=task["id"], outcome={"outcome": "delivered", "effect": {"outcome": "copied"}})
            engine.stdin.close()
            if engine.wait(timeout=10) != 0:
                raise RuntimeError("the cited fixture could not save the delivery")
        finally:
            if engine.poll() is None:
                engine.kill()


if __name__ == "__main__":
    cli, library = sys.argv[1:]
    seed_cited(cli, os.environ, library)
