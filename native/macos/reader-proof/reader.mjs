import { getDocument, PDFWorker, TextLayer } from "./pdf.mjs";

const preview = document.getElementById("preview");
let worker, documentTask, render, textLayer;
let stopped = false;
const stop = () => {
  stopped = true;
  render?.cancel();
  textLayer?.cancel();
  void documentTask?.destroy().catch(() => {});
  worker?.terminate();
  preview.replaceChildren();
};
addEventListener("pagehide", stop, { once: true });
globalThis.stopPreview = stop;

let step = "fetch";
try {
  const info = await (await fetch("/page.json")).json();
  const data = await (await fetch("/attachment")).arrayBuffer();
  if (!stopped) {
    step = "worker";
    worker = new Worker(new URL("./worker.mjs", import.meta.url), {type: "module"});
    await new Promise((resolve, reject) => {
      worker.addEventListener("error", reject, { once: true });
      worker.addEventListener("message", ({ data }) => {
        if (data.policyChecked) {
          if (data.fetchRefused && data.wasmRefused) resolve();
          else { step = "worker policy fetch-refused=" + data.fetchRefused + " wasm-refused=" + data.wasmRefused; reject(); }
        }
      });
    });
    if (stopped) throw Error("closed");
    const pdfWorker = new PDFWorker({ port: worker });
    documentTask = getDocument({ data, worker: pdfWorker, useWasm: false, useSystemFonts: true,
      disableRange: true, disableStream: true, disableAutoFetch: true, enableXfa: false,
      isOffscreenCanvasSupported: false, maxImageSize: 10_000_000, canvasMaxAreaInBytes: 16_000_000,
      stopAtErrors: true });
    step = "document";
    const pdf = await documentTask.promise;
    if (info.page < 1 || info.page > pdf.numPages) throw Error("page");
    step = "page";
    const page = await pdf.getPage(info.page);
    const natural = page.getViewport({scale: 1});
    if (natural.width <= 0 || natural.height <= 0) throw Error("page size");
    const scale = Math.min(2, 2048 / Math.max(natural.width, natural.height));
    const viewport = page.getViewport({scale});
    const sheet = document.createElement("figure");
    const canvas = document.createElement("canvas");
    canvas.width = Math.ceil(viewport.width);
    canvas.height = Math.ceil(viewport.height);
    sheet.setAttribute("aria-label", "PDF page " + page.pageNumber);
    sheet.style.aspectRatio = natural.width + " / " + natural.height;
    sheet.style.setProperty("--ratio", natural.width / natural.height);
    sheet.style.setProperty("--paper-width", (natural.width * 1.5) + "px");
    canvas.setAttribute("aria-hidden", "true");
    const text = document.createElement("div");
    text.className = "textLayer";
    text.style.setProperty("--scale-factor", scale);
    text.style.setProperty("--page-width", natural.width / viewport.userUnit);
    step = "pixels";
    render = page.render({ canvas, viewport, annotationMode: 0 });
    await render.promise;
    step = "text";
    textLayer = new TextLayer({ textContentSource: page.streamTextContent(), container: text, viewport });
    await textLayer.render();
    if (!stopped) {
      sheet.append(canvas, text);
      preview.replaceChildren(sheet);
      const pixels = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
      const hasInk = pixels.some((channel, index) => index % 4 !== 3 && channel < 240);
      webkit.messageHandlers.readerEvidence.postMessage({ load: info.load, page: page.pageNumber,
        hasInk, textItems: text.querySelectorAll("span").length, text: text.textContent.slice(0, 1000) });
    }
  }
} catch {
  if (!stopped) {
    preview.textContent = "This PDF page could not be rendered.";
    webkit.messageHandlers.readerEvidence.postMessage({ failed: true, step });
  }
}
