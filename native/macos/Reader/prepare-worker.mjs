import { readFileSync } from "node:fs";

const [upstream, policy] = process.argv.slice(2);
const original = readFileSync(upstream, "utf8");
const evaluator = "class PartialEvaluator {";
const check = `    if (maxImageSize !== -1 && w * h > maxImageSize) {
      const msg = "Image exceeded maximum allowed size and was removed.";
      if (!ignoreErrors) {
        throw new Error(msg);
      }
      warn(msg);
      return;
    }`;

for (const marker of [evaluator, check]) {
  if (original.indexOf(marker) < 0 || original.indexOf(marker) !== original.lastIndexOf(marker)) {
    throw Error("The pinned PDF.js image evaluator changed");
  }
}

// Each Ibis worker renders at most one page. Charge space for decoded input
// and the composited output before PDF.js starts any image or mask decode.
const budget = `// Ibis modification: bound a reader worker's page image budget.
let remainingPageImageBytes = 128 * 1024 * 1024;
function reservePageImage(image, width, height, maxPixels) {
  const dims = [[width, height]];
  for (const key of ["SMask", "Mask"]) {
    const mask = image.get(key);
    if (mask instanceof BaseStream) {
      dims.push([mask.dict.get("W", "Width"), mask.dict.get("H", "Height")]);
    }
  }
  if (dims.some(([w, h]) => !Number.isSafeInteger(w) || !Number.isSafeInteger(h) ||
      w <= 0 || h <= 0 || (maxPixels > 0 && w * h > maxPixels))) {
    return false;
  }
  const output = Math.max(...dims.map(([w]) => w)) * Math.max(...dims.map(([, h]) => h));
  const decoded = dims.reduce((total, [w, h]) => total + w * h, 0);
  const bytes = 4 * (decoded + output);
  if (!Number.isSafeInteger(bytes) || bytes > remainingPageImageBytes) return false;
  remainingPageImageBytes -= bytes;
  return true;
}

`;

const replacement = `    if (!reservePageImage(dict, w, h, maxImageSize)) {
      globalThis.postMessage({ readerOmittedImage: true });
      return;
    }`;

process.stdout.write(original.replace(evaluator, budget + evaluator).replace(check, replacement));
process.stdout.write("\n" + readFileSync(policy, "utf8"));
