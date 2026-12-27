// SPDX-License-Identifier: MIT
// For tests: one running `ibis serve` answers what `call` in client.mjs starts a process for each time.
import { spawn } from "node:child_process";
import { WordActionError } from "./client.mjs";

export function served(command, options) {
  const waiting = new Map();
  let child, asked = 0, rest = Buffer.alloc(0);

  function start() {
    child = spawn(command, ["serve", "--stdio", ...options], { stdio: ["pipe", "pipe", "inherit"] });
    child.stdin.on("error", () => {}); // An early exit is reported below.
    child.stdout.on("data", (bytes) => {
      rest = Buffer.concat([rest, bytes]);
      for (let head; (head = rest.indexOf("\r\n\r\n")) >= 0;) {
        const end = head + 4 + Number(/Content-Length: (\d+)/i.exec(rest.subarray(0, head))[1]);
        if (rest.length < end) return;
        const answer = JSON.parse(rest.subarray(head + 4, end));
        rest = rest.subarray(end);
        // A frame rejected before parsing has no request id. None of the
        // pending calls can safely claim that reply.
        if (!waiting.has(answer.id)) {
          for (const { reject } of waiting.values()) reject(new WordActionError("actionEngineInvalidReply"));
          waiting.clear();
          continue;
        }
        const { resolve, reject } = waiting.get(answer.id);
        waiting.delete(answer.id);
        if (answer.error) reject(new WordActionError("actionEngineFailed", { reason: answer.error.data?.code ?? "unknown" }));
        else resolve(answer.result);
      }
    });
    child.on("close", () => {
      for (const { reject } of waiting.values()) reject(new WordActionError("actionEngineUnavailable"));
      waiting.clear();
    });
  }

  return {
    call(method, params) {
      if (!child) start();
      const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", id: ++asked, method, params }));
      return new Promise((resolve, reject) => {
        waiting.set(asked, { resolve, reject });
        child.stdin.write(`Content-Length: ${body.length}\r\n\r\n`);
        child.stdin.write(body);
      });
    },
    close: () => child?.stdin.end(),
  };
}
