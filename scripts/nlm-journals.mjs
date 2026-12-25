#!/usr/bin/env node
// Writes crates/ibis-csl/data/nlm-journals.bin: the NLM Catalog's MEDLINE
// journal abbreviations (public domain, US National Library of Medicine),
// keyed for lookup when a style prints abbreviated journal titles and a
// reference has none of its own. Sorted "key\tabbreviation" lines, where a key
// is a normalized title (see `key` here and in crates/ibis-csl/src/journals.rs,
// which must agree) or "#" and an ISSN, cut into blocks of about 512 KiB, each
// its own zstd frame, so a lookup unpacks one block. The file is "IBISNLM1",
// the block count (u32 little-endian), then per block its frame's length (u32)
// and its first key (u16 length and bytes), then the frames in order.
// A journal's own title counts before titles other records list for it. A
// title that names journals with different abbreviations is left out, unless
// one is still published, or one is the start of all the others ("N Engl J
// Med" over "N Engl J Med Overseas Ed").
//
//   node scripts/nlm-journals.mjs            # fetch from NCBI E-utilities
//   node scripts/nlm-journals.mjs --cache D  # keep the fetched batches in D
import { constants, zstdCompressSync } from "node:zlib";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const output = join(root, "crates/ibis-csl/data/nlm-journals.bin");
const cacheAt = process.argv.indexOf("--cache");
const cache = cacheAt > 0 ? process.argv[cacheAt + 1] : null;
const EUTILS = "https://eutils.ncbi.nlm.nih.gov/entrez/eutils";
const BATCH = 500;
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

async function json(url) {
  for (let attempt = 0; ; attempt += 1) {
    const response = await fetch(url, { headers: { "User-Agent": "ibis-build/1 (journal abbreviations)" } });
    if (response.ok) return response.json();
    if (attempt >= 4) throw new Error(`${response.status} for ${url}`);
    await sleep(2000 * (attempt + 1));
  }
}

/** Lowercase, "&" as "and", only letters and digits, no leading "the". */
export function key(title) {
  const words = title
    .toLowerCase()
    .replaceAll("&", " and ")
    .replace(/[^\p{Alphabetic}\p{N}]+/gu, " ")
    .trim();
  return words.startsWith("the ") ? words.slice(4) : words;
}

async function records() {
  const search = await json(
    `${EUTILS}/esearch.fcgi?db=nlmcatalog&term=ncbijournals%5Bfilter%5D&usehistory=y&retmax=0&retmode=json`,
  );
  const { count, webenv, querykey } = search.esearchresult;
  if (!Number.isSafeInteger(Number(count)) || Number(count) < 1) throw new Error("Invalid journal count");
  const all = [];
  for (let start = 0; start < Number(count); start += BATCH) {
    const file = cache && join(cache, `${start}.json`);
    let batch;
    const cached = file && existsSync(file);
    if (cached) {
      batch = JSON.parse(readFileSync(file, "utf8"));
    } else {
      batch = await json(
        `${EUTILS}/esummary.fcgi?db=nlmcatalog&query_key=${querykey}&WebEnv=${webenv}&retstart=${start}&retmax=${BATCH}&retmode=json`,
      );
    }
    const uids = batch.result?.uids;
    if (!Array.isArray(uids) || uids.length !== Math.min(BATCH, count - start) ||
        uids.some((uid) => !batch.result[uid] || batch.result[uid].error)) {
      throw new Error(`Incomplete journal batch at ${start}`);
    }
    if (!cached) {
      if (file) {
        mkdirSync(cache, { recursive: true });
        writeFileSync(file, JSON.stringify(batch));
      }
      await sleep(400);
    }
    for (const uid of uids) all.push(batch.result[uid]);
    process.stderr.write(`\r${all.length} of ${count}`);
  }
  process.stderr.write("\n");
  return all;
}

const own = new Map(); // key -> Map(abbreviation -> still published)
const other = new Map();
const issns = new Map(); // ISSN -> Set(abbreviation)
const add = (titles, title, abbreviation, current) => {
  const k = key(title.replace(/\.$/, ""));
  if (!k) return;
  const known = titles.get(k) ?? new Map();
  known.set(abbreviation, (known.get(abbreviation) ?? false) || current);
  titles.set(k, known);
};
for (const record of await records()) {
  const abbreviation = (record.medlineta ?? "").trim();
  const serial = (record.resourceinfolist ?? []).some((info) => info.typeofresource === "Serial");
  if (!abbreviation || !serial) continue;
  const current = record.endyear === "9999";
  for (const { title } of record.titlemainlist ?? []) {
    add(own, title, abbreviation, current);
    // "Journal of clinical oncology : official journal of ..." is cited by its main title.
    if (title.includes(" : ")) add(own, title.split(" : ")[0], abbreviation, current);
  }
  for (const { titlealternate } of record.titleotherlist ?? []) add(other, titlealternate, abbreviation, current);
  for (const { issn } of record.issnlist ?? []) {
    if (!/^\d{4}-\d{3}[\dX]$/.test(issn)) continue;
    const known = issns.get(issn) ?? new Set();
    known.add(abbreviation);
    issns.set(issn, known);
  }
}
/** The one abbreviation a title stands for, or null. */
function one(known) {
  const all = [...known.keys()];
  const current = all.filter((abbreviation) => known.get(abbreviation));
  const candidates = current.length > 0 ? current : all;
  if (candidates.length === 1) return candidates[0];
  const shortest = candidates.reduce((a, b) => (a.length <= b.length ? a : b));
  return candidates.every((abbreviation) => abbreviation.startsWith(`${shortest} `) || abbreviation === shortest)
    ? shortest
    : null;
}
const lines = [];
for (const k of new Set([...own.keys(), ...other.keys()])) {
  const abbreviation = own.has(k) ? one(own.get(k)) : one(other.get(k));
  if (abbreviation) lines.push(`${k}\t${abbreviation}`);
}
for (const [issn, known] of issns) if (known.size === 1) lines.push(`#${issn}\t${[...known][0]}`);
const bytes = (text) => Buffer.from(text, "utf8");
lines.sort((a, b) => Buffer.compare(bytes(a.split("\t")[0]), bytes(b.split("\t")[0])));
const BLOCK = 512 * 1024;
const blocks = [];
let current = [];
let size = 0;
for (const line of lines) {
  current.push(line);
  size += Buffer.byteLength(line) + 1;
  if (size >= BLOCK) {
    blocks.push(current);
    current = [];
    size = 0;
  }
}
if (current.length > 0) blocks.push(current);
const frames = blocks.map((block) =>
  zstdCompressSync(bytes(block.join("\n") + "\n"), { params: { [constants.ZSTD_c_compressionLevel]: 19 } }),
);
const u32 = (n) => {
  const b = Buffer.alloc(4);
  b.writeUInt32LE(n);
  return b;
};
const header = [Buffer.from("IBISNLM1"), u32(blocks.length)];
blocks.forEach((block, index) => {
  const first = bytes(block[0].split("\t")[0]);
  const length = Buffer.alloc(2);
  length.writeUInt16LE(first.length);
  header.push(u32(frames[index].length), length, first);
});
const file = Buffer.concat([...header, ...frames]);
writeFileSync(output, file);
console.log(`Wrote ${lines.length} keys in ${blocks.length} blocks, ${file.length} bytes, to ${output}`);
