// SPDX-License-Identifier: MIT
import { insertCitation, MAX_TRANSFER_BYTES, readTransfer } from "./word.mjs";

export function mountPane(document, office, word, host) {
  const form = document.querySelector("form");
  const file = form.elements.namedItem("citation");
  const button = form.querySelector("button");
  const status = document.querySelector("output");
  if (host !== office.HostType.Word || !office.context.requirements.isSetSupported("WordApi", "1.4")) {
    status.textContent = "This prototype requires WordApi 1.4.";
    return;
  }
  button.disabled = false;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (button.disabled) return;
    button.disabled = true;
    try {
      const selected = file.files[0];
      if (!selected || selected.size > MAX_TRANSFER_BYTES) {
        throw new Error("Choose an Ibis citation file under 512 KiB.");
      }
      await insertCitation(word, readTransfer(await selected.text(), document.defaultView));
      status.textContent = "Citation and bibliography inserted.";
    } catch (error) {
      status.textContent = error.message;
    } finally {
      button.disabled = false;
    }
  });
}

if (globalThis.Office) {
  Office.onReady(({ host }) => mountPane(document, Office, Word, host));
}
