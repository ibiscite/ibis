/** Reader pages and rendering for the canvas prototype. */
export type PageSource = {
  /** Stable for one opening of one file: a content hash for a PDF. */
  id: string;
  /** Printed labels in PDF order; null where the page has no citable label. */
  labels: readonly (string | null)[];
  /** Draws page `index` into `into` and returns how to stop: a render that
   * leaves the view is cancelled, never drawn late. */
  draw: (index: number, into: HTMLElement) => () => void;
};

const words = ["garden", "lantern", "orchard", "evening", "path", "quiet", "map", "cloud", "harbour", "season", "letter", "field", "light", "river", "walk", "notebook"];
/** Invented text only: a sentence made from page and line numbers. */
function sentence(page: number, line: number) {
  const pick = (n: number) => words[(page * 7 + line * 3 + n) % words.length];
  return `The ${pick(0)} beside the ${pick(1)} keeps a ${pick(2)} of ${pick(3)} and ${pick(4)}, as the ${pick(5)} turns toward the ${pick(6)}.`;
}

/** An invented book for the canvas and tests: Roman front matter, two pages
 * without a printed number, then numbered pages from `first`. */
export function inventedSource(id = "invented", first = 415, count = 24): PageSource {
  const labels = Array.from({ length: count }, (_, index) => index < 2 ? ["xi", "xii"][index]! : index < 4 ? null : String(first + index - 4));
  return {
    id, labels,
    draw(index, into) {
      const page = document.createElement("div");
      page.className = "invented-page";
      const heading = document.createElement("h4");
      heading.textContent = index < 2 ? "Preface" : index < 4 ? "Plates" : `Chapter ${Math.floor((index - 4) / 6) + 1}`;
      page.append(heading);
      for (let line = 0; line < 9; line++) {
        const paragraph = document.createElement("p");
        paragraph.textContent = `${sentence(index, line)} ${sentence(index, line + 9)}`;
        page.append(paragraph);
      }
      const folio = document.createElement("span");
      folio.className = "invented-folio";
      folio.textContent = labels[index] ?? "";
      page.append(folio);
      into.replaceChildren(page);
      return () => into.replaceChildren();
    },
  };
}
