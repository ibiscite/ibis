// SPDX-License-Identifier: MIT
// Read before the click so browsers that require a user gesture can copy immediately.
const buttons = document.querySelectorAll("[data-file]");
for (const button of buttons) {
  const copied = button.nextElementSibling, failed = copied.nextElementSibling;
  button.disabled = true;
  fetch(button.dataset.file).then(response => {
    if (!response.ok) throw Error();
    return response.text();
  }).then(text => {
    if (!text) throw Error();
    button.disabled = false;
    button.onclick = async () => {
      for (const status of document.querySelectorAll(".file [role=status]")) status.hidden = true;
      failed.hidden = true;
      try {
        await navigator.clipboard.writeText(text);
        copied.hidden = false;
      } catch {
        failed.hidden = false;
      }
    };
  }).catch(() => { failed.hidden = false; });
}
