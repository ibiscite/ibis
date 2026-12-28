// SPDX-License-Identifier: MIT
// Puts each of the add-on's files on the clipboard when its button is pressed.
"use strict";
for (const button of document.querySelectorAll("button")) {
  const file = fetch(button.dataset.file).then(answer => answer.text());
  button.addEventListener("click", async () => {
    await navigator.clipboard.writeText(await file);
    for (const other of document.querySelectorAll("button + span")) other.hidden = other !== button.nextElementSibling;
  });
}
