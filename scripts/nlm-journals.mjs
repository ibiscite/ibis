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
// A title alone gets only a short form of itself (see `shortForm`), so never
// another journal's name; an ISSN gets its journal's abbreviation as it is. A
// journal's own title counts before titles other records list for it. A title
// with several short forms is left out, and the style prints it in full.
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
    .normalize("NFC")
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

/** Words in the letters abbreviations use: no accents or marks, and "ae" as one letter. */
function words(text, ae = "a") {
  return text
    .normalize("NFKD")
    .replace(/[\p{M}\p{Lm}]/gu, "")
    .toLowerCase()
    .replace(/[ßøæœłđðþı]/g, (c) => ({ ß: "ss", ø: "o", æ: "ae", œ: "oe", ł: "l", đ: "d", ð: "d", þ: "th", ı: "i" })[c])
    .replace(/([ao])e/g, (_, letter) => (ae === "a" ? letter : "e"))
    .replace(/ue/g, "u")
    .match(/[\p{Alphabetic}\p{N}]+/gu) ?? [];
}

// Words a shortened title leaves out.
const SMALL = new Set(
  words(`a an and as at by for from in of on or s the to with
    au aux d dans de des du en et l la le les pour sur
    am an das dem den der des die fuer für im und von zu zur
    al da dal dei del dell della delle di e ed gli i il lo nel per
    el las los y o os do dos das em na no
    een het van voor och og i ja w we z`),
);

// Words one letter stands for. In "jmri" the "j" is no journal.
const LETTER = new Set(
  words(`journal journals jurnal jornal journalism quarterly zeitschrift zhurnal giornale diario
    comptes rendus book new nova north south suid west royal royale real united states kingdom nations
    america great britain british zealand york jersey hampshire mexico carolina dakota virginia columbia rhode
    island wales scotia puerto rico buenos koninklijke`),
);

/** Where the short word ends that starts at title word `at`, or null: "women" and "s" are "womens". */
function shortens(short, title, at) {
  if (short[0] !== title[at][0]) return null;
  if (short.length === 1 && title[at] !== short && !LETTER.has(title[at])) return null;
  let letter = 0;
  for (let word = at; word < title.length; word += 1) {
    if (word > at && title[word][0] !== short[letter]) return null;
    for (const c of title[word]) if (c === short[letter]) letter += 1;
    if (letter === short.length) return word + 1;
  }
  return null;
}

/**
 * `abbreviation` as a short form of `title`, and whether it has every word of
 * weight in it, or null when it is no short form. Only then is it certain that
 * it names no other journal: "Sci Am Mind" is no short form of "Mind", which
 * that magazine is also called. A bracket the title doesn't have is left off:
 * a title alone can't tell "Health Aff (Millwood)" from another Health Affairs.
 */
export function shortForm(title, abbreviation) {
  const parts = abbreviation.match(/\([^)]*\)|[^\s(]+/g) ?? [];
  for (const ae of ["a", "e"]) {
    const from = words(title, ae);
    const kept = [];
    const covered = new Set();
    let at = 0;
    /** Finds the words of `part` in order from `at` on. */
    const takes = (part) => {
      const used = [];
      let next = at;
      for (const short of words(part, ae)) {
        let end = null;
        while (next < from.length && (end = shortens(short, from, next)) === null) next += 1;
        if (end === null) return false;
        for (; next < end; next += 1) used.push(next);
      }
      used.forEach((word) => covered.add(word));
      at = next;
      return true;
    };
    const whole = parts.every((part) => {
      if (takes(part)) kept.push(part);
      else return part.startsWith("(");
      return true;
    });
    if (whole && kept.length > 0) {
      return { short: kept.join(" "), full: from.every((word, n) => covered.has(n) || SMALL.has(word)) };
    }
  }
  return null;
}

const own = new Map(); // key -> Map(short form -> has every word of weight)
const other = new Map();
const issns = new Map(); // ISSN -> Set(abbreviation)
const add = (titles, title, abbreviation) => {
  const k = key(title.replace(/\.$/, ""));
  const form = k && shortForm(title, abbreviation);
  // A journal's own title may be longer than its abbreviation, no other may.
  if (!form || (titles === other && !form.full)) return;
  const known = titles.get(k) ?? new Map();
  known.set(form.short, form.full || known.get(form.short) || false);
  titles.set(k, known);
};
for (const record of await records()) {
  const abbreviation = (record.medlineta ?? "").trim();
  const serial = (record.resourceinfolist ?? []).some((info) => info.typeofresource === "Serial");
  if (!abbreviation || !serial) continue;
  for (const { title } of record.titlemainlist ?? []) {
    add(own, title, abbreviation);
    // "Journal of clinical oncology : official journal of ..." is cited by its main title.
    if (title.includes(" : ")) add(own, title.split(" : ")[0], abbreviation);
  }
  for (const { titlealternate } of record.titleotherlist ?? []) add(other, titlealternate, abbreviation);
  for (const { issn } of record.issnlist ?? []) {
    if (!/^\d{4}-\d{3}[\dX]$/.test(issn)) continue;
    const known = issns.get(issn) ?? new Set();
    known.add(abbreviation);
    issns.set(issn, known);
  }
}
/** The one short form of a title, or null. One with every word in it goes first. */
function one(known) {
  const all = [...known.keys()];
  const full = all.filter((short) => known.get(short));
  const candidates = full.length > 0 ? full : all;
  return candidates.length === 1 ? candidates[0] : null;
}
const lines = [];
for (const k of new Set([...own.keys(), ...other.keys()])) {
  const short = one(own.get(k) ?? other.get(k));
  if (short) lines.push(`${k}\t${short}`);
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
