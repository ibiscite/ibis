// SPDX-License-Identifier: MIT
// Publication belongs to the logbook. Creating a staged copy is harmless until
// the file is published. Settings, caches and installers own their own files.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const tests = /(?:^|\/)(?:tests?|Tests|ContractTests|qualification|generated|vendor|test_support|demo|Demo)(?:\/|\.|$)|_tests?\.rs$|\.test\.|Tests\.(cs|swift)$|_test\.py$|\.browser\.|\/fake\.mjs$|\/word_files\.py$/;
const local = [
  /^crates\/ibis-(?:os|link|gen)\//,
  /^crates\/ibis-sources\/src\/(?:identity|pdf\/(?:images|index)|zotero_local\/closed\/source)\.rs$/,
  /^crates\/ibis-cli\/src\/(?:crash|toggle|uninstall|word\/(?:certificate|gdocs|install))\.rs$/,
  /^crates\/ibis-engine\/src\/(?:settings|updates|preview|picker)(?:\/|\.rs$)/,
  /^crates\/ibis-engine\/src\/(?:abilities\/check_library\/mod|agent_apps|grants|libreoffice|obsidian|online\/status|recents|service\/(?:search_content\/cache|shared_bib|sources\/picker|reading\/staged_files|zotero_web))\.rs$/,
  // Export panels, app registration, preview and test automation in the shells.
  /^native\/macos\/Sources\/IbisNative\/(?:App\/(?:ReviewState|WordPane)|Home\/(?:HomeShareSheet|HomeStore)|Preview\/PreviewWindow|System\/IntentManuscript)\.swift$/,
  /^native\/windows\/IbisPicker\/(?:App\.xaml|NativePaste|IbisWindow\.Share|ReaderShare|PickerWindow\.Placement)\.cs$/,
  /^native\/linux\/src\/(?:delivery|icons|kwin|screen_text|settings\/login)\.rs$/,
];
const file = /\b(?:fs\s*::\s*(?:write|remove_file|remove_dir(?:_all)?|create_dir(?:_all)?|copy|rename|hard_link|set_permissions)|File\s*::\s*(?:create|create_new)|AtomicFile\s*::\s*(?:new|create|replace)|writeFile(?:Sync)?|appendFile(?:Sync)?|renameSync|unlinkSync)\s*\(|\.(?:create(?:_new)?|truncate|append|write)\s*\(\s*true\s*\)|\.(?:create_known|replace_known|persist_noclobber|persist)\s*\(|\b(?:File|Directory|FileManager\.default)\.(?:Write\w*|Create\w*|Move|Replace|Delete|removeItem|copyItem|moveItem)\s*\(|\.write\(to:|(?<!self)\.write_(?:text|bytes)\s*\(/;
const python = /\b(?:shutil\.(?:copy2?|copyfile|move)|os\.(?:remove|rename|replace|unlink)|document\.store(?:AsURL|ToURL)?)\s*\(|\bopen\s*\([^)\n]*,\s*["'][wax]/;
const app = /\b(?:insertText|insertField|insertFootnote|insertOoxml|insertTextContent|removeTextContent|insertString|batchUpdate|replaceRange|replaceSelection)\s*\(|\b(?:editor\.transaction|vault\.(?:modify|create|process|delete)|Fields\.Add|Footnotes\.Add)\s*\(|\b(?:field|range)\.(?:code|String|Content)\s*=(?!=)|\bset content of (?:field code|result range)\b/;
const network = /\.(?:post|patch)\s*\(|\b(?:POST|PUT|PATCH|DELETE)\s+\/(?:users|groups|local)\/|\.method\(\s*"(?:POST|PUT|PATCH|DELETE)"/;
const services = /^crates\/(?:ibis-engine\/src\/(?:online\/http|write\/zotero(?:\/app)?)|ibis-sources\/src\/zotero_local\/bbt)\.rs$/;
const adapters = /^(?:plugins\/(?:word\/office\.mjs|google-docs\/Code\.js|libreoffice\/extension\/python\/pythonpath\/ibis_writer\.py|obsidian\/(?:main|src\/(?:keys|papers|picker|plugin|references))\.js)|crates\/ibis-cli\/src\/word\/(?:desktop\.rs|windows\.ps1))$/;
const dispatch = /\b(?:doc|document|word)\.(?:write|convert|apply|detach|move_fields)\s*\(|\b(?:osascript_within|ScriptKind::Change|WordStep::(?:Text|Field))\b/;
const connected = /^(?:crates\/ibis-engine\/src\/word\/record|crates\/ibis-cli\/src\/word\/desktop)\.rs$|^plugins\/word\/client\.mjs$/;

function production(source) {
  const lines = source.split("\n");
  return lines.map((line, i) => {
    const attr = /^(\s*)#\[(?:test\]|cfg\((?:all\()?test\b)/.exec(line);
    if (attr) {
      let end = i;
      while (end < lines.length && !/[;{]\s*$/.test(lines[end])) end++;
      if (lines[end]?.trimEnd().endsWith("{")) {
        while (end < lines.length && lines[end].trimEnd() !== attr[1] + "}") end++;
      }
      lines.fill("", i, end + 1);
      return "";
    }
    return line.trimStart().startsWith("//") ? "" : line;
  }).join("\n");
}

export function outside(path, source) {
  if (tests.test(path) || /^crates\/ibis-engine\/src\/logbook(?:\/|\.rs$)/.test(path)) return;
  let text = production(source);
  if (path.startsWith("crates/") && !services.test(path) && path !== "crates/ibis-native/src/paste/input_fence.rs" && network.test(text)) return "service write";
  if (/\bfiles::(?:rename|follow)\b/.test(text)) return "file rename";
  if (!adapters.test(path) && app.test(text)) return "app write";
  if (path === "crates/ibis-engine/src/word/steps.rs") {
    // Writer briefly converts field codes while exporting to Word, then
    // restores them. Recording the temporary codes broke live citations.
    for (const part of text.split(/(?=^(?:pub(?:\(super\))? )?fn \w+\()/m)) {
      const allowed = { carry: "write", save: "move_fields", write_fields: "write" };
      const name = /^(?:pub(?:\(super\))? )?fn (\w+)\(/.exec(part)?.[1];
      if (dispatch.test(part.replace("document." + allowed[name] + "(", ""))) return "document command";
    }
  } else if (!connected.test(path) && dispatch.test(text)) return "document command";
  if (path.endsWith(".py")) {
    // Writer owns Save, Save As and the safety copy it keeps when exporting
    // would otherwise lose live citations. Limit this to the existing calls.
    const writer = "plugins/libreoffice/extension/python/";
    if (path === writer + "ibis_files.py") text = text.replace("shutil.copy2(path, beside)", "").replace(/document\.store\(\)/, "").replace(/document\.store\(\)/, "");
    if (path === writer + "ibis.py") text = text.replace("document.storeToURL(picker.getSelectedFiles()[0]", "");
    if (path === writer + "pythonpath/ibis_writer.py") text = text.replace("self.document.store()", "");
    if (python.test(text)) return "file write";
  }
  if (local.some(pattern => pattern.test(path))) return;
  if (path === "crates/ibis-engine/src/home/library/merge.rs") text = text.replace(".write(true).open(path).is_ok()", "");
  if (path === "native/linux/build.rs") return;
  if (path === "native/linux/src/picker/app.rs") text = text.replace('std::fs::write(exe.with_file_name(".ibis-started")', "");
  if (path === "crates/ibis-native/src/paste/windows/mod.rs") text = text.replace('File::create_new(gate.with_extension("guard"))', "");
  if (path === "crates/ibis-engine/src/service/share.rs") text = text.replace("std::fs::create_dir(&pdfs)", "").replace("File::create_new(staged.path().join(name))", "");
  if (path === "crates/ibis-engine/src/home/saving/staged.rs") text = text.replace("fs::create_dir_all(dir.join(PDF_FOLDER))", "").replace("fs::File::create_new(target)", "");
  if (path === "crates/ibis-engine/src/home/share.rs") text = text.replace("std::fs::write(&path, contents)", "");
  if (path === "crates/ibis-engine/src/home/references.rs") text = text.replaceAll(/fs::remove_dir_all\(entry\.path\(\)\)/g, "");
  if (path === "crates/ibis-engine/src/write/files.rs") text = text.replace("copy.create_known(|path| check(", "");
  if (path !== "crates/ibis-engine/src/write/files.rs" && /\brename_free\b/.test(text)) return "file rename";
  if (file.test(text)) return "file write";
}

export function checkWriters(root) {
  for (const example of ["std::fs::write(file, text)", "std::fs::File::create(&path)", "client.post(url)", "Docs.Documents.batchUpdate(data, id)", "document.write(prefs, edits)"]) {
    if (!outside("crates/ibis-engine/src/write/example.rs", example)) throw Error("Unchecked write " + example);
  }
  if (!outside("plugins/example.py", "shutil.copy2(source, target)")) throw Error("Unchecked copy");
  if (!outside("crates/ibis-engine/src/word/steps.rs", "fn another() { document.write(prefs, edits) }")) {
    throw Error("Unchecked Word command");
  }
  const paths = execFileSync("git", ["ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", "crates", "plugins", "native"], { cwd: root, encoding: "utf8" });
  const failures = [];
  for (const path of paths.split("\0")) {
    if (!/^(?:crates\/[^/]+\/src\/.+\.rs|plugins\/.+\.(?:js|mjs|py)|native\/.+\.(?:rs|swift|cs)|crates\/ibis-cli\/src\/word\/.+\.(?:js|ps1))$/.test(path)) continue;
    if (!existsSync(join(root, path))) continue;
    const problem = outside(path, readFileSync(join(root, path), "utf8"));
    if (problem) failures.push(path + " has an unexpected " + problem + " outside the logbook");
  }
  if (failures.length) throw Error(failures.join("\n"));
}
