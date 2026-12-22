// Pin the exact origin printed by Ping.html before serving this page.
const sidebar = "https://replace-me.invalid";
const button = document.querySelector("button");
window.addEventListener("message", event => {
  if (event.origin !== sidebar || !opener || event.source !== opener || event.data !== "ping") return;
  button.disabled = false;
});
button.onclick = async () => {
  let ping;
  try {
    const response = await fetch("http://127.0.0.1:37478/ping");
    ping = response.status + " " + await response.text();
  } catch (error) {
    ping = String(error);
  }
  document.querySelector("pre").textContent = ping;
  opener.postMessage({ ping }, sidebar);
};
opener?.postMessage("ready", sidebar);
