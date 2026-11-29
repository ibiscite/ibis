async function refused(check) {
  try {
    await check();
    return false;
  } catch {
    return true;
  }
}

// Probe the same worker and response policy that PDF.js will use.
const [fetchRefused, wasmRefused] = await Promise.all([
  refused(() => fetch("ibis-reader://preview/page.json")),
  refused(() => WebAssembly.compile(Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0))),
]);
postMessage({ policyChecked: true, fetchRefused, wasmRefused });
