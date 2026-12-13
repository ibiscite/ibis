// Produce the invented Zotero 10 local API rows used by zotero_rules.rs.
// Usage: node fixtures/zotero/generate.mjs OUTPUT_DIRECTORY
import { once } from "node:events";
import { createWriteStream } from "node:fs";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { finished } from "node:stream/promises";

const directory = process.argv[2];
if (!directory) throw new Error("Pass an output directory outside the repository");
await mkdir(directory, { recursive: true });

const topics = ["tidal wetlands", "urban heat", "moss gardens", "river sediment", "coastal fog"];
const authors = ["Aven", "Brinn", "Corda", "Davor", "Elben", "Fennick", "Gantrel"];

function item(number) {
  const key = `SYN${number.toString(36).toUpperCase().padStart(5, "0")}`;
  const topic = topics[number % topics.length];
  const data = {
    key,
    version: 1,
    itemType: number % 5 === 0 ? "book" : "journalArticle",
    title: number === 0 ? "A study of jasperneedle" : `Survey ${number} of ${topic}`,
    creators: [
      { creatorType: "author", firstName: "Iona", lastName: authors[number % authors.length] },
      { creatorType: "author", firstName: "Calen", lastName: authors[(number + 3) % authors.length] },
    ],
    date: String(1990 + (number % 37)),
    abstractNote: `This invented study compares field observations of ${topic} at three stations. The survey records seasonal differences in the sample and describes how the measurements were checked.`,
    dateAdded: "2026-10-01T09:00:00Z",
    dateModified: "2026-10-26T12:00:00Z",
    tags: [],
    collections: [],
    relations: {},
  };
  if (data.itemType === "book") {
    data.publisher = "Aster Field Press";
    data.place = "Vale Crossing";
  } else {
    data.publicationTitle = "Journal of Invented Field Studies";
    data.volume = String(1 + (number % 30));
    data.issue = String(1 + (number % 4));
    data.pages = "45–62";
  }
  return { key, version: 1, data };
}

for (const count of [5_000, 100_000]) {
  const path = join(directory, `zotero10-${count}.jsonl`);
  const output = createWriteStream(path);
  const closed = finished(output);
  for (let number = 0; number < count; number++) {
    if (!output.write(`${JSON.stringify(item(number))}\n`)) await once(output, "drain");
  }
  output.end();
  await closed;
}
