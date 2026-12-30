// SPDX-License-Identifier: MIT
// Repeats the requests of the Google Docs sidebar that opened this window.
"use strict";
const sidebar = window.opener;
const running = new Map();
if (!sidebar) document.getElementById("alone").hidden = false;

addEventListener("message", async ({ source, origin, data }) => {
  if (!sidebar || source !== sidebar || !/^https:\/\/[a-z0-9-]+-script\.googleusercontent\.com$/.test(origin)) return;
  const { id, path, body, authorization, stop } = data ?? {};
  if (stop) return running.get(id)?.abort();
  if (!["/pair", "/hello", "/rpc"].includes(path)) return;
  const tell = part => sidebar.postMessage({ ibis: id, ...part }, origin);
  const work = new AbortController();
  running.set(id, work);
  try {
    const headers = { "Content-Type": "application/json", "X-Ibis-Sidebar": origin };
    if (authorization) headers.Authorization = authorization;
    const answer = await fetch(path, { method: "POST", headers, body, signal: work.signal, redirect: "error" });
    tell({ status: answer.status });
    const reader = answer.body.getReader();
    for (let read; !(read = await reader.read()).done;) tell({ bytes: read.value });
    tell({ done: true });
  } catch {
    tell({ failed: true });
  } finally {
    running.delete(id);
  }
});
sidebar?.postMessage({ ibis: "bridge" }, "*");
