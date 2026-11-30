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

class ReaderImageLimit extends Error {}

function readerImageOmitted() {
  globalThis.postMessage({ readerOmittedImage: true });
  return new ReaderImageLimit("Image exceeded the preview limit");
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

function bindReaderImageStream(image) {
  for (let stream = image; stream instanceof DecodeStream; stream = stream.stream) {
    if (stream instanceof Jbig2Stream || stream instanceof BrotliStream) return false;
    stream.readerImageStream = true;
  }
  return true;
}

function reservePageImage(image, width, height, maxPixels) {
  if (!bindReaderImageStream(image)) return false;
  const dimensions = [[width, height]];
  for (const key of ["SMask", "Mask"]) {
    const mask = image.dict.get(key);
    if (mask instanceof BaseStream) {
      if (!bindReaderImageStream(mask)) return false;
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

function readerJpxCodestream(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let start = 0;
  let end = view.byteLength;
  if (end >= 12 && view.getUint32(0) === 12 && view.getUint32(4) === 0x6a502020 &&
      view.getUint32(8) === 0x0d0a870a) {
    let found = false;
    for (let offset = 12; offset < view.byteLength;) {
      if (view.byteLength - offset < 8) return null;
      const size = view.getUint32(offset);
      if (size < 8 || size > view.byteLength - offset) return null;
      if (view.getUint32(offset + 4) === 0x6a703263) {
        if (found) return null;
        found = true;
        start = offset + 8;
        end = offset + size;
      }
      offset += size;
    }
    if (!found) return null;
  }
  // JPEG 2000 codestreams begin with SOC, immediately followed by SIZ.
  if (end - start < 45 || view.getUint32(start) !== 0xff4fff51) return null;
  const size = view.getUint16(start + 4);
  const components = view.getUint16(start + 40);
  if (size !== 38 + 3 * components || size > end - start - 4) return null;
  return bytes.subarray(start, end);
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

// Use the pinned incremental inflater for image streams, including Flate
// below predictors. A native whole-stream decode can expand before it yields.
const flateDecode = "  async asyncGetBytes(decodedLength = 0) {";
replaceOnce(flateDecode, `${flateDecode}
    if (this.readerImageStream) {
      this.reset();
      return this.getBytes(decodedLength);
    }`);
const flateImage = "    const data = await this.asyncGetBytes(length);";
replaceOnce(flateImage, `    this.readerPackedImageLength = length;
${flateImage}`);
replaceOnce(`    if (requested <= buffer.byteLength) {
      return buffer;
    }
    let size = this.minBufferLength;`, `    if (this.readerPackedImageLength !== undefined &&
        (!Number.isSafeInteger(requested) || requested > this.readerPackedImageLength)) {
      throw readerImageOmitted();
    }
    if (requested <= buffer.byteLength) {
      return buffer;
    }
    if (this.readerPackedImageLength !== undefined) {
      const next = new Uint8Array(this.readerPackedImageLength);
      next.set(buffer);
      return this.buffer = next;
    }
    let size = this.minBufferLength;`);
const decodedBuffer = "    const buffer2 = new Uint8Array(size);";
replaceOnce(decodedBuffer, `    if (this.readerImageStream && !reserveReaderBytes(size)) throw readerImageOmitted();
${decodedBuffer}`);

// The decoder can be reached through standalone masks as well as PDFImage.
// Inspect the exact raw codestream or the single codestream in a JP2 container.
const jpxDecode = "    this.buffer = await JpxImage.instance.decode(bytes, decoderOptions);";
replaceOnce(jpxDecode, `    const codestream = readerJpxCodestream(bytes);
    if (!codestream) throw readerImageOmitted();
    const { width, height, componentsCount } = JpxImage.parseImageProperties(new Stream(codestream));
    if (!componentsCount ||
        !reserveReaderBytes(readerImagePixels(width, height) * componentsCount * Int32Array.BYTES_PER_ELEMENT)) {
      throw readerImageOmitted();
    }
${jpxDecode}`);

const standaloneMask = `      imgData = await PDFImage.createMask({
        image,
        isOffscreenCanvasSupported: isOffscreenCanvasSupported && !this.parsingType3Font
      });`;
replaceOnce(standaloneMask, `      try {
        imgData = await PDFImage.createMask({
          image,
          isOffscreenCanvasSupported: isOffscreenCanvasSupported && !this.parsingType3Font
        });
      } catch (reason) {
        if (reason instanceof ReaderImageLimit) return;
        throw reason;
      }`);
const inlineImage = '        const msg = `Unable to decode inline image: "${reason}".`;';
replaceOnce(inlineImage, `        if (reason instanceof ReaderImageLimit) return;
${inlineImage}`);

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
