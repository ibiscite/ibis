import type React from "react";
import { memo, useCallback, useLayoutEffect, useMemo, useRef } from "react";
import type { Density, ProjectStatus, SearchResult } from "../../api";
import { rowClickAction } from "../../copyFeedback";
import { isMac } from "../../platform";
import { PICK_KEYS, ariaKeys } from "../../keys";
import { AddGlyph, TypeIcon } from "../../icons";
import { say } from "../../i18n";
import { PointerButton } from "../../ui/Button";
import { Band } from "../../ui/Band";
import { KeyMark } from "../../ui/HeldKeys";
import { Option } from "../../ui/Option";
import { idKey } from "./choice";
import { abbreviatedAuthors, hiddenMatch, tileName } from "./rows";
import { bibliographyText } from "./useBibliography";

/** Words that tell similar result rows apart (#492): a CSL item type as a short word, or none. */
export const rowWords = { itemType: (type: string): string | null => say("row-item-type", { type }) || null };

/** "et al." in its own isolate, so it keeps its reading order beside a right-to-left name. */
const etAl = () => <bdi>{say("row-et-al")}</bdi>;
/** A spoken pause between parts that sit apart on screen but make one accessible name. */
const pause = <span className="visually-hidden">, </span>;

type RowHandlers = {
  onPointerDown: (e: React.PointerEvent) => void;
  onClick: (index: number, record: SearchResult, e: React.MouseEvent) => void;
  onContext: (index: number, record: SearchResult, e: React.MouseEvent) => void;
  onTileClick: (index: number, record: SearchResult) => void;
};

/** The result list: one option per search result, the highlighted one active.
 * Rows are memoised; moving the highlight re-renders only the rows it leaves and reaches. */
export function ResultList({ ref, results, active, selected, density, hoverAllowed = false, libraryOf, project = null, numbered = { first: 0, count: 0 }, onMouseMove, onChoose, onToggle, onContext }: {
  ref?: React.Ref<HTMLUListElement>;
  results: SearchResult[];
  /** The rows ⌘1–9 picks: the first one's index and how many (useShownRows). */
  numbered?: { first: number; count: number };
  project?: ProjectStatus | null;
  active: number;
  selected: Map<string, SearchResult>;
  density: Density;
  hoverAllowed?: boolean;
  /** The library a row's reference comes from, when more than one is searched; else null. */
  libraryOf: (source: string) => string | null;
  onMouseMove: React.MouseEventHandler<HTMLUListElement>;
  /** A click on a row asked to select, copy or toggle it in the citation. */
  onChoose: (index: number, record: SearchResult, action: "select" | "copy" | "toggle") => void;
  onContext?: (index: number, record: SearchResult) => void;
  /** The row's add/remove tile was clicked. */
  onToggle: (index: number, record: SearchResult) => void;
}) {
  // Where the pointer went down, so a drag that ends on a row does not copy it.
  const pressedAt = useRef<{ x: number; y: number; onControl: boolean } | null>(null);
  // Rows keep the same handlers across renders; they call the newest callbacks.
  const latest = useRef({ onChoose, onToggle, onContext });
  useLayoutEffect(() => { latest.current = { onChoose, onToggle, onContext }; });
  const onPointerDown = useCallback((e: React.PointerEvent) => {
    pressedAt.current = { x: e.clientX, y: e.clientY, onControl: e.target instanceof Element && e.target.closest("[data-pointer-only]") !== null };
  }, []);
  const onClick = useCallback((index: number, record: SearchResult, e: React.MouseEvent) => {
    const start = pressedAt.current;
    pressedAt.current = null;
    const action = rowClickAction({
      shiftKey: e.shiftKey, ctrlKey: e.ctrlKey, metaKey: e.metaKey, altKey: e.altKey, detail: e.detail,
      moved: start ? Math.hypot(e.clientX - start.x, e.clientY - start.y) : 0,
      onControl: start?.onControl || (e.target as Element).closest("button, a, input, select, textarea, [role=button]") !== null,
      selectedText: !(window.getSelection()?.isCollapsed ?? true),
    }, isMac);
    if (action === "none") return;
    latest.current.onChoose(index, record, action);
  }, []);
  const onTileClick = useCallback((index: number, record: SearchResult) => {
    // React Aria consumes the press before the row's copy action.
    pressedAt.current = null;
    latest.current.onToggle(index, record);
  }, []);
  const context = useCallback((index: number, record: SearchResult, e: React.MouseEvent) => {
    e.preventDefault();
    pressedAt.current = null;
    latest.current.onContext?.(index, record);
  }, []);
  const handlers = useMemo<RowHandlers>(() => ({ onPointerDown, onClick, onTileClick, onContext: context }), [onPointerDown, onClick, onTileClick, context]);
  return (
    <ul ref={ref} id="results" role="listbox" aria-label={say("picker-results")} onMouseMove={onMouseMove}>
      {results.map((r, i) => <ResultGroup key={idKey(r.id)} record={r} previous={results[i - 1]}>
        <ResultRow record={r} index={i} active={i === active} added={selected.has(idKey(r.id))}
          density={density} hoverAllowed={hoverAllowed} library={libraryOf(r.source ?? "")} project={bibliographyText(r, project)} handlers={handlers}
          pick={i >= numbered.first && i < numbered.first + numbered.count ? i - numbered.first + 1 : undefined} />
      </ResultGroup>)}
    </ul>
  );
}

function ResultGroup({ record, previous, children }: { record: SearchResult; previous?: SearchResult; children: React.ReactNode }) {
  // The first group's heading is the list's, in the frame's line (PickerResults).
  return <>{record.recent && previous && record.recent !== previous.recent && <Band as="li" role="presentation" className="ui-list-heading">
    <h2 id={`recent-${record.recent}`}>{say("picker-recent-heading", { state: record.recent })}</h2>
  </Band>}{children}</>;
}

/** One search result as an option of the result list. */
export const ResultRow = memo(function ResultRow({ record: r, index: i, active, added, density, hoverAllowed, library, project, pick, handlers }: {
  record: SearchResult;
  index: number;
  active: boolean;
  /** Whether the reference is in the citation being built. */
  added: boolean;
  density: Density;
  hoverAllowed: boolean;
  library: string | null;
  /** This row's key against the bibliography, in words. */
  project?: string | null;
  /** Its number for ⌘1–9, while it is one of the first nine rows in view. */
  pick?: number;
  handlers: RowHandlers;
}) {
  const pickKeys = pick ? PICK_KEYS[pick - 1]! : undefined;
  const compact = density === "compact";
  // A match in the container is always named: the row may shorten the container.
  const why = hiddenMatch(r.matched);
  const year = r.year ?? say("picker-no-date");
  return (
    <Option hoverAllowed={hoverAllowed}
      id={`result-${i}`}
      role="option"
      aria-selected={active}
      aria-describedby={r.recent ? `recent-${r.recent}` : undefined}
      aria-keyshortcuts={pickKeys && ariaKeys(pickKeys, isMac)}
      data-density={density}
      data-citation-selected={added || undefined}
      data-active={active || undefined}
      onPointerDownCapture={handlers.onPointerDown}
      onMouseDown={(e) => {
        // Double-click copies instead of selecting a word; single-press drags remain selectable.
        if (e.detail === 2 && e.button === 0 && !e.ctrlKey && !e.metaKey && !e.shiftKey && !e.altKey) e.preventDefault();
      }}
      onContextMenu={(e) => handlers.onContext(i, r, e)}
      onClick={(e) => handlers.onClick(i, r, e)}
      // The leading tile: the type icon, which gives way to the add (or remove)
      // control on hover and on the active row. An option's children are
      // presentational (ARIA) and must not be focusable, so the control is for
      // the pointer only: no Tab stop, no role, its name in the tooltip.
      // Keyboards use Shift+Enter. While the command key is held, the row's key
      // takes the tile's place (ui/HeldKeys); the year stays.
      icon={<><span className="result-tile">
        <TypeIcon itemType={r.item_type} />
        <PointerButton className="tile-button" hoverAllowed={hoverAllowed}
          title={added ? say("picker-remove-named", { name: tileName(r) }) : say("picker-add-named", { name: tileName(r) })}
          onPress={() => handlers.onTileClick(i, r)}>
          <AddGlyph added={added} />
        </PointerButton>
      </span><KeyMark keys={pickKeys} /></>}
    >
      <span className="result-body" title={r.key || undefined}>
        <span className="result-line">
          <strong className="result-title" dir="auto">{r.sample && <><bdi>{say("setup-sample-label")}</bdi>{" · "}</>}{r.title}</strong>
          {/* Spoken pauses: the parts are separate on screen but one accessible name. */}
          <span className="visually-hidden">, </span>
          {!compact && <><span className="result-year">{year}</span><span className="visually-hidden">, </span></>}
        </span>
        <span className="result-meta">
          {/* Each clipping part takes its own text direction, so Latin text in a
              right-to-left row is cut at its end. Each separator is its own part.
              Compact puts the year among them: author · year · container. */}
          <span className="result-byline">
            {[
              r.authors && <span key="authors" className="result-authors" dir="auto">
                {abbreviatedAuthors(r) ? <><span aria-hidden="true">{r.first_author} {etAl()}</span><span className="visually-hidden">{r.authors}</span></> : r.authors}
              </span>,
              compact && <span key="year" className="result-year">{year}</span>,
              r.container && <span key="container" className="result-container" dir="auto">{r.container}</span>,
            ].filter(Boolean).flatMap((part, at) => at ? [<span key={`separator-${at}`} className="result-separator" aria-hidden="true">{" · "}</span>, <span key={`pause-${at}`} className="visually-hidden">, </span>, part] : [part])}
          </span>
          {library && <>{pause}<span className="result-library" dir="auto">{library}</span></>}
        </span>
        {why && <>{pause}<span className="result-why">{say("picker-matched-in", { field: why })}</span></>}
        {/* Only some search words matched this row: it says so itself, not only its group. */}
        {r.partial && <>{pause}<span className="result-why">{say("picker-closest-match")}</span></>}
        {/* The engine decides a word matched only with a spelling change; the row says so. */}
        {r.typo && !r.partial && <>{pause}<span className="result-why">{say("picker-spelling-match")}</span></>}
        {project && <>{pause}<span className="result-project">{project}</span></>}
        {/* The type in words; the tile's icon is decorative. */}
        {rowWords.itemType(r.item_type) && <span className="visually-hidden">, {rowWords.itemType(r.item_type)}</span>}
        {added && <span className="visually-hidden">, {say("picker-added-to-citation")}</span>}
        {/* The key is searchable and spoken but not drawn: the shelf shows the citation (C4). */}
        {pause}<span className="result-key visually-hidden" dir="ltr">{r.key}</span>
      </span>
    </Option>
  );
});
