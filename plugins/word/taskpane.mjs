// SPDX-License-Identifier: MIT
// The add-in's pane. Ibis answers `fields` requests at the origin that serves
// this page, so a page from anywhere else cannot reach the library.
import { run } from "./client.mjs";
import { document as wordDocument } from "./office.mjs";

async function ibis(params) {
  const response = await fetch(new URL("fields", location.href), {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(params),
  });
  const answer = await response.json();
  if (!answer.ok) throw new Error(answer.error?.message?.id ?? "Ibis could not answer.");
  return answer.data;
}

export function mountPane(page, office, word, host) {
  const form = page.querySelector("form");
  const status = page.querySelector("output");
  if (host !== office.HostType.Word || !office.context.requirements.isSetSupported("WordApi", "1.5")) {
    status.textContent = "Ibis needs Word with WordApi 1.5.";
    return;
  }
  for (const button of form.querySelectorAll("button")) button.disabled = false;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const values = Object.fromEntries(new FormData(form));
    try {
      const written = await word.run((context) => run(event.submitter.value, values, wordDocument(context), ibis));
      status.textContent = `${written.written} written, ${written.kept.length} kept as edited.`;
    } catch (error) {
      status.textContent = error.message;
    }
  });
}

if (globalThis.Office) {
  Office.onReady(({ host }) => mountPane(document, Office, Word, host));
}
