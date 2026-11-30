import { createContext, useContext, useEffect, useState, type ComponentType, type KeyboardEventHandler, type ReactNode, type Ref } from "react";
import { citationDetails, isCancelled } from "../../api";
import type { CitedWarning, Preview, FormDetails } from "../../bindings";
import { composing } from "../../composition";
import { Icon } from "../../icons";
import { say, warningText } from "../../i18n";
import { CitationDetails } from "../../ui/CitationDetails";
import { Inspector } from "../../ui/Inspector";
import { Drawer } from "../../ui/Drawer";
import { Switch } from "../../ui/Switch";
import type { CitationDetailsChange, CitationReference } from "./choice";
import type { InspectorPanel } from "./useCitationInspector";

/** `entry` explains output that depends on the whole document: its short name and its sentence.
 * The warnings are the output's and the closest matches, each about the reference at its item. */
export type CitationNotes = { entry: { short: string; text: string } | null; output: readonly CitedWarning[]; closest: readonly CitedWarning[] };

export type CitationEditorProps = {
  ref: Ref<HTMLElement>; id: string; label: string; heading: string; byline?: string;
  reference: CitationReference | undefined;
  keepOrder: { checked: boolean; onChange: (on: boolean) => void } | null;
  renderFields: (locatorAction?: ReactNode) => ReactNode;
  notes: ReactNode;
  onChange?: (reference: CitationReference, change: CitationDetailsChange) => void;
  onKeyDown: KeyboardEventHandler<HTMLElement>;
  onClose: () => void;
};

export function CitationDrawer({ ref, id, label, heading, byline, keepOrder, renderFields, notes, onKeyDown, onClose }: CitationEditorProps) {
  return <Drawer ref={ref} id={id} label={label} className="citation-drawer" onClose={onClose} onKeyDown={onKeyDown}
    lead={<>
      <header className="ui-drawer-heading">
        <h2><bdi dir="auto">{heading}</bdi></h2>
        {byline && <p><bdi dir="auto">{byline}</bdi></p>}
      </header>
      {notes}
    </>}>
    {renderFields()}
    {keepOrder && <label className="ui-drawer-foot"><span>{say("picker-keep-my-order")}</span>
      <Switch aria-label={say("picker-keep-my-order")} isSelected={keepOrder.checked} onChange={keepOrder.onChange} /></label>}
  </Drawer>;
}

/** The canvas can supply a prototype layout for the live citation fields. */
export const CitationEditorLayout = createContext<ComponentType<CitationEditorProps>>(CitationDrawer);

/** The details of one reference, or the notes on its citation. The column's
 * controls never move: everything that grows with the output sits beside them. */
export function CitationInspector({ ref, id, panel, keepOrder, heading, reference, index, selected, previewReceipt, output, failure, notes, onChange, onSubmit, onRemove, onClose }: {
  ref: Ref<HTMLElement>; id: string; panel: InspectorPanel; heading: string;
  /** Keep My Order, at the foot only where the style may sort. */
  keepOrder: CitationEditorProps["keepOrder"];
  reference: CitationReference | undefined; index: number; selected: boolean; previewReceipt?: Preview;
  /** Which output the citation is in; a page edit leaves it the same. */
  output: string;
  failure: string | null; notes: CitationNotes;
  onChange?: (reference: CitationReference, change: CitationDetailsChange) => void;
  onSubmit?: () => void;
  onRemove: (reference: CitationReference) => void; onClose: () => void;
}) {
  const [details, setDetails] = useState<{ receipt: Preview; output: string; value: FormDetails | "failed" }>();
  const editing = panel.kind !== "warnings";
  const Editor = useContext(CitationEditorLayout);
  useEffect(() => {
    if (!editing || !previewReceipt || index < 0) return;
    let live = true;
    const controller = new AbortController();
    void citationDetails(previewReceipt.ticket, previewReceipt.content_hash, index, controller.signal).then(
      (value) => { if (live) setDetails({ receipt: previewReceipt, output, value }); },
      (error) => { if (live && !isCancelled(error)) setDetails({ receipt: previewReceipt, output, value: "failed" }); },
    );
    return () => { live = false; controller.abort(); };
  }, [editing, previewReceipt, index, output]);
  const problem = failure && <p role="alert" tabIndex={0} className="inspector-citation inspector-problem"><Icon name="warning" />{failure}</p>;
  if (!editing) {
    const { entry, output, closest } = notes;
    return <Inspector ref={ref} id={id} label={say("picker-citation-warnings")} heading={say("picker-citation-warnings")} closeLabel={say("key-close")} readOnly onClose={onClose}>
      {entry && <><h3>{entry.short}</h3><p>{entry.text}</p></>}
      {output.map((warning, i) => <p key={`output-${i}`}>{warningText(warning)}</p>)}
      {closest.length > 0 && <h3>{say("picker-closest-matches")}</h3>}
      {closest.map((warning, i) => <p key={`partial-${i}`}>{warningText(warning)}</p>)}
      {problem}
    </Inspector>;
  }
  const form = reference?.form ?? "normal";
  // Examples stay while the next arrive, so typing a page never flickers. The
  // rest of an older answer says nothing about the citation now being made,
  // unless this output has no forms at all, which a page cannot change.
  const choices = !details || details.value === "failed" || details.receipt === previewReceipt
    || details.output === output && details.value.forms.every((choice) => choice.reason) ? details?.value
    : { current_form: form, forms: details.value.forms.map((choice) => ({ ...choice, reason: null })) };
  const byline = reference ? [reference.authors, reference.container, reference.year].filter(Boolean).join(" · ") : undefined;
  const renderFields = (locatorAction?: ReactNode) => reference && onChange && <CitationDetails autoFocus locator={reference.locator ?? null} form={form} choices={choices}
    locatorAction={locatorAction}
    onLocatorChange={(locator) => onChange(reference, { locator: locator && { ...locator, input: "editor" } })}
    onFormChange={(form) => onChange(reference, { form })}
    prefix={reference.prefix ?? ""} suffix={reference.suffix ?? ""}
    onPrefixChange={(prefix) => onChange(reference, { prefix })} onSuffixChange={(suffix) => onChange(reference, { suffix })} onSubmit={onSubmit} />;
  // A token's details say only what is about it: the output's own note, then the
  // warnings about this reference, never another's.
  const own = reference ? [...notes.output, ...notes.closest].filter((warning) => warning.item === index).map((warning) => warningText(warning)) : [];
  const notesShown = [...notes.entry ? [notes.entry.text] : [], ...own].map((note, i) => <p key={i}>{note}</p>);
  const removeKeys = (event: React.KeyboardEvent<HTMLElement>) => {
    const target = event.target as HTMLElement;
    if (event.key !== "Delete" || event.repeat || composing(event) || target.matches("input, textarea, [contenteditable]") || !reference || !selected) return;
    event.preventDefault(); onRemove(reference);
  };
  return <Editor ref={ref} id={id} label={reference ? say("citation-details-details", { reference: reference.title || reference.key }) : say("picker-citation-details")}
    heading={reference?.title || heading} byline={byline || undefined} reference={reference} keepOrder={keepOrder} renderFields={renderFields}
    notes={<>{problem}{notesShown}</>} onChange={onChange} onKeyDown={removeKeys} onClose={onClose} />;
}
