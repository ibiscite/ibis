// SPDX-License-Identifier: MIT
// No access to the engine or any library. Use before choosing a transport.
import { createServer } from "node:http";
const [sidebar] = process.argv.slice(2);
if (!/^https:\/\/[a-z0-9-]+\.googleusercontent\.com$/.test(sidebar)) throw Error("node ping.mjs https://<host>.googleusercontent.com");
const allowed = new Set([sidebar, "https://ibiscite.org"]);
createServer((req, res) => {
  const origin = req.headers.origin;
  if (req.method !== "GET" || req.url !== "/ping" || req.headers.host !== "127.0.0.1:37478" || !allowed.has(origin)) {
    return res.writeHead(403).end();
  }
  res.writeHead(200, { "Access-Control-Allow-Origin": origin, "Vary": "Origin", "Cache-Control": "no-store" }).end("pong");
}).listen(37478, "127.0.0.1");
