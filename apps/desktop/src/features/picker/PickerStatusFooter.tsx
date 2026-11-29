import type * as nativeApi from "../../api";
import type React from "react";
import type { RefObject } from "react";
import type { CitationLineActions } from "./CitationShelf";
import { say } from "../../i18n";
import { zoteroLibraryNames } from "../../LibraryStatusLine";
import type { LibraryStatus, SearchResult } from "../../api";
import { PickerFooter } from "./PickerFooter";
import { PickerLibraryStatus } from "./PickerLibraryStatus";
import { PickerMenu } from "./PickerMenu";
import { libraryOperations, OPERATION_FAILURES } from "./Notices";
import { goBack } from "../../ui/layers";
import type { useZoteroScope } from "./useZoteroScope";
import type { usePickerSource } from "./usePickerSource";
import type { usePickerMenus } from "./usePickerMenus";
import type { usePickerActions } from "./usePickerActions";
import type { usePickerKeys } from "./usePickerKeys";
import type { useCitationRows } from "./useCitationRows";
import type { useRecentReferences } from "./useRecentReferences";
import type { useOperations } from "./useOperations";
import type { useBibliography } from "./useBibliography";
import { libraryMessages } from "../../libraryWords";

export function PickerStatusFooter({
  api, library, scope, sourceState, menus, actions, run, copyChosen, recents,
  operations, altHeld, lastOutcome, emptyAction, project, highlighted, refusal, refusalActions, refusedPresses, peek, citationLine,
}: {
  /** The highlighted reference's details (⌘Y), when there is one. */
  peek?: (() => void) | null;
  citationLine?: RefObject<CitationLineActions | null>;
  project: ReturnType<typeof useBibliography>;
  /** The active row of a key output, the one a missing entry can be copied for. */
  highlighted?: SearchResult;
  api: typeof nativeApi;
  library: LibraryStatus | null | undefined;
  scope: ReturnType<typeof useZoteroScope>;
  sourceState: ReturnType<typeof usePickerSource>;
  menus: ReturnType<typeof usePickerMenus>;
  actions: ReturnType<typeof usePickerActions>;
  run: ReturnType<typeof usePickerKeys>["run"];
  copyChosen: ReturnType<typeof useCitationRows>["copyChosen"];
  recents: ReturnType<typeof useRecentReferences>;
  operations: ReturnType<typeof useOperations>;
  altHeld: boolean;
  lastOutcome: string | null;
  emptyAction?: boolean;
  /** Why the citation cannot be delivered, its fixes, and whether Enter was just refused. */
  refusal?: string | null;
  refusalActions?: React.ReactNode;
  refusedPresses?: number;
}) {
  const { reloadLibrary, useZotero } = api;
  const { groupName, offeredGroups, isChosen, chosenLibraries, toggleLibrary, searchAllLibraries } = scope;
  const { libraryMenuOpen, openLibrary, closeLibrary, input, menuOpen, openMore, closeMore, moreButton, pinned, focusHome, runFromMenu } = menus;
  const { sourceAction, sourceOpen, source, chooseSources, chooseFile, openSource } = sourceState;
  const { failures } = operations;
  const { toggleHighlighted, hints } = actions;
  // Read when More opens, the only time it is shown there.
  const libraryDetail = menuOpen ? libraryMessages.detail(library, Date.now(), (status) => zoteroLibraryNames(status, groupName)) : null;
  return <PickerFooter library={library} groupName={groupName} emptyAction={emptyAction} pending={actions.enterHidden} refusal={refusal} refusalActions={refusalActions} refusedPresses={refusedPresses}
    status={<PickerLibraryStatus library={library} groupName={groupName} isOpen={libraryMenuOpen}
      onOpenChange={(open) => (open ? openLibrary() : closeLibrary())}
      searchRef={input} sourceAction={sourceAction} sourceFailure={sourceOpen.failure !== null}
      statusIcon={source.status_icon ?? null} hideAction={sourceState.libraryChoices}
      rowAction={menuOpen && sourceState.sourceAvailable ? sourceAction.label : undefined}
      zotero={library?.zotero ? {
        offered: ["user" as const, ...offeredGroups.map((group) => ({ group }))], isChosen, chosenCount: chosenLibraries.length,
        name: (choice) => typeof choice === "object" ? groupName(choice.group) : say("picker-my-library"), toggle: toggleLibrary, all: searchAllLibraries,
      } : null}
      actions={{ choose: chooseSources, find: chooseFile, reload: () => runFromMenu("reload", reloadLibrary),
        useZotero: () => runFromMenu("zotero", useZotero), openZotero: () => openSource(true) }}
      listProfiles={api.zoteroProfiles} chooseProfile={api.useZoteroProfile && ((name, savedCopy) => runFromMenu("zotero", async () => api.useZoteroProfile!(name, savedCopy)))}
      groupsFailed={failures.zoteroGroups} failure={sourceOpen.failure?.message ?? [...libraryOperations].filter((operation) => operation !== "zoteroGroups" && failures[operation]).map((operation) => say(OPERATION_FAILURES[operation])).join(" ")} />}

    hints={hints}
    altHeld={altHeld} actions={{ copy: copyChosen, add: toggleHighlighted, escape: () => goBack() }}
    more={
      <PickerMenu isOpen={menuOpen} onOpenChange={(open) => (open ? openMore() : closeMore())}
        buttonRef={moreButton} searchRef={input} libraryDetail={libraryDetail}
        source={sourceState.sourceAvailable ? sourceAction : undefined}
        lastOutcome={lastOutcome}
        project={{ status: project.status, choose: actions.delivery.editorFormat ? null : project.choose, stop: actions.delivery.editorFormat ? null : project.stop,
          copyEntry: highlighted?.project?.state === "missing" && highlighted.project.generation === project.status?.generation
            ? () => { project.copyEntry(highlighted); focusHome(); } : null }}
        pinned={pinned} keepOrder={actions.keepOrder}
        citation={menuOpen && citationLine?.current ? (() => {
          const line = citationLine.current, after = (act: () => void) => () => { menus.leaveOverlays(); act(); };
          return { ...line.state(), focus: after(line.focusLast), edit: after(line.edit), move: (step: -1 | 1) => after(() => line.move(step))(), remove: after(line.remove) };
        })() : null}
        actions={{
          pin: () => run("pin"),
          keys: () => run("keys"),
          format: actions.canChooseFormat ? () => run("format") : null,
          chooseSource: () => run("chooseSource"),
          revealSource: sourceState.sourceAvailable && source.kind === "file" ? () => run("revealSource") : null,
          peek,
          changeLast: actions.canChangeLast ? () => run("changeLast") : null,
          referenceList: actions.referenceList ? { label: actions.referenceList.label, run: actions.referenceList.run } : null,
          settings: () => run("settings"),
          sessionReferences: menus.openSession,
          forgetRecent: recents.forget ? () => { recents.forget!(); focusHome(); } : null,
          quit: () => run("quit"),
        }} />
    } />;
}
