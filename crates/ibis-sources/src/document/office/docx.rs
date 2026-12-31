//! WordprocessingML: text lives in `w:t` inside runs (`w:r`), split wherever
//! the formatting or an edit history changes. A replacement splits the run
//! it starts in and takes that run's properties.
use super::archive::Archive;
use super::xml::{
    Capture, Child, Events, Frames, Instruction, Plan, Segment, WORD, attribute, escape, ordered, reference,
};
use super::{Bibliography, Part, Refusal};
use ibis_core::contract::{DisplayRun, Script};
use quick_xml::Writer;
use quick_xml::events::Event;
use std::io::Write;

pub(super) const BODY: &str = "word/document.xml";

/// `CT_RPr`'s sequence, which Word reads strictly.
const RUN_ORDER: &[&str] = &[
    "w:rStyle",
    "w:rFonts",
    "w:b",
    "w:bCs",
    "w:i",
    "w:iCs",
    "w:caps",
    "w:smallCaps",
    "w:strike",
    "w:dstrike",
    "w:outline",
    "w:shadow",
    "w:emboss",
    "w:imprint",
    "w:noProof",
    "w:snapToGrid",
    "w:vanish",
    "w:webHidden",
    "w:color",
    "w:spacing",
    "w:w",
    "w:kern",
    "w:position",
    "w:sz",
    "w:szCs",
    "w:highlight",
    "w:u",
    "w:effect",
    "w:bdr",
    "w:shd",
    "w:fitText",
    "w:vertAlign",
    "w:rtl",
    "w:cs",
    "w:em",
    "w:lang",
    "w:eastAsianLayout",
    "w:specVanish",
    "w:oMath",
];
/// `CT_PPr`'s sequence.
const PARAGRAPH_ORDER: &[&str] = &[
    "w:pStyle",
    "w:keepNext",
    "w:keepLines",
    "w:pageBreakBefore",
    "w:framePr",
    "w:widowControl",
    "w:numPr",
    "w:suppressLineNumbers",
    "w:pBdr",
    "w:shd",
    "w:tabs",
    "w:suppressAutoHyphens",
    "w:kinsoku",
    "w:wordWrap",
    "w:overflowPunct",
    "w:topLinePunct",
    "w:autoSpaceDE",
    "w:autoSpaceDN",
    "w:bidi",
    "w:adjustRightInd",
    "w:snapToGrid",
    "w:spacing",
    "w:ind",
    "w:contextualSpacing",
    "w:mirrorIndents",
    "w:suppressOverlap",
    "w:jc",
    "w:textDirection",
    "w:textAlignment",
    "w:textboxTightWrap",
    "w:outlineLvl",
    "w:divId",
    "w:cnfStyle",
    "w:rPr",
    "w:sectPr",
];

/// The body first, then notes, comments, headers and footers.
pub fn scan(archive: &mut Archive<'_>, frames: &mut Frames) -> Result<(), Refusal> {
    let body = archive.text(BODY)?.ok_or(Refusal::Unsupported)?;
    frames.files.push(BODY.to_owned());
    walk(&body, Part::Body, frames, None)?;
    let others: Vec<(String, Part)> = archive
        .names()
        .filter_map(|name| story_part(name).map(|part| (name.to_owned(), part)))
        .collect();
    for (name, part) in others {
        if let Some(xml) = archive.text(&name)? {
            frames.files.push(name);
            walk(&xml, part, frames, None)?;
        }
    }
    Ok(())
}

pub(super) fn story_part(name: &str) -> Option<Part> {
    let file = name.strip_prefix("word/")?.strip_suffix(".xml")?;
    match file.trim_end_matches(|c: char| c.is_ascii_digit()) {
        "footnotes" | "endnotes" => Some(Part::Note),
        "comments" => Some(Part::Comment),
        "header" | "footer" => Some(Part::Header),
        _ => None,
    }
}

pub fn write(archive: &mut Archive<'_>, plan: &Plan<'_>) -> Result<Vec<u8>, Refusal> {
    let body = archive.text(BODY)?.ok_or(Refusal::Unsupported)?;
    let mut frames = Frames::default();
    let mut writer = Writer::new(Vec::with_capacity(body.len() + 4096));
    let inserted = walk(&body, Part::Body, &mut frames, Some((plan, &mut writer)))?;
    if inserted != plan.edits.citations.len() + plan.edits.marks.len() {
        return Err(Refusal::Mismatch);
    }
    let body = String::from_utf8(writer.into_inner()).map_err(|_| Refusal::Damaged)?;
    archive.rewrite(&[(BODY, body)])
}

/// The paragraph being replaced by the reference list.
struct Swallow {
    depth: usize,
    paragraph: Vec<Child>,
    run: Option<Vec<Child>>,
}

/// Read one part's paragraphs into `frames`; with a plan, write the part
/// with it applied. Returns how many replacements were written.
fn walk(
    xml: &str,
    part: Part,
    frames: &mut Frames,
    mut out: Option<(&Plan<'_>, &mut Writer<Vec<u8>>)>,
) -> Result<usize, Refusal> {
    let plan = out.as_ref().map(|(plan, _)| *plan);
    let mut events = Events::new(xml);
    let mut stack: Vec<Vec<u8>> = Vec::new();
    let mut boxes = 0_usize;
    let mut hidden = 0_usize;
    let mut run: Vec<Child> = Vec::new();
    let mut hidden_run = false;
    let mut capture: Option<(Capture, bool)> = None;
    let mut swallow: Option<Swallow> = None;
    let mut appended = false;
    let mut inserted = 0;
    // The fields around this place: the code, and the live citation it is.
    let mut fields: Vec<(Instruction, Option<usize>)> = Vec::new();
    loop {
        let event = events.next()?;
        if matches!(event, Event::Eof) {
            break;
        }
        let name = events.name(&event, if out.is_some() { &[WORD] } else { &[] })?;
        let name = name.as_bytes();
        let parent = stack.last().map(Vec::as_slice);
        if let Event::Start(element) | Event::Empty(element) = &event
            && name == b"w:vanish"
            && parent == Some(b"w:rPr")
            && stack.get(stack.len().saturating_sub(2)).map(Vec::as_slice) == Some(b"w:r")
        {
            let hidden = !matches!(
                events.attribute(element, "w:val")?.as_deref(),
                Some("false" | "0" | "off")
            );
            if hidden != hidden_run {
                frames.opaque(hidden);
                hidden_run = hidden;
            }
        }
        if plan.is_none() {
            follow(&events, &event, name, parent, frames, &mut fields)?;
        }
        // The bibliography replaces the whole paragraph. Its visible text can
        // be just the marker even when it also anchors a note, drawing or field.
        if swallow.is_some()
            && matches!(event, Event::Start(_) | Event::Empty(_))
            && (hidden_run
                || capture.is_none()
                    && !matches!(
                        name,
                        b"w:pPr" | b"w:r" | b"w:rPr" | b"w:t" | b"w:tab" | b"w:proofErr" | b"w:lastRenderedPageBreak"
                    ))
        {
            return Err(Refusal::Unsupported);
        }
        // Properties of the current run, or of the paragraph being replaced.
        if let Some((open, paragraph)) = &mut capture
            && !open.take(&event)?
        {
            let children = std::mem::take(&mut open.children);
            match (swallow.as_mut(), *paragraph) {
                (Some(swallow), true) => swallow.paragraph = children,
                _ => run = children,
            }
            capture = None;
        }
        let mut write = true;
        // The reference list goes before the body's own section properties.
        let append = |name: &[u8], parent: Option<&[u8]>| {
            (name == b"w:sectPr" && parent == Some(b"w:body".as_slice())) || name == b"w:body"
        };
        match &event {
            Event::Start(element) => {
                match name {
                    b"w:p" => {
                        let index = frames.open(if hidden > 0 {
                            Part::Hidden
                        } else if boxes > 0 && matches!(part, Part::Body | Part::Note) {
                            Part::TextBox
                        } else {
                            part
                        })?;
                        if plan.is_some_and(|plan| plan.edits.bibliography.at == Some(index)) {
                            swallow = Some(Swallow {
                                depth: stack.len(),
                                paragraph: Vec::new(),
                                run: None,
                            });
                        }
                    }
                    b"w:txbxContent" => boxes += 1,
                    // Word shows the choice; the fallback repeats it for older readers.
                    // Track Changes keeps moved-away runs under w:moveFrom.
                    b"mc:Fallback" | b"w:moveFrom" => {
                        hidden += 1;
                        frames.opaque(true);
                    }
                    b"w:r" => run.clear(),
                    b"w:rPr" if parent == Some(b"w:r") => {
                        let retained = swallow.as_ref().map_or(stack.len() - 1, |s| s.depth);
                        capture = Some((events.capture(retained)?, false));
                    }
                    b"w:pPr"
                        if parent == Some(b"w:p") && swallow.as_ref().is_some_and(|s| stack.len() == s.depth + 1) =>
                    {
                        capture = Some((events.capture(swallow.as_ref().ok_or(Refusal::Damaged)?.depth)?, true));
                    }
                    b"w:t" if parent == Some(b"w:r") => {
                        let preserve = attribute(element, b"xml:space")?.as_deref() == Some("preserve");
                        let mut original = vec![event.clone().into_owned()];
                        let mut text = String::new();
                        let start = events.source().end;
                        loop {
                            let inner = events.next()?;
                            match &inner {
                                Event::Text(chunk) => text.push_str(&chunk.xml10_content()),
                                Event::GeneralRef(entity) => text.push(reference(entity)?),
                                Event::CData(data) => {
                                    text.push_str(&data[..]);
                                }
                                Event::End(_) => {
                                    original.push(inner.into_owned());
                                    break;
                                }
                                _ => return Err(Refusal::Damaged),
                            }
                            original.push(inner.into_owned());
                        }
                        // Word drops the spaces around text it was not told to keep.
                        let text = if preserve { text } else { text.trim().to_owned() };
                        let segments = match (frames.current(), plan) {
                            (Some(paragraph), plan) => {
                                let at = frames.push(paragraph, &text)?;
                                frames.written(paragraph, at, text.len(), start..events.source().start);
                                plan.and_then(|plan| plan.segments(paragraph, at, &text))
                            }
                            (None, _) => None,
                        };
                        let (Some(plan), Some((_, writer))) = (plan, &mut out) else {
                            continue;
                        };
                        if let Some(replaced) = &mut swallow {
                            // A plain first run has no rPr. Its formatting still wins.
                            if replaced.run.is_none() && !text.trim().is_empty() {
                                replaced.run = Some(run.clone());
                            }
                            continue;
                        }
                        let Some(segments) = segments else {
                            for event in original {
                                writer.write_event(event).map_err(|_| Refusal::Damaged)?;
                            }
                            continue;
                        };
                        let mut text = String::from("<w:t xml:space=\"preserve\">");
                        for segment in segments {
                            match segment {
                                Segment::Text(kept) => text.push_str(&escape(kept)),
                                Segment::Insert(index) => {
                                    inserted += 1;
                                    text.push_str("</w:t></w:r>");
                                    for piece in &plan.edits.citations[index].runs {
                                        text.push_str(&run_xml(&run, piece));
                                    }
                                    text.push_str("<w:r>");
                                    text.push_str(&properties(&run, None));
                                    text.push_str("<w:t xml:space=\"preserve\">");
                                }
                                Segment::Mark(index) => {
                                    inserted += 1;
                                    text.push_str("</w:t></w:r>");
                                    text.push_str(&plan.edits.marks[index].xml);
                                    text.push_str("<w:r>");
                                    text.push_str(&properties(&run, None));
                                    text.push_str("<w:t xml:space=\"preserve\">");
                                }
                            }
                        }
                        text.push_str("</w:t>");
                        writer
                            .get_mut()
                            .write_all(text.as_bytes())
                            .map_err(|_| Refusal::Damaged)?;
                        continue;
                    }
                    _ => {}
                }
                if let (Some(plan), Some((_, writer))) = (plan, &mut out)
                    && name == b"w:sectPr"
                    && append(name, parent)
                    && plan.edits.bibliography.at.is_none()
                    && !appended
                {
                    appended = true;
                    entries(writer, plan, &[], &[])?;
                }
                stack.push(name.to_vec());
            }
            Event::Empty(_) => match name {
                b"w:tab" | b"w:br" | b"w:cr" if parent == Some(b"w:r") => {
                    if let Some(paragraph) = frames.current() {
                        let at = frames.push(paragraph, if name == b"w:tab" { "\t" } else { "\n" })?;
                        if let Some(plan) = plan {
                            write = !plan.removes(paragraph, at, 1)?;
                        }
                    }
                }
                b"w:p" => {
                    frames.open(if hidden > 0 {
                        Part::Hidden
                    } else if boxes > 0 && matches!(part, Part::Body | Part::Note) {
                        Part::TextBox
                    } else {
                        part
                    })?;
                    frames.close();
                }
                name => {
                    if let (Some(plan), Some((_, writer))) = (plan, &mut out)
                        && append(name, parent)
                        && plan.edits.bibliography.at.is_none()
                        && !appended
                    {
                        appended = true;
                        entries(writer, plan, &[], &[])?;
                    }
                }
            },
            Event::End(_) => {
                stack.pop();
                match name {
                    b"w:p" => {
                        frames.close();
                        if let Some(replaced) = swallow.take_if(|s| s.depth == stack.len()) {
                            if let (Some(plan), Some((_, writer))) = (plan, &mut out) {
                                entries(
                                    writer,
                                    plan,
                                    &replaced.paragraph,
                                    replaced.run.as_deref().unwrap_or(&[]),
                                )?;
                            }
                            continue;
                        }
                    }
                    b"w:txbxContent" => boxes = boxes.saturating_sub(1),
                    b"w:r" if hidden_run => {
                        frames.opaque(false);
                        hidden_run = false;
                    }
                    b"mc:Fallback" | b"w:moveFrom" => {
                        hidden = hidden.saturating_sub(1);
                        frames.opaque(false);
                    }
                    b"w:body" => {
                        if let (Some(plan), Some((_, writer))) = (plan, &mut out)
                            && plan.edits.bibliography.at.is_none()
                            && !appended
                        {
                            appended = true;
                            entries(writer, plan, &[], &[])?;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if swallow.is_some() || !write {
            continue;
        }
        if let Some((_, writer)) = &mut out {
            writer.write_event(event).map_err(|_| Refusal::Damaged)?;
        }
    }
    if plan.is_some()
        && (swallow.is_some() || !appended && plan.is_some_and(|plan| plan.edits.bibliography.at.is_none()))
    {
        return Err(Refusal::Damaged);
    }
    Ok(inserted)
}

/// Follow Word's fields and notes, to find the citations it keeps up to date.
fn follow(
    events: &Events<'_>,
    event: &Event<'_>,
    name: &[u8],
    parent: Option<&[u8]>,
    frames: &mut Frames,
    fields: &mut Vec<(Instruction, Option<usize>)>,
) -> Result<(), Refusal> {
    let mut end = |frames: &mut Frames| {
        if let Some((_, Some(live))) = fields.pop() {
            frames.shown(live);
        }
    };
    match event {
        Event::Start(element) | Event::Empty(element) => match name {
            b"w:fldChar" => match events.attribute(element, "w:fldCharType")?.as_deref() {
                Some("begin") => fields.push((Instruction::default(), None)),
                Some("separate") => {
                    if let Some((code, live)) = fields.last_mut() {
                        *live = frames.show(&code.text)?;
                        if let Some(live) = *live {
                            frames.live[live].instruction = std::mem::take(code);
                        }
                    }
                }
                Some("end") => end(frames),
                _ => {}
            },
            b"w:fldSimple" if matches!(event, Event::Start(_)) => {
                let code = events.attribute(element, "w:instr")?.unwrap_or_default();
                let live = frames.show(&code)?;
                fields.push((Instruction::default(), live));
            }
            b"w:footnoteReference" | b"w:endnoteReference" => {
                if let Some(id) = events.attribute(element, "w:id")? {
                    let kind = if name == b"w:footnoteReference" { "foot" } else { "end" };
                    frames.refer(format!("{kind}{id}"));
                }
            }
            b"w:footnote" | b"w:endnote" => {
                let kind = if name == b"w:footnote" { "foot" } else { "end" };
                let id = events.attribute(element, "w:id")?.unwrap_or_default();
                frames.note(Some(&format!("{kind}{id}")));
            }
            _ => {}
        },
        Event::End(_) => match name {
            b"w:fldSimple" => end(frames),
            b"w:footnote" | b"w:endnote" => frames.note(None),
            _ => {}
        },
        Event::Text(_) | Event::GeneralRef(_) | Event::CData(_) if parent == Some(b"w:instrText") => {
            if let Some((code, _)) = fields.last_mut() {
                match event {
                    Event::Text(chunk) => code.text.push_str(&chunk.xml10_content()),
                    Event::GeneralRef(entity) => code.text.push(reference(entity)?),
                    Event::CData(data) => code.text.push_str(&data[..]),
                    _ => {}
                }
                let source = events.source();
                match code.source.last_mut() {
                    Some(last) if last.end == source.start => last.end = source.end,
                    _ => code.source.push(source),
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// `w:rPr` from `base` with `run`'s formatting added.
fn properties(base: &[Child], run: Option<&DisplayRun>) -> String {
    let mut children: Vec<Child> = base.to_vec();
    if let Some(run) = run {
        let mut set = |name: &str, xml: String| {
            children.retain(|child| child.name != name.as_bytes());
            children.push(Child {
                name: name.as_bytes().to_vec(),
                xml,
            });
        };
        if run.italic {
            set("w:i", "<w:i/>".into());
            set("w:iCs", "<w:iCs/>".into());
        }
        if run.bold {
            set("w:b", "<w:b/>".into());
            set("w:bCs", "<w:bCs/>".into());
        }
        if run.small_caps {
            set("w:smallCaps", "<w:smallCaps/>".into());
        }
        if run.underline {
            set("w:u", "<w:u w:val=\"single\"/>".into());
        }
        match run.script {
            Script::Superscript => set("w:vertAlign", "<w:vertAlign w:val=\"superscript\"/>".into()),
            Script::Subscript => set("w:vertAlign", "<w:vertAlign w:val=\"subscript\"/>".into()),
            Script::Normal => {}
        }
    }
    if children.is_empty() {
        return String::new();
    }
    format!("<w:rPr>{}</w:rPr>", ordered(children, RUN_ORDER, "w:rPrChange"))
}

pub(super) fn run_xml(base: &[Child], run: &DisplayRun) -> String {
    format!(
        "<w:r>{}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
        properties(base, Some(run)),
        escape(&run.text)
    )
}

/// The reference list as paragraphs, in the replaced paragraph's properties
/// (`paragraph`) and its first run's (`run`).
fn entries(writer: &mut Writer<Vec<u8>>, plan: &Plan<'_>, paragraph: &[Child], run: &[Child]) -> Result<(), Refusal> {
    writer
        .get_mut()
        .write_all(bibliography_xml(&plan.edits.bibliography, paragraph, run).as_bytes())
        .map_err(|_| Refusal::Damaged)
}

fn bibliography_xml(bibliography: &Bibliography, paragraph: &[Child], run: &[Child]) -> String {
    if let Some(table) = &bibliography.table {
        let mut xml = table.clone();
        // The replaced paragraph's section break stays where it was.
        if let Some(section) = paragraph.iter().find(|child| child.name == b"w:sectPr") {
            xml.push_str(&format!("<w:p><w:pPr>{}</w:pPr></w:p>", section.xml));
        }
        return xml;
    }
    let mut xml = String::new();
    for (index, entry) in bibliography.entries.iter().enumerate() {
        // A copied paragraph never repeats a section break, list number or revision.
        let mut children: Vec<Child> = paragraph
            .iter()
            .filter(|child| {
                !matches!(child.name.as_slice(), b"w:pPrChange" | b"w:numPr")
                    && (child.name != b"w:sectPr" || index + 1 == bibliography.entries.len())
                    && (child.name != b"w:ind" || !(bibliography.hanging_indent || !entry.margin.is_empty()))
            })
            .cloned()
            .collect();
        if bibliography.hanging_indent || !entry.margin.is_empty() {
            children.push(Child {
                name: b"w:ind".to_vec(),
                xml: "<w:ind w:left=\"720\" w:hanging=\"720\"/>".into(),
            });
        }
        xml.push_str("<w:p>");
        if !children.is_empty() {
            xml.push_str(&format!(
                "<w:pPr>{}</w:pPr>",
                ordered(children, PARAGRAPH_ORDER, "w:pPrChange")
            ));
        }
        for piece in &entry.margin {
            xml.push_str(&run_xml(run, piece));
        }
        if !entry.margin.is_empty() {
            xml.push_str(&format!("<w:r>{}<w:tab/></w:r>", properties(run, None)));
        }
        for piece in &entry.content {
            xml.push_str(&run_xml(run, piece));
        }
        xml.push_str("</w:p>");
    }
    // A style without entries still must not merge the surrounding sections.
    if bibliography.entries.is_empty()
        && let Some(section) = paragraph.iter().find(|child| child.name == b"w:sectPr")
    {
        xml.push_str(&format!("<w:p><w:pPr>{}</w:pPr></w:p>", section.xml));
    }
    xml
}

/// Whether the body already has Word table of authorities fields.
pub(super) fn has_authority_fields(body: &str) -> bool {
    body.split("<w:instrText").skip(1).any(|piece| {
        let code = piece.split_once('>').map_or("", |(_, code)| code).trim_start();
        code.starts_with("TA ") || code.starts_with("TA\\") || code.starts_with("TOA ")
    })
}

/// Text inside a field switch's quotes.
fn quoted(text: &str) -> String {
    escape(&text.replace('\\', "\\\\").replace('"', "\\\"")).into_owned()
}

/// A complex field's runs, hidden or shown, with `result` between its
/// separator and end when it has one.
fn field(code: &str, hidden: bool, result: Option<&str>, dirty: bool) -> String {
    let properties = if hidden { "<w:rPr><w:vanish/></w:rPr>" } else { "" };
    let dirty = if dirty { " w:dirty=\"true\"" } else { "" };
    let mut xml = format!(
        "<w:r>{properties}<w:fldChar w:fldCharType=\"begin\"{dirty}/></w:r><w:r>{properties}<w:instrText xml:space=\"preserve\">{code}</w:instrText></w:r>"
    );
    if let Some(result) = result {
        xml.push_str(&format!(
            "<w:r>{properties}<w:fldChar w:fldCharType=\"separate\"/></w:r><w:r>{properties}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
            escape(result)
        ));
    }
    xml.push_str(&format!("<w:r>{properties}<w:fldChar w:fldCharType=\"end\"/></w:r>"));
    xml
}

/// A `TA` field as Word's Mark Citation writes it: hidden, with the long
/// citation and category on an authority's first mark and the short
/// citation alone after that.
pub(super) fn authority_entry(text: &str, first: Option<u8>) -> String {
    let text = quoted(text);
    let code = match first {
        Some(category) => format!(" TA \\l \"{text}\" \\s \"{text}\" \\c {category} "),
        None => format!(" TA \\s \"{text}\" "),
    };
    field(&code, true, None, false)
}

/// One category's `TOA` field in a paragraph of its own, with its heading
/// and "passim" at five or more pages, marked for Word to fill in.
pub(super) fn table_of_authorities(category: u8, heading: &str) -> String {
    format!(
        "<w:p>{}</w:p>",
        field(&format!(" TOA \\h \\c \"{category}\" \\p "), false, Some(heading), true)
    )
}
