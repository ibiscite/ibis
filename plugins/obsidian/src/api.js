// SPDX-License-Identifier: MIT
/**
 * What other plugins and scripts can ask of Ibis, as
 * `app.plugins.plugins.ibis.api.v1`. Templater, QuickAdd and Dataview scripts
 * use it to search, cite and list references without their own copy of Ibis.
 */
function api(plugin) {
  const asReference = async (one) => {
    if (typeof one !== "string") return one;
    const shown = await lookUp(plugin, one.replace(/^@/, ""), true);
    if (!shown) throw new Error(word("notInLibraries", { key: `@${one.replace(/^@/, "")}` }));
    return reference({ item: shown });
  };
  return Object.freeze({
    /** References matching words, a key or a DOI, best first. */
    search: (query, options = {}) => plugin.engine.call("search", {
      query:String(query), limit:options.limit || 20, interpret_locator:true,
    }).then(answer => answer.hits.map(hit => reference(hit, answer.shorthand))),
    /** The citation for references from search, or citation keys, as Obsidian writes it. */
    cite: async (references) => cite(plugin, await Promise.all([].concat(references).map(asReference))),
    /** Opens the picker; answers the chosen citation's text, or null. */
    pick: () => pick(plugin),
    /** A text's citations and reference list in the style its note names. */
    written: (text, path) => written(plugin, String(text), path),
    /** A text as a finished document reads it: citations in its style, notes as footnotes, and its reference list. */
    finished: (text, path) => finished(plugin, String(text), path),
    /** A note's reference list in its style, one Markdown entry each. */
    references: async (path) => {
      const file = plugin.app.vault.getAbstractFileByPath(path);
      if (!(file instanceof TFile)) throw new Error(word("noNoteAt", { path }));
      const found = await written(plugin, await plugin.app.vault.cachedRead(file), path);
      return found.entries.map((entry) => markdown(entryRuns(entry)));
    },
  });
}
