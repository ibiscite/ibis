import { readFileSync } from "node:fs";

const [upstream, policy] = process.argv.slice(2);
let worker = readFileSync(upstream, "utf8");

function replaceOnce(marker, replacement) {
  const at = worker.indexOf(marker);
  if (at < 0 || at !== worker.lastIndexOf(marker)) {
    throw Error("The pinned PDF.js image evaluator changed");
  }
  worker = worker.slice(0, at) + replacement + worker.slice(at + marker.length);
}

// The worker renders one page. Charge the composited output, expanded
// samples and codec buffers at the sites that know their actual dimensions.
const budget = `// Ibis modification: bound a reader worker's page image budget.
const maxReaderImagePixels = 100_000_000;
let remainingPageImageBytes = 128 * 1024 * 1024;

function readerImagePixels(width, height, limit = maxReaderImagePixels) {
  const pixels = width * height;
  return Number.isSafeInteger(width) && Number.isSafeInteger(height) &&
    width > 0 && height > 0 && pixels <= limit ? pixels : Infinity;
}

function reserveReaderBytes(bytes) {
  if (!Number.isSafeInteger(bytes) || bytes <= 0 || bytes > remainingPageImageBytes) {
    return false;
  }
  remainingPageImageBytes -= bytes;
  return true;
}

function readerImageOmitted() {
  globalThis.postMessage({ readerOmittedImage: true });
  return new Error("Image exceeded the preview limit");
}

function readerSampleStorage(bits) {
  if (!Number.isInteger(bits) || bits < 1 || bits > 32) return Infinity;
  return bits <= 8 ? 1 : bits <= 16 ? 2 : 4;
}

function reserveReaderSampleBuffer({ width, height, bpc, numComps }) {
  const pixels = readerImagePixels(width, height);
  if (!Number.isSafeInteger(numComps) || numComps < 1) return false;
  const expanded = pixels * numComps * readerSampleStorage(bpc);
  const packed = Math.ceil(width * numComps * bpc / 8) * height;
  return reserveReaderBytes(expanded + packed);
}

function reservePageImage(image, width, height, maxPixels) {
  if (image instanceof Jbig2Stream) return false;
  const dimensions = [[width, height]];
  for (const key of ["SMask", "Mask"]) {
    const mask = image.dict.get(key);
    if (mask instanceof BaseStream) {
      if (mask instanceof Jbig2Stream) return false;
      dimensions.push([mask.dict.get("W", "Width"), mask.dict.get("H", "Height")]);
    }
  }
  const limit = maxPixels > 0 ? maxPixels : maxReaderImagePixels;
  if (dimensions.some(([w, h]) => !Number.isFinite(readerImagePixels(w, h, limit)))) {
    return false;
  }
  const outputWidth = Math.max(...dimensions.map(([w]) => w));
  const outputHeight = Math.max(...dimensions.map(([, h]) => h));
  const output = readerImagePixels(outputWidth, outputHeight, limit);
  if (!Number.isFinite(output)) return false;
  // Image masks bypass createImageData and expand from the declared geometry.
  return !image.dict.get("IM", "ImageMask") || reserveReaderBytes(4 * output);
}

`;

const evaluator = "class PartialEvaluator {";
replaceOnce(evaluator, budget + evaluator);
replaceOnce(`    if (maxImageSize !== -1 && w * h > maxImageSize) {
      const msg = "Image exceeded maximum allowed size and was removed.";
      if (!ignoreErrors) {
        throw new Error(msg);
      }
      warn(msg);
      return;
    }`, `    if (!reservePageImage(image, w, h, maxImageSize)) {
      readerImageOmitted();
      return;
    }`);

// JPEG expands padded coefficient blocks before it scales to PDF dimensions.
replaceOnce(`  const mcusPerColumn = Math.ceil(frame.scanLines / 8 / frame.maxV);
  for (const component of frame.components) {`, `  const mcusPerColumn = Math.ceil(frame.scanLines / 8 / frame.maxV);
  const decodedSamples = readerImagePixels(frame.samplesPerLine, frame.scanLines) *
    frame.components.length * readerSampleStorage(frame.precision);
  if (!reserveReaderBytes(decodedSamples)) throw readerImageOmitted();
  for (const component of frame.components) {`);
const jpegBlocks = "    component.blockData = new Int16Array(blocksBufferSize);";
replaceOnce(jpegBlocks, `    if (!reserveReaderBytes(blocksBufferSize * Int16Array.BYTES_PER_ELEMENT)) {
      throw readerImageOmitted();
    }
${jpegBlocks}`);

// OpenJPEG's intrinsic samples exist before any display-size reduction.
const jpxHeader = "        image.stream.reset();\n        const reducePower = ImageResizer.getReducePowerForJPX";
replaceOnce(jpxHeader, `        image.stream.reset();
        const nativeSamples = readerImagePixels(image.width, image.height) * image.numComps;
        if (!Number.isSafeInteger(image.numComps) || image.numComps < 1 ||
            !reserveReaderBytes(nativeSamples * Int32Array.BYTES_PER_ELEMENT)) {
          throw readerImageOmitted();
        }
        const reducePower = ImageResizer.getReducePowerForJPX`);

// Charge the sample buffers from resolved PDF color spaces, not dictionary
// guesses. Pixel output and the codec's intrinsic working storage are separate.
const imageData = "  async createImageData(forceRGBA = false, isOffscreenCanvasSupported = false) {";
replaceOnce(imageData, `${imageData}
    if (!reserveReaderBytes(4 * readerImagePixels(this.drawWidth, this.drawHeight)) ||
        !reserveReaderSampleBuffer(this) ||
        (this.smask instanceof PDFImage && !reserveReaderSampleBuffer(this.smask)) ||
        (this.mask instanceof PDFImage && !reserveReaderSampleBuffer(this.mask))) {
      throw readerImageOmitted();
    }`);

process.stdout.write(worker + "\n" + readFileSync(policy, "utf8"));
