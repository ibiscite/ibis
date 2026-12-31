// SPDX-License-Identifier: MIT
// What a test of Writer needs that this computer lacks, or false. The tests
// skip themselves by it, and `node needs.mjs` tells crates/ibis-cli/tests/writer.rs,
// so they are also counted as skipped there.
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { libreOffice } from "./writer.mjs";

export const office = libreOffice();
export const windows = process.platform === "win32";
export const unopkg = office && join(dirname(office.soffice), windows ? "unopkg.com" : "unopkg");

const writer = !office && "LibreOffice with Python UNO is absent";
export const missing = {
  writer,
  live: writer || (process.platform !== "linux" && "for Linux only"),
  wordFiles: writer
    || (!existsSync(unopkg) && "LibreOffice's extension tool is absent")
    || (![dirname(office.soffice), "/usr/lib/libreoffice/program"].some((folder) => existsSync(join(folder, "pythonscript.py")))
      && "LibreOffice has no Python scripting")
    || (!windows && process.getuid() === 0 && "LibreOffice's extension tool refuses root"),
};

if (process.argv[1] === fileURLToPath(import.meta.url)) console.log(JSON.stringify(missing));
