// SPDX-License-Identifier: MIT
// The framed standard streams of ibis serve and the daemon's picker link.
// No pending reply or change can cross a process boundary.
export function framed(child, {changed, stopped, tooLong, closed}) {
  const pending = new Map();
  let buffer = Buffer.alloc(0), stderr = "", failure, reason;
  child.stderr?.on("data", bytes => { stderr = (stderr + bytes).slice(-4096); });
  function close(error) {
    if (failure) return;
    failure = error || Error(stopped(reason, stderr));
    for (const turn of pending.values()) turn.reject(failure);
    pending.clear();
    child.stdin.end();
    child.kill();
    closed?.(failure);
  }
  child.once("error", close);
  child.once("close", () => close());
  child.stdin.on("error", () => close());
  child.stdout.on("error", close);
  child.stdout.on("data", bytes => {
    buffer = Buffer.concat([buffer, bytes]);
    while (!failure) {
      const head = buffer.indexOf("\r\n\r\n");
      if (head < 0) return;
      const size = Number(/content-length: *(\d+)/i.exec(buffer.subarray(0,head).toString())?.[1]);
      if (!Number.isSafeInteger(size)) return close();
      const end = head + 4 + size;
      if (buffer.length < end) return;
      let frame;
      try { frame = JSON.parse(buffer.subarray(head+4,end)); }
      catch { return close(); }
      buffer = buffer.subarray(end);
      if (frame.method === "ibis/changed") changed?.(frame.params);
      if (frame.id === null && frame.error) reason = frame.error;
      const turn = pending.get(frame.id);
      if (turn) {
        pending.delete(frame.id);
        turn.resolve(frame);
      }
    }
  });
  function send(frame) {
    if (failure) return Promise.reject(failure);
    const body = JSON.stringify(frame);
    const length = Buffer.byteLength(body);
    if (length > 1024 * 1024) return Promise.reject(Error(tooLong));
    child.stdin.write(`Content-Length: ${length}\r\n\r\n${body}`);
    if (frame.id == null) return;
    return new Promise((resolve, reject) => pending.set(frame.id, {resolve, reject}));
  }
  return {send, close};
}
