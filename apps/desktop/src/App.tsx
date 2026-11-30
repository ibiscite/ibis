import * as nativeApi from "./api";
import { useNativeEvent } from "./nativeEvents";
import { useTimeout } from "./ui/timers";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { choiceKey, idKey } from "./features/picker/choice";
import { keysFor, matchesAccelerator } from "./keys";
import { isMac } from "./platform";
import { PeekDrawer } from "./features/picker/PeekDrawer";

import { fullStop, say } from "./i18n";
import { usePointerSelection } from "./pointerSelection";
import { isStyle, styleOf } from "./format/outputs";
import { PickerHeader } from "./features/picker/PickerHeader";
import type { FormatExample, FormatPreview } from "./features/picker/FormatMenu";
import { previewOf } from "./format/outputs";
import { PickerScroll } from "./features/picker/PickerScroll";
import { notices } from "./features/picker/Notices";
import { Frame, LineNotice } from "./ui/Frame";
import { PickerPageToken } from "./features/picker/PickerPageToken";
import { PickerResults } from "./features/picker/PickerResults";
import { PickerCitationShelf } from "./features/picker/PickerCitationShelf";
import type { CitationLineActions } from "./features/picker/CitationShelf";
import { PickerStatusFooter } from "./features/picker/PickerStatusFooter";
import { PickerNotices, PickerOverlays } from "./features/picker/PickerOverlays";
import { useOperations } from "./features/picker/useOperations";
import { useShortcutStatus } from "./features/picker/useShortcutStatus";
import { usePickerPreferences } from "./features/picker/usePickerPreferences";
import { useDestination } from "./features/picker/useDestination";
import { useRecentReferences } from "./features/picker/useRecentReferences";
import { useLibrarySearch } from "./features/picker/useLibrarySearch";
import { useCitationOutput } from "./features/picker/useCitationOutput";
import { useZoteroScope } from "./features/picker/useZoteroScope";
import { type PickerPreview, usePickerSession } from "./features/picker/usePickerSession";
import { deriveView, type PickerInputs } from "./features/picker/view";
import { useUpdateProgress } from "./features/picker/useUpdateProgress";
import { usePickerLibrary } from "./features/picker/usePickerLibrary";
import { usePickerMenus } from "./features/picker/usePickerMenus";
import { useUpdateOfferActivity } from "./features/picker/useUpdateOfferActivity";
import { useCitationCopy } from "./features/picker/useCitationCopy";
import { usePickerMove } from "./features/picker/usePickerMove";
import { useAltHeld } from "./ui/useAltHeld";
import { HeldKeys } from "./ui/HeldKeys";
import { useNativeRequests } from "./features/picker/useNativeRequests";
import { usePickerLifecycle } from "./features/picker/usePickerLifecycle";
import { useResultScroll } from "./features/picker/useResultScroll";
import { useShownRows } from "./features/picker/useShownRows";
import { useCitationRows } from "./features/picker/useCitationRows";
import { bibliographyDetail, useBibliography } from "./features/picker/useBibliography";
import { BibliographyCheckFixes, bibliographyCheckNotice } from "./features/picker/BibliographyStatus";
import { useEditorRequest } from "./features/picker/useEditorRequest";
import { usePickerSource } from "./features/picker/usePickerSource";
import { usePickerActions } from "./features/picker/usePickerActions";
import { useCitationInspector } from "./features/picker/useCitationInspector";
import { useShorthandHint } from "./features/picker/useShorthandHint";
import { usePickerKeys } from "./features/picker/usePickerKeys";
import { usePickerDelights } from "./features/picker/usePickerDelights";
import { useEmptyFeedback, useZoomFeedback } from "./ui/Delights";
import { useInterfaceMessages } from "./i18n";
import { PickerShown } from "./features/picker/pickerShown";

// The picker: search, choose one or more references, copy them as a citation.
export function App({ preview }: { preview?: PickerPreview } = {}) {
  const api = nativeApi;
  const pickerSession = usePickerSession(preview);
  const { session, state, send, setQuery, setActive, cancelCopy } = pickerSession;
  const { query, interpretLocators, active, selected, copied, copyError } = state;
  // The page's one hidden mark, from the session: CSS pauses looping animations
  // with it. Unknown counts as hidden, so nothing runs before the opening snapshot.
  useLayoutEffect(() => {
    if (state.shown) delete document.documentElement.dataset.pickerHidden;
    else document.documentElement.dataset.pickerHidden = "";
  }, [state.shown]);
  useLayoutEffect(() => () => { delete document.documentElement.dataset.pickerHidden; }, []);
  const { text } = useInterfaceMessages();
  const emptyFeedback = useEmptyFeedback(`${state.visibility}:${state.interaction}`);
  const zoomFeedback = useZoomFeedback(state.presentation !== null);
  const pointer = usePointerSelection(active, setActive);
  const { resetPointer } = pointer;
  const operations = useOperations();
  const { failures, setFailures, report, perform } = operations;
  const { shortcut, readShortcut } = useShortcutStatus({
    shortcutStatus: api.shortcutStatus, onShortcutStatus: api.onShortcutStatus, report,
  });
  const updateProgress = useUpdateProgress(api, setFailures);
  const preferences = usePickerPreferences(api, { styles: true, report, perform, presentation: state.visibility });
  const { density, quitAfterSaving: quitPreferences } = preferences;
  const editor = useEditorRequest(api);
  const destination = useDestination(session, state, api, { fallback: preferences.format, chooseDefault: preferences.chooseFormat, report, editorFormat: editor.label });
  const { format } = destination;
  const quitAfterSaving = () => quitPreferences(session.afterSaves(2_000));
  const libraryState = usePickerLibrary(api, operations, cancelCopy);
  const { library, settledLibrary, libraryVersion, refreshSnapshot, choosingLibrary, welcomeShown, libraryChoices, showCitations } = libraryState;
  const project = useBibliography(api, report, perform);
  // A waiting editor's format replaces the picker's, so the same choice is asked again.
  // A changed bibliography asks the same questions of a new answer.
  const checkVersion = libraryVersion + editor.version + project.version;
  const delights = usePickerDelights(api, state.presentation, library, preferences.smallSurprises);
  useEffect(() => { if (choosingLibrary) delights.dismiss(); }, [choosingLibrary, delights.dismiss]);
  const recents = useRecentReferences(api.recentReferences, destination.appId, state.session, api.onPreferencesChanged, () => send({ type: "forget-last" }), state.destination.destination);
  const searchState = useLibrarySearch({
    session, state, search: api.search, emptySearch: recents.load, emptyReply: recents.snapshot, app: destination.appId, query, interpretLocators,
    library: settledLibrary, statusFailed: failures.status ?? false, libraryVersion: checkVersion,
  });
  const { queryKey, results, sameSnapshot, ready, list, error, pending: searchPending } = searchState;
  // biome-ignore lint/correctness/useExhaustiveDependencies: new results are the trigger: the pointer must move again before it counts.
  useEffect(resetPointer, [results, resetPointer]);
  // What the screen shows: the selection, otherwise the shown pasted list or
  // highlighted result. It stays put while a newer search runs.
  const statusFailed = failures.status ?? false, remembersLast = preferences.recentCitations === true;
  const pickerInputs: PickerInputs = { fallback: preferences.format, remembersLast, preferencesReady: preferences.ready, library, settledLibrary,
    statusFailed, showCitations, version: checkVersion };
  // Read this render's inputs through the session's owner before asking for a
  // preview. Its last committed view may still belong to an older snapshot.
  const view = deriveView({ ...state, inputs: pickerInputs });
  const shownChoice = view?.offered ?? [];
  // What may be copied: the same, once the shown results answer the current query.
  const chosen = view?.chosen ?? [];
  const output = useCitationOutput({
    session, state, chosen: shownChoice, library: settledLibrary, libraryVersion: checkVersion, format, style: styleOf(format),
    previewFileCitation: api.previewFileCitation, writingContext: destination.contextVersion, contextReady: destination.ready && !project.reading,
  });
  const { formatted, shown, previewProblem, displayedOutput } = output;
  const checkedPreview = shown && typeof shown === "object" ? shown : null;
  const projectRefusal = checkedPreview?.project_refusal ?? null;
  // A file that can't be read is advice beside a key citation, never a gate.
  const projectProblem = checkedPreview && styleOf(format) === null && (project.status?.state === "failed" || project.status?.state === "damaged")
    ? bibliographyDetail(project.status) : null;
  const citationProblem = displayedOutput === "failed" ? previewProblem ?? say("picker-preview-error") : null;
  const menus = usePickerMenus(api, operations, libraryState, cancelCopy);
  const { input, formatButtonRef, setFormatOpen, focusHome } = menus;
  useUpdateOfferActivity(api, state, menus, choosingLibrary);
  const snapshotRevision = library?.revision;
  const { requestCopy, chooseFormat, onFormatOpenChange } = useCitationCopy({
    api, session, state, destination, formatButtonRef, refreshSnapshot, setFormatOpen, practise: delights.practise,
  });
  // What the session hears from preferences and the library's lifecycle.
  // biome-ignore lint/correctness/useExhaustiveDependencies: pickerInputs contains exactly these outside inputs.
  useLayoutEffect(() => {
    send({ type: "picker-inputs", inputs: pickerInputs });
  }, [send, preferences.format, remembersLast, preferences.ready, library, settledLibrary, statusFailed, showCitations, checkVersion]);
  // Last of App's layout effects: every input above has reached the session,
  // so an Enter waiting on an engine answer may copy now.
  useLayoutEffect(() => { send({ type: "committed" }); });
  const sample = Boolean(library?.sample);
  const previousSample = useRef(sample);
  useEffect(() => {
    if (previousSample.current === sample) return;
    previousSample.current = sample;
    send({ type: "sample" });
    focusHome();
  }, [sample, send, focusHome]);
  const { clearNotice } = project;
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new search is the trigger: the notice was about the row before it.
  useEffect(clearNotice, [queryKey, clearNotice]);
  const { read: readDestination } = destination;
  // The editor takes the citation itself, so no app question or paste applies.
  // biome-ignore lint/correctness/useExhaustiveDependencies: each request and end is the trigger.
  useEffect(() => { if (editor.version > 0) readDestination(true, false); }, [editor.version]);
  const { altHeld, setAltHeld } = useAltHeld();
  useNativeRequests(api, query, setQuery, input, state.selected.size);
  usePickerLifecycle({ api, pickerSession, menus, destination, preferences, libraryState, recents, resetPointer, readShortcut, report, setAltHeld });
  usePickerMove(api, pickerSession.session);
  const { resultArea, followKeyboard } = useResultScroll({
    input, active, selectAll: state.selectAll, pointer, selectedSize: selected.size, citationProblem, formatted, format,
  });
  // Success is brief; warnings stay available until explicitly dismissed.
  useTimeout(() => { if (copied) send({ type: "dismiss", copied }); }, preview || !copied || copied.warnings.length > 0 ? null : 2400, copied);
  const rows = useCitationRows({
    api, pickerSession, searchState, chosenKey: output.chosenKey, chosen, showCitations, format, snapshotRevision,
    focusHome, pointer, requestCopy, report,
  });
  const practice = delights.practice;
  // Each Enter on a refused citation is said again, once per press (the bar's
  // alert). The presses belong to this refusal of this citation in this
  // opening, and are forgotten the moment any of them changes: only a press
  // is ever announced, never a citation or reason arriving.
  const refusalOwner = projectRefusal ? `${state.presentation}:${choiceKey(shownChoice)}:${projectRefusal}` : null;
  const [refusedEnter, setRefusedEnter] = useState<{ owner: string; presses: number } | null>(null);
  useLayoutEffect(() => { setRefusedEnter((last) => last && last.owner !== refusalOwner ? null : last); }, [refusalOwner]);
  const refusedPresses = refusalOwner && refusedEnter?.owner === refusalOwner ? refusedEnter.presses : 0;
  const copyChosen = () => {
    if (refusalOwner) setRefusedEnter((last) => ({ owner: refusalOwner, presses: last?.owner === refusalOwner ? last.presses + 1 : 1 }));
    // Enter's outcome in the order the bar names it (enterLabel.ts): an
    // editor's request is sent, never turned into the first-run practice.
    rows.copyChosen(editor.label ? "deliver" : delights.actionForEnter());
  };
  const practiceLine = practice ? practice.pasted === null ? say("picker-practice-offer") : say("picker-practice-pasted", { citation: practice.pasted }) : null;
  const waitingForPractice = practice?.pasted === null && !zoomFeedback && !emptyFeedback.feedback;
  const nothingMatched = Boolean(query) && searchState.resultsQuery === queryKey && results.length === 0 && !error;
  const scope = useZoteroScope({
    library, libraryVersion, menuOpen: menus.libraryMenuOpen, nothingMatched,
    zoteroGroups: api.zoteroGroups, chooseZoteroLibraries: api.useZoteroLibraries, report, perform,
    focusSearch: focusHome,
  });
  const source = usePickerSource({ api, pickerSession, libraryState, menus, results: sameSnapshot ? results : [], altHeld, perform, report });
  const inspector = useCitationInspector(cancelCopy);
  // The tip's example finds the first cited reference, so it is always the person's own.
  const shorthand = useShorthandHint(api, state.presentation, inspector.panel?.kind === "reference",
    (chosen[0]?.first_author || chosen[0]?.key)?.toLocaleLowerCase() ?? null);
  // A failure stays beside the fields that can correct it, in one place, also
  // when the panel takes the list's place.
  const actions = usePickerActions({
    api, pickerSession, menus, libraryState, searchState, destination, shown,
    // The footer names what Enter copies now, or after the running search.
    offered: chosen.length > 0 || searchPending ? shownChoice : [], canPaste: destination.canPaste,
    shortcut, perform, dismissChooser: source.dismissChooser, toggle: rows.toggle,
    // A waiting editor's output replaces the picker's.
    writesStyle: editor.label ? editor.style : isStyle(destination.format),
    practising: practice?.pasted === null, deciding: delights.deciding, refusal: projectRefusal,
  });
  // The format chooser's preview reads the chosen references' keys; it never asks
  // for a preview, which would replace the ticket the shelf copies with. A way to
  // share them asks the engine what the shown citation would copy in it, read-only.
  // A reference's citation key, never its record ID (the engine's, e.g. Zotero's item key).
  const previewKeys = !editor.label && output.ask ? shownChoice.map((item) => item.key).filter(Boolean).join("\u0000") : "";
  const formatPreview = useCallback<FormatPreview>((other) => previewOf(other, shown && typeof shown === "object" && other === shown.effective_output ? shown : null, previewKeys ? previewKeys.split("\u0000") : []), [shown, previewKeys]);
  const receipt = !editor.label ? output.previewReceipt : undefined;
  const formatExample = useMemo<FormatExample | null>(() => receipt ? (other, signal) => nativeApi.citationExample(receipt.ticket, receipt.content_hash, other, signal) : null, [receipt]);
  const commandKeys = useRef<((event: KeyboardEvent) => boolean) | null>(null);
  // The citation line's tokens, for ⌘↓ in Search and the citation's commands in More.
  const citationLine = useRef<CitationLineActions | null>(null);
  // ⌘1–9 picks a row in view, as a double-click on it does, only while the list is shown.
  const { numbered, listRef } = useShownRows(resultArea, results);
  const keys = usePickerKeys({
    api, pickerSession, menus, source, results, showCitations, copyChosen, actions, pointer, followKeyboard,
    quitAfterSaving, commandKeys, citationLine, findOpen: destination.findOpen,
    pick: (number) => {
      const index = numbered.first + number - 1, record = results[index];
      // The list must be drawn for its shortcuts to act.
      const drawn = resultArea.current?.checkVisibility?.() ?? true;
      return ready && showCitations && drawn && number <= numbered.count && record ? () => {
        if (destination.findOpen) source.openReference(record.id, false);
        else rows.onChoose(index, record, "copy");
      } : null;
    },
    onEmptyEnter: () => {
      if (chosen.length > 0 || searchPending || state.pendingCopy) return;
      delights.dismiss();
      emptyFeedback.refuse(text(library?.state === "loading" || library?.state === "reloading" ? "delight-loading" : !library?.has_snapshot ? "delight-no-library" : "delight-empty"));
    },
  });
  // The bibliography check's fixes, beside its refusal in the bar or its problem in the notice line.
  const checkFixes = {
    onRetry: project.retry ? () => { cancelCopy(); project.retry?.(); } : undefined,
    onLocate: project.choose ? () => { cancelCopy(); project.choose?.(); } : undefined,
    disabled: !destination.ready || destination.saving || !ready || searchPending,
  };
  // The bar's action, a token's Enter and the Page field's Enter do what the bar
  // says, as Enter in Search does (usePickerKeys): in Find mode that opens the
  // reference; Alt+Enter in Search still copies.
  const enterChosen = () => { if (destination.findOpen) { if (results.length > 0) source.openSource(false, false); } else copyChosen(); };
  useNativeEvent(api.onWindowSizeSaved, (saved) => report("windowSize", !saved), { failed: () => report("windowSize") });
  // Peek (⌘Y): the highlighted reference's full details under its row, as Quick Look.
  const [peeked, setPeeked] = useState<string | null>(null);
  const peekRecord = showCitations ? results[active] : undefined;
  const peekOpen = Boolean(peekRecord && peeked === idKey(peekRecord.id));
  commandKeys.current = (event) => {
    if (!matchesAccelerator(event, keysFor("peek"), isMac)) return false;
    event.preventDefault();
    setPeeked(peekOpen || !peekRecord ? null : idKey(peekRecord.id));
    return true;
  };

  return (
    <PickerShown value={state.shown}>
    <Frame
      data-selection={showCitations && selected.size > 0 || undefined}
      onScrollCapture={pointer.resetHover}
      notice={[
        // What passes (Undo, a remark, an update) first: it goes by itself.
        <PickerNotices key="passing" state={state} send={send} menus={menus} updateProgress={updateProgress} remark={zoomFeedback ?? emptyFeedback.feedback ?? practiceLine ?? shorthand.hint ?? (searchState.keptWords ? say("picker-kept-words") : null) ?? delights.feedback} passive={!zoomFeedback && !emptyFeedback.feedback && !practiceLine && !shorthand.hint && delights.passive} onRemarkPassed={waitingForPractice ? undefined : () => { if (zoomFeedback) return; if (emptyFeedback.feedback) emptyFeedback.clear(); else if (practiceLine) delights.endPractice(); else if (shorthand.hint) shorthand.dismiss(); else delights.dismiss(); }} />,
        ...notices({ projectNotice: project.notice, editorNotice: editor.label, library, failures: { ...failures, recentHistory: recents.forgetFailed },
          // A refused citation's reason is the bar's, said once there.
          error: error ?? destination.readProblem, copyError: copyError === projectRefusal ? null : copyError, copied, missing: ready ? list?.missing : undefined,
          confirmation: state.copyNotice, onDismissCopied: () => send({ type: "dismiss" }) }),
        bibliographyCheckNotice({ refused: Boolean(projectRefusal), problem: projectProblem, ...checkFixes }),
        shortcut?.error && <LineNotice key="shortcut">
          {`${shortcut.registered ? say("picker-shortcut-not-used", { reason: fullStop(shortcut.error) })
            : say("picker-shortcut-unavailable", { shortcut: shortcut.shortcut, reason: fullStop(shortcut.error) })}${shortcut.desktop && !welcomeShown ? ` ${shortcut.desktop.guidance}` : ""}`}
        </LineNotice>,
      ].filter(Boolean)}
      bar={<PickerStatusFooter
          refusal={projectRefusal} refusedPresses={refusedPresses}
          refusalActions={<BibliographyCheckFixes {...checkFixes} />}
          api={api} library={library} scope={scope} sourceState={source} menus={menus} actions={actions} run={keys.run} citationLine={citationLine}
          copyChosen={enterChosen} recents={recents}
          operations={operations} altHeld={altHeld}  emptyAction={emptyFeedback.shaking} lastOutcome={state.lastOutcome}
          project={project} highlighted={ready && styleOf(format) === null ? results[active] : undefined}
          peek={peekRecord ? () => setPeeked(idKey(peekRecord.id)) : null} />}
      search={<PickerHeader
        hidden={welcomeShown} yours={preferences.format} preview={formatPreview} example={formatExample}
        onResetPosition={api.resetWindowPosition}
        inputRef={input} query={query}
        pageToken={<PickerPageToken
          usingLocator={actions.usingLocator} prepared={actions.prepared} canApplyLocator={actions.canApplyLocator}
          changeLocator={rows.changeLocator} send={send} focusHome={focusHome} />}
        onQueryChange={(value) => { delights.dismiss(); pointer.resetHover(); setQuery(value); }}
        expanded={results.length > 0 && showCitations}
        activeDescendant={showCitations && results[active] ? `result-${active}` : undefined}
        format={format} formatLabel={destination.formatLabel} formatButtonRef={formatButtonRef} delivery={actions.delivery}
        app={destination.app} formatScope={destination.formatScope} rememberedFor={destination.rememberedFor} formatSource={destination.source} formatPick={destination.pick}
        writing={destination.writing} usualFormat={destination.usualFormat} onUseUsual={destination.useUsual} onWritings={!editor.label && destination.offersProjects ? menus.openProjects : undefined}
        onFormatOpenChange={onFormatOpenChange}
        pasteChoices={destination.pasteChoices}
        onPasteChange={(paste) => { const asked = state.pendingCopy?.question === "open"; send({ type: "question", answer: "cancel" }); destination.choosePaste(paste, asked); }}
        formatDisabled={!destination.canChooseFormat}
        showFormat={!libraryChoices && (library === null || Boolean(library?.has_snapshot))}
        styles onFormatChange={chooseFormat}
      />}
    >
      <PickerScroll onFileDrag={api.onFileDrag} presentation={state.visibility}>
        <PickerResults
          api={api} libraryState={libraryState} searchState={searchState} state={state} source={source} scope={scope}
          shortcut={shortcut} perform={perform} focusHome={focusHome} pointer={pointer} rows={{ ...rows, onChoose: (index, reference, action) => {
            if (destination.findOpen && action === "copy" && searchState.ready) source.openReference(reference.id, false);
            else rows.onChoose(index, reference, action);
          } }}
          density={density} resultArea={resultArea} listRef={listRef} setQuery={setQuery} peck={delights.peck}
          project={styleOf(format) === null ? project.status : null} numbered={numbered} referenceList={actions.referenceList} />
      </PickerScroll>
      {/* Keep the selection live region mounted when choices remove citation controls. */}
      <PickerCitationShelf
        state={state} send={send} showCitations={showCitations} results={results} output={output} chosen={shownChoice}
        changeReference={rows.changeReference} copyChosen={enterChosen} libraryOf={scope.libraryOf} format={format} input={input} inspector={inspector} citationLine={citationLine}
        deliverable={!searchPending && preferences.ready && library?.state !== "reloading" && destination.ready && !destination.saving} />
      <PickerOverlays api={{ ...api, editWriting: destination.editWriting! }} format={format} style={styleOf(format)} menus={menus} bindings={actions.bindings} />
      <HeldKeys />
      {peekRecord && peekOpen && <PeekDrawer record={peekRecord} onClose={() => setPeeked(null)} />}
    </Frame>
    </PickerShown>
  );
}
