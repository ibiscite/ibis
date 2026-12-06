// Release notes for a numbered release (#450), used by .github/workflows/preview.yml.
//
//   node scripts/release-notes.mjs <tag> <generated-notes-file> [<style-notes-file>] [<contract-notes-file>]
//     Prints the notes for the release: one plain line, a download table, the
//     unsigned-install note, then the Release Please change list without its
//     greeting, commit hashes or long links, and the citation styles whose
//     output changed (scripts/style-sweep.mjs release) and the contract changes
//     (scripts/contract-compat.mjs --notes). Notes that already have a
//     download table are printed unchanged, so publishing twice is harmless.

import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const DOWNLOADS = [
  ["macOS, Apple silicon (M1 and later)", "Ibis-macOS-Apple-silicon.dmg"],
  // Checked before publishing but never started: no Intel Mac runs the release (#227).
  ["macOS, Intel", "Ibis-macOS-Intel.dmg", " (built and checked, but not run on an Intel Mac before release)"],
];

// The command line on its own, for people, scripts and AI agents.
const COMMAND_LINE = ["ibis-macOS-Apple-silicon.tar.gz", "ibis-macOS-Intel.tar.gz"];

const GITHUB_RELEASE_BODY_LIMIT = 125_000;

export function changes(generated) {
  const lines = [];
  // A change merged twice, or listed under two commits, appears once.
  const seen = new Set();
  for (const raw of generated.split("\n")) {
    const line = raw.trimEnd();
    if (/^:robot:|^---$|^## \d/.test(line)) continue;
    const heading = line.match(/^### (.+)/);
    if (heading) {
      lines.push("", `**${heading[1]}**`, "");
      continue;
    }
    const item = line.match(/^[*-] (.+)/);
    if (!item) continue;
    const text = item[1]
      .replace(/ \(\[[0-9a-f]{7,40}\]\([^)]*\)\)/g, "")
      .replace(/, closes \[#\d+\]\([^)]*\)(, \[#\d+\]\([^)]*\))*/g, "")
      .replace(/\[#(\d+)\]\([^)]*\)/g, "#$1")
      .replace(/^\*\*([^*]+):\*\* /, "$1: ");
    const entry = `- ${text.charAt(0).toUpperCase()}${text.slice(1)}`;
    if (seen.has(entry)) continue;
    seen.add(entry);
    lines.push(entry);
  }
  return lines.join("\n").replace(/\n{3,}/g, "\n\n").trim();
}

export function releaseNotes(tag, generated, repo = "ibiscite/ibis", styles = "", contract = "") {
  if (/^## Download$/m.test(generated)) return generated;
  const base = `https://github.com/${repo}/releases/download/${tag}`;
  const rows = DOWNLOADS.map(([system, file, extra = ""]) => `| ${system} | [${file}](${base}/${file})${extra} |`);
  const commandLine = COMMAND_LINE.map((file) => `[${file}](${base}/${file})`).join(" · ");
  const list = changes(generated);
  const upgrade = /^v0\.3\./.test(tag)
    // Before 1.0, settings may reset; release notes say so.
    ? "\n**Good to know:** Format choices made in an earlier version start fresh; choose them again.\n"
    : /^v0\.2\./.test(tag) ? "\n**macOS shortcut:** the default is now Command+Shift+Y. Ibis keeps every explicitly stored shortcut, including Control+Command+R. To keep that old chord, set `\"shortcut\": \"Control+Command+R\"`. To use the new default, remove the `shortcut` setting and restart Ibis. Windows and Linux keep Ctrl+Shift+Y.\n" : "";
  const render = (contractDetails) => `Ibis ${tag.replace(/^v/, "")}: press a shortcut in any app, find a reference, and copy its citation.

## Download

| System | File |
|---|---|
${rows.join("\n")}

**Command line:** ${commandLine}. Unpack it and put \`ibis\` on your PATH; \`ibis --help\` lists what it does.

**AI assistants:** [ibis-mcp-macOS.mcpb](${base}/ibis-mcp-macOS.mcpb) installs Ibis in Claude Desktop with a double-click. For every other assistant, see [set up your assistant](https://ibiscite.org/setup).

For Windows and Linux, see the native packages in [Ibis Nightly](https://github.com/${repo}/releases/tag/nightly) or the numbered preview [Ibis 0.3.13](https://github.com/${repo}/releases/tag/v0.3.13).

If macOS says it cannot check the app, open System Settings → Privacy & Security and choose Open Anyway.
${upgrade}

Tell us what works and what doesn't: [report a problem or suggest an idea](https://github.com/${repo}/issues/new/choose).

## Changes
${list ? `\n${list}\n` : "\nSee the commits since the previous release.\n"}${[styles, contractDetails].map((part) => (part.trim() ? `\n${part.trim()}\n` : "")).join("")}
<details>
<summary>Verify a download</summary>

- Checksums: compare \`shasum -a 256 <file>\` with the \`SHA256SUMS-*.txt\` files below.
- Provenance: \`gh attestation verify <file> --repo ${repo} --source-ref refs/tags/${tag} --signer-workflow ${repo}/.github/workflows/preview.yml\`
- What it contains: each package's CycloneDX SBOM is attached below (\`Ibis-<system>.cdx.json\` for the app, \`ibis-<system>-cli.cdx.json\` for the command line) and attested to it: add \`--predicate-type https://cyclonedx.org/bom\` to the command above.

</details>
`;
  const notes = render(contract);
  if (!contract.trim() || notes.length <= GITHUB_RELEASE_BODY_LIMIT) return notes;

  const summary = contract.trim().split("\n\n", 2).join("\n\n");
  const compact = render(`${summary}\n\nThe full comparison exceeds GitHub's release notes limit. To see it, run \`node scripts/contract-compat.mjs --base refs/tags/<baseline>\` from this release's checkout, using the tag above.`);
  return compact.length <= GITHUB_RELEASE_BODY_LIMIT ? compact : render("");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [tag, file, styles, contract] = process.argv.slice(2);
  if (!/^v\d+\.\d+\.\d+$/.test(tag ?? "") || !file) {
    console.error("usage: node scripts/release-notes.mjs vX.Y.Z <generated-notes-file> [<style-notes-file>]");
    process.exit(2);
  }
  const styleNotes = styles ? readFileSync(styles, "utf8") : "";
  // The contract report is optional: a release without one still publishes.
  const contractNotes = contract && existsSync(contract) ? readFileSync(contract, "utf8") : "";
  process.stdout.write(releaseNotes(tag, readFileSync(file, "utf8"), process.env.GITHUB_REPOSITORY || undefined, styleNotes, contractNotes));
}
