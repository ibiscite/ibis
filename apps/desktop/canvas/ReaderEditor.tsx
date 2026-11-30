import { useState } from "react";
import { CitationDrawer, type CitationEditorProps } from "../src/features/picker/CitationInspector";
import { Reader } from "../src/features/reader/Reader";
import { inventedSource } from "../src/features/reader/source";
import { say } from "../src/i18n";
import { Button } from "../src/ui/Button";
import { Inspector } from "../src/ui/Inspector";

/** The invented book is the same for every reference (decision 0038). */
const book = inventedSource();

export function ReaderEditor(props: CitationEditorProps) {
  const [reading, setReading] = useState(false);
  const { ref, id, label, heading, byline, reference, renderFields, notes, onChange, onClose, onKeyDown } = props;
  if (!reference || !onChange) return <CitationDrawer {...props} />;
  if (!reading) return <CitationDrawer {...props} renderFields={() => renderFields(
    <Button variant="quiet" size="small" className="citation-reveal" onPress={() => setReading(true)}>{say("reader-show")}</Button>,
  )} />;
  return <Inspector ref={ref} id={id} label={label} heading={heading} byline={byline} closeLabel={say("key-close")} onClose={onClose} reading
    footer={<div className="inspector-actions"><hr /><Button variant="quiet" className="inspector-action" aria-expanded onPress={() => setReading(false)}><span>{say("reader-hide")}</span></Button></div>}
    document={<Reader key={book.id} source={book} title={reference.title || reference.key} page={reference.locator?.term === "page" ? reference.locator.value : ""}
      onPageChange={(value) => onChange(reference, { locator: value ? { term: "page", value, input: "editor" } : null })} />}
    onKeyDown={onKeyDown}>{renderFields()}{notes}</Inspector>;
}
