//! Sentences and summaries for people; `--json` output never passes through here.
mod projection;
mod record;
use super::out::{self, Out};
use crate::{DispatchResult, Response};
use ibis_core::contract::ability::{AbilityAnswer, ShownChange, ShownSend};
use ibis_core::contract::write::Claim;
pub(super) use ibis_core::model::is_hidden;
use ibis_core::{
    contract::*,
    destination::{CopyReason, Decision, Destination},
};
use ibis_engine::catalogue::{self, Audience};
use ibis_engine::write::bibtools::{BibChange, BibResult};
use ibis_engine::{
    CheckResult, DocumentProblem, Doubt, EntryRefusal, EntryResult, Finding, KeyCheck, ProjectKey, ProjectProblem,
    ProjectResult, Which,
};
use ibis_engine::{
    LibraryInfo, Reply, SourceWarning,
    health::{SourceFinding, SourceHealth},
};
use std::{collections::BTreeMap, path::Path};

/// What the open libraries hold, so an empty result can be told truthfully.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Holdings {
    NoLibrary,
    Empty,
    References,
}

/// Without --json, search, show, libraries and styles print short lines for people.
pub(super) fn with_summary(
    mut result: DispatchResult,
    json: bool,
    holdings: Holdings,
    names: &BTreeMap<String, String>,
    out: Out,
) -> DispatchResult {
    if !json && let Some(text) = summary_reply(&result.data, holdings, names, out) {
        result.text = Some(text);
    }
    result
}

/// The search's rows, or what it means that there are none.
fn search_summary(
    hits: &[record::Row],
    holdings: Holdings,
    unread: &[ibis_engine::UnreadPdfs],
    out: Out,
) -> Option<String> {
    if hits.is_empty() {
        return match holdings {
            Holdings::NoLibrary => Some(cli("cli-no-library", &[])),
            Holdings::Empty => catalogue::text("cli-no-references", None, &[]),
            Holdings::References if !unread.is_empty() => {
                ibis_engine::no_matches_unread(unread, ibis_core::contract::Language::English)
            }
            Holdings::References if out.width.is_some() => Some(cli("cli-search-no-match-terminal", &[])),
            Holdings::References => Some(cli("cli-search-no-match", &[])),
        };
    }
    let rows = if let Some(width) = out.width {
        record::terminal_search(hits, width, out)?
    } else {
        hits.iter()
            .map(record::search_row)
            .collect::<Option<Vec<_>>>()?
            .join("\n")
    };
    // Closest matches are said to be so, never shown as full matches.
    if hits.iter().any(|hit| hit.partial) {
        return Some(cli("cli-search-partial", &[("rows", &rows)]));
    }
    Some(rows)
}

fn summary_reply(
    response: &Response,
    holdings: Holdings,
    names: &BTreeMap<String, String>,
    out: Out,
) -> Option<String> {
    let Response::Engine(reply) = response else {
        return None;
    };
    match reply {
        Reply::Show(data) => match &data.value.item.object {
            LibraryObject::Record(record) => Some(record::reference(&projection::row(record, false, false))),
            _ => None,
        },
        Reply::ZoteroLink(data) => Some(data.value.uri.clone()),
        Reply::Search(data) => {
            let hits = &data.hits;
            // What was read around the words, said once before the rows, as the picker shows it.
            let read = data.shorthand.as_ref().map(|read| {
                let prefix = read.prefix.as_deref();
                let locator = read.locator.as_ref().map(|locator| locator.typed.as_str());
                let words = read.search.as_str();
                let cited = [prefix, locator].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                format!(
                    "{}\n",
                    cli(
                        "cli-search-shorthand",
                        &[("cited", &field(&cited)), ("words", &field(words))]
                    )
                )
            });
            let rows = hits.iter().map(projection::hit).collect::<Option<Vec<_>>>()?;
            let summary = search_summary(&rows, holdings, &data.unread, out)?;
            let mut lines = data.collections.iter().map(collection_match).collect::<Vec<_>>();
            lines.push(format!("{}{summary}", read.unwrap_or_default()));
            // The empty-result summary already includes the coverage line.
            if !hits.is_empty()
                && let Some(line) = ibis_engine::unread_summary(&data.unread, Language::English)
            {
                lines.push(line);
            }
            if let Some(list) = &data.list {
                lines.extend(list.public_links.iter().map(|link| field(link)));
            }
            if !data.closest_passages.is_empty() {
                lines.push(cli("search-closest-passages", &[]));
                lines.push(cli("search-passages-note", &[]));
                for passage in &data.closest_passages {
                    lines.push(field(&passage.sentence));
                    let page = passage
                        .near_page
                        .map(|n| cli("search-near-page", &[("page", &n.to_string())]))
                        .unwrap_or_default();
                    lines.push(
                        [&passage.byline, &passage.title, &passage.key, &page]
                            .into_iter()
                            .filter(|part| !part.is_empty())
                            .map(|part| field(part))
                            .collect::<Vec<_>>()
                            .join(" · "),
                    );
                }
            }
            Some(lines.join("\n"))
        }
        Reply::Libraries(data) => {
            let libraries = &data.value.libraries;
            if libraries.is_empty() {
                return Some(cli("cli-libraries-empty", &[]));
            }
            if out.width.is_some() {
                return terminal_libraries(libraries, names, out);
            }
            let mut lines = vec![format!(
                "{} {}",
                libraries.len(),
                if libraries.len() == 1 { "library" } else { "libraries" }
            )];
            for library in libraries {
                let count = library.objects;
                let warnings = library.warnings_total;
                lines.push(format!(
                    "{}\t{} {}{}{}{}",
                    library_name(library, names),
                    count,
                    if count == 1 { "item" } else { "items" },
                    match warnings {
                        0 => String::new(),
                        1 => ", 1 warning".into(),
                        n => format!(", {n} warnings"),
                    },
                    if library.refresh_error.is_some() {
                        format!(" {}", cli("cli-library-stale-note", &[]))
                    } else {
                        String::new()
                    },
                    if library.watch_warning.is_some() {
                        format!(" {}", cli("cli-library-watch-note", &[]))
                    } else {
                        String::new()
                    }
                ));
                let shown = &library.warnings;
                lines.extend(shown.iter().map(warning_line));
                let listed = shown.len();
                if warnings > listed {
                    lines.push(format!("  and {} more", warnings - listed));
                }
            }
            Some(lines.join("\n"))
        }
        Reply::Outputs(data) => Some(
            data.outputs
                .iter()
                .map(|output| {
                    format!(
                        "{}\t{}\t{}",
                        if ibis_engine::outputs::is_custom_style(&output.id) {
                            String::new()
                        } else {
                            field(&output.id)
                        },
                        field(&output.name),
                        field(output.example.as_deref().unwrap_or_default())
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Reply::Project(data) => Some(project_report(&data.value)),
        Reply::Bib(data) => Some(bib_report(data, out)),
        Reply::Check(data) => Some(check_report(&data.value)),
        Reply::Authorities(data) => Some(authorities_report(data)),
        Reply::Trials(data) => Some(trials_report(data)),
        Reply::Entry(data) => match &data.value {
            EntryResult::Entry { text, .. } => Some(text.trim_end().to_owned()),
            EntryResult::Refused { reason } => Some(entry_refusal(*reason)),
        },
        Reply::Outline(data) => Some(outline_summary(&data.value)),
        Reply::FindIn(data) => Some(find_in_summary(&data.value)),
        Reply::Highlights(data) => Some(highlights_summary(&data.value)),
        Reply::Ability(data) => {
            let shown = match &data.value {
                AbilityAnswer::Rows(shown) => shown,
                AbilityAnswer::Send(shown) => return Some(send_preview(shown)),
                AbilityAnswer::Change(shown) => return Some(change_summary(shown)),
                AbilityAnswer::Report(_) => return None,
            };
            let row = |row: &ibis_core::contract::ability::ShownRow| {
                let optional = |text: &Option<String>| field(text.as_deref().unwrap_or_default());
                [
                    field(&row.heading),
                    field(&row.text),
                    optional(&row.note),
                    optional(&row.opens),
                ]
                .join("\t")
            };
            let said = shown.notice.iter().chain(shown.rows.is_empty().then_some(&shown.empty));
            Some(
                shown
                    .rows
                    .iter()
                    .map(row)
                    .chain(said.cloned())
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
        Reply::Styles(data) => {
            let styles = &data.styles;
            let total = data.total;
            let mut lines = styles
                .iter()
                .map(|style| {
                    format!(
                        "{}\t{}\t{}",
                        field(&style.id),
                        field(&style.title),
                        field(&style.updated)
                    )
                })
                .collect::<Vec<_>>();
            if total == 0 {
                lines.push(cli("cli-styles-no-match", &[]));
            } else if styles.len() != total {
                lines.push(cli(
                    "cli-styles-showing",
                    &[("shown", &styles.len().to_string()), ("total", &total.to_string())],
                ));
            }
            Some(lines.join("\n"))
        }
        // `ibis pack` writes its own report, naming the keys it was given.
        Reply::Read(_)
        | Reply::Citation(_)
        | Reply::Quote(_)
        | Reply::PageImage(_)
        | Reply::Schema(_)
        | Reply::Format(_)
        | Reply::CorrectPages(_)
        | Reply::ReferenceSet(_)
        | Reply::Share(_)
        | Reply::ExportBib(_)
        | Reply::Fields(_)
        | Reply::Placement(_)
        | Reply::Clues(_)
        | Reply::Typed(_)
        | Reply::Lookup(_)
        | Reply::Added(_)
        | Reply::Undone(_)
        | Reply::Retractions(_)
        | Reply::Links(_)
        | Reply::Archive(_)
        | Reply::Verify(_)
        | Reply::PdfIndex(_)
        | Reply::ImportPreflight(_)
        | Reply::IndexStatus(_)
        | Reply::Choices(_)
        | Reply::NewWorks(_)
        | Reply::Carry(_)
        | Reply::OpenAccess(_)
        | Reply::Changes(_) => None,
    }
}

/// One line per file of a pack with its size, then what was written or what
/// would be; notes name the keys a file leaves out.
pub(super) fn share_report(
    share: &ibis_engine::ShareResult,
    keys: &[&str],
    destination: Option<&std::path::Path>,
) -> (String, Vec<String>) {
    let mut lines: Vec<String> = share
        .files
        .iter()
        .map(|file| format!("{}\t{}", field(&file.path), size(file.bytes)))
        .collect();
    let count = share.files.len().to_string();
    let total = size(share.total_bytes);
    lines.push(match destination.filter(|_| share.written) {
        Some(path) => cli(
            "cli-share-written",
            &[
                ("count", &count),
                ("size", &total),
                ("path", &quoted(&path.display().to_string())),
            ],
        ),
        None => cli("cli-share-preview", &[("count", &count), ("size", &total)]),
    });
    let named = |places: &[usize]| {
        places
            .iter()
            .filter_map(|place| keys.get(*place))
            .map(|key| field(key))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let notes = [
        ("cli-share-not-in-list", &share.not_in_list),
        ("cli-share-not-in-bibtex", &share.not_in_bibtex),
        ("cli-share-not-in-ris", &share.not_in_ris),
        ("cli-share-ris-dates-shortened", &share.ris_dates_shortened),
        ("cli-share-not-in-set", &share.not_in_set),
        ("cli-share-not-in-csv", &share.not_in_csv),
        ("cli-share-without-pdf", &share.without_pdf),
        ("cli-share-files-left-out", &share.files_left_out),
    ]
    .into_iter()
    .filter(|(_, places)| !places.is_empty())
    .map(|(id, places)| cli(id, &[("keys", &named(places))]))
    .chain(share.losses.iter().filter_map(|loss| {
        let what = cli(&catalogue::id("loss", loss.field), &[]);
        let reference = field(keys.get(loss.item?)?);
        Some(cli("pack-withheld", &[("what", &what), ("reference", &reference)]))
    }))
    .collect();
    (lines.join("\n"), notes)
}

/// Who would receive which files, and their size together.
pub(super) fn send_preview(send: &ShownSend) -> String {
    let mut text = crate::terminal_display(&send.message);
    if send.ready {
        let total = send.files.iter().map(|file| file.bytes).sum();
        text.push('\n');
        text.push_str(&cli("cli-send-size", &[("size", &size(total))]));
    }
    text
}

/// What became of it, and the page to look at.
pub(super) fn sent(sent: &ibis_engine::abilities::sending::SendDone) -> String {
    format!("{}\n{}", crate::terminal_display(&sent.message), field(&sent.link))
}

/// Bytes as a person reads them: 812 bytes, 4.2 KB, 18.6 MB.
fn size(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss, reason = "One decimal is shown.")]
    let value = bytes as f64;
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{:.1} KB", value / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", value / 1e6),
        _ => format!("{:.1} GB", value / 1e9),
    }
}

/// One line per highlight: its page, the citation ready to paste (or the
/// marked words) and the person's comment.
fn highlights_summary(data: &ibis_engine::HighlightsResult) -> String {
    if data.total == 0 {
        return cli("cli-highlights-none", &[]);
    }
    let mut lines: Vec<String> = data
        .highlights
        .iter()
        .map(|found| {
            let words = found.citation.as_deref().or(found.text.as_deref()).unwrap_or_default();
            format!(
                "{}\t{}\t{}",
                field(found.page.as_deref().unwrap_or_default()),
                field(words),
                field(found.comment.as_deref().unwrap_or_default()),
            )
        })
        .collect();
    if let Some(next) = data.next {
        lines.push(cli(
            "cli-highlights-more",
            &[
                ("shown", &(next as usize).to_string()),
                ("total", &data.total.to_string()),
                ("next", &next.to_string()),
            ],
        ));
    }
    lines.join("\n")
}

/// One line per attachment: its id, title, type and whether its text can be read.
fn outline_summary(data: &ibis_engine::OutlineResult) -> String {
    let attachments = &data.attachments;
    if attachments.is_empty() {
        return cli("cli-outline-none", &[]);
    }
    attachments
        .iter()
        .map(|attachment| {
            let text = attachment_text(
                attachment.text,
                attachment.pages.filter(|_| attachment.pages_known),
                attachment.cite_pages_known,
                Audience::Cli,
            );
            format!(
                "{}\t{}\t{}\t{text}",
                field(&attachment.id),
                field(attachment.title.as_deref().unwrap_or_default()),
                field(attachment.media_type.as_deref().unwrap_or_default()),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether an attachment's text can be read, and if not, why.
pub(crate) fn attachment_text(
    text: ibis_engine::TextAvailability,
    pages: Option<u32>,
    printed: bool,
    audience: Audience,
) -> String {
    use ibis_engine::TextAvailability::*;
    match (text, pages) {
        (Available, Some(pages)) => {
            let shown = if printed { "printed-pages" } else { "pages" };
            catalogue::sentence("cli-outline", shown, audience, &[("count", &pages.to_string())])
        }
        (Available, None) => catalogue::sentence("cli-outline", "text", audience, &[]),
        (NoText, _) => cli("reason-no-pdf-text", &[]),
        (NoReader, _) => cli("reason-no-pdf-reader", &[]),
        (Indexing, _) => cli("reason-pdf-indexing", &[]),
        (refused, _) => catalogue::sentence("cli-outline", refused, audience, &[]),
    }
}

/// Attachment text as it reads, each page under its number, then how to go on.
pub(super) fn read_summary(data: &ibis_engine::ReadResult, libraries: &str) -> String {
    let mut parts = Vec::new();
    for page in &data.pages {
        let text: Vec<String> = page.text.lines().map(super::terminal_display).collect();
        if let Some(mark) = page_mark(page.pdf_page, page.cite_page.as_deref()) {
            parts.push(mark);
        }
        parts.push(text.join("\n"));
    }
    if let Some(next) = &data.next {
        let attachment = field(&data.attachment);
        let mut command = format!("ibis read {attachment}");
        if let Some(page) = next.first_page {
            command.push_str(&format!(" --pages {page}-{}", page + 4));
        }
        if let Some(offset) = next.offset {
            command.push_str(&format!(" --offset {offset}"));
        }
        command.push_str(libraries);
        parts.push(cli("cli-read-more", &[("command", &command)]));
    }
    parts.join("\n")
}

/// The file's page, and the printed page to cite when its label is known.
fn page_mark(page: Option<u32>, label: Option<&str>) -> Option<String> {
    let page = page?.to_string();
    Some(match label {
        Some(label) => cli("cli-read-printed-page", &[("page", &page), ("label", &field(label))]),
        None => cli("cli-read-page", &[("page", &page)]),
    })
}

/// One line per passage, after its page when pages are known.
fn find_in_summary(data: &ibis_engine::FindInResult) -> String {
    let passages = &data.passages;
    if passages.is_empty() {
        return data.notice.clone().unwrap_or_else(|| cli("cli-find-in-none", &[]));
    }
    let mut lines = passages
        .iter()
        .map(|passage| {
            let mut text = field(&passage.text);
            if let Some(exact) = passage.exact {
                let label = cli(if exact { "quote-exact" } else { "quote-approximate" }, &[]);
                text = format!("{label}\t{text}");
            }
            if let Some(key) = &data.citekey {
                text.push_str(&format!("\t@{}", field(key)));
            }
            match page_mark(passage.pdf_page, passage.cite_page.as_deref()) {
                Some(mark) => match page_mark(passage.last_pdf_page, passage.last_cite_page.as_deref()) {
                    Some(last) => format!("{mark}–{last}\t{text}"),
                    None => format!("{mark}\t{text}"),
                },
                None => text,
            }
        })
        .collect::<Vec<_>>();
    lines.extend(data.notice.iter().cloned());
    if !data.complete
        && (data.notice.is_none() || passages.len() == ibis_engine::MAX_PASSAGES || passages[0].exact.is_none())
    {
        lines.push(cli("cli-find-in-more", &[("count", &passages.len().to_string())]));
    }
    lines.join("\n")
}

/// A `.bib` change as `git diff` shows it, coloured at a terminal, then its summary.
/// A change, every part before and after. It says the same whichever ability planned it.
pub(super) fn change(change: &ShownChange, out: Out) -> String {
    let mut lines = vec![out.bold(&field(&catalogue::unmarked(&change.title)))];
    for document in &change.documents {
        lines.push(field(&document.name));
        for edit in &document.edits {
            let side = |text: &Option<String>, sign: &str| -> Vec<String> {
                let text = text.as_deref().unwrap_or_default().lines();
                text.map(|line| format!("{sign}{}", field(line))).collect()
            };
            lines.extend(side(&edit.before, "-").iter().map(|line| out.red(line)));
            lines.extend(side(&edit.after, "+").iter().map(|line| out.green(line)));
        }
    }
    lines.extend(change.notices.iter().map(|notice| field(&catalogue::unmarked(notice))));
    lines.join("\n")
}

// Only the interactive question draws a coloured diff. The final reply passes
// through the terminal control-character filter, which would print ANSI escapes.
fn change_summary(shown: &ShownChange) -> String {
    let plain = Out {
        color: false,
        width: None,
    };
    let preview = change(shown, plain);
    let end = match &shown.made {
        Some(made) if Claim::all_done(&shown.claims) => cli("cli-change-made", &[("undo", made.as_str())]),
        Some(made) => {
            let became = catalogue::left(None, &[], &shown.claims).unwrap_or_default();
            cli("cli-change-partly", &[("became", &became), ("undo", made.as_str())])
        }
        None if shown.yes.is_none() => cli("cli-change-nothing", &[]),
        None => cli("cli-change-say-yes", &[]),
    };
    format!("{preview}\n{end}")
}

pub(super) fn bib_preview(change: &BibChange, out: Out) -> String {
    let paint = |line: &str| match line.as_bytes().first() {
        _ if line.starts_with("---") || line.starts_with("+++") => out.bold(line),
        Some(b'+') => out.green(line),
        Some(b'-') => out.red(line),
        Some(b'@') => out.cyan(line),
        _ => line.to_owned(),
    };
    let mut lines: Vec<String> = change.changes.diff.lines().map(paint).collect();
    lines.extend(bib_notes(change));
    lines.push(change.changes.summary.clone());
    lines.join("\n")
}

fn bib_notes(change: &BibChange) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(review) = &change.review {
        for line in &review.lines {
            let mark = if line.taken {
                "[x]"
            } else if line.available {
                "[ ]"
            } else {
                "[-]"
            };
            let label = field(&line.label);
            let label = if line.ours.is_some() || !line.effects.is_empty() || !line.occurrences.is_empty() {
                label
            } else {
                out::truncate(&label, 160)
            };
            notes.push(format!("{mark} {}  {label}", field(&line.choice)));
        }
        notes.extend(review.only_yours.iter().map(|item| field(&item.label)));
        notes.push(field(&review.formatting_label));
        notes.extend(review.notes.iter().map(|note| field(note)));
        if review.suggest_documents {
            notes.push(cli("cli-merge-find", &[]));
        }
        if let Some(text) = &review.text {
            for line in &text.lines {
                notes.push(format!(
                    "{}:{}\n- {}\n+ {}",
                    field(&line.file),
                    line.line,
                    super::terminal_display(&line.before),
                    super::terminal_display(&line.after)
                ));
            }
            let mark = if text.taken { "[x]" } else { "[ ]" };
            notes.push(format!("{mark} {}  --change-text", field(&text.label)));
        }
        if change.undo.is_none() {
            if !review.lines.is_empty() {
                notes.push(cli("cli-merge-choose", &[]));
            }
            notes.push(cli("cli-merge-seen", &[("revision", review.revision.as_str())]));
        }
    }
    for renamed in change.renamed.iter().filter(|_| change.review.is_none()) {
        let documents = renamed.cited_in.join(", ");
        let id = if documents.is_empty() {
            "cli-bib-renamed"
        } else {
            "cli-bib-renamed-cited"
        };
        notes.push(cli(
            id,
            &[
                ("key", &field(&renamed.key)),
                ("new", &field(&renamed.new_key)),
                ("documents", &field(&documents)),
            ],
        ));
    }
    notes.extend(change.free_pdfs.iter().map(|pdf| {
        cli(
            "cli-bib-free-pdf",
            &[
                ("key", &field(&pdf.key)),
                ("version", &field(pdf.version.as_deref().unwrap_or("unknown"))),
                ("url", &field(&pdf.url)),
                ("to", &field(&pdf.to)),
            ],
        )
    }));
    notes.extend(
        change
            .not_saved
            .iter()
            .map(|key| cli("cli-bib-not-saved", &[("key", &field(key))])),
    );
    notes.extend(change.files.iter().map(|file| {
        cli(
            "cli-bib-file-renamed",
            &[("from", &field(&file.from)), ("to", &field(&file.to))],
        )
    }));
    notes.extend(
        change
            .kept
            .iter()
            .map(|key| cli("cli-bib-kept", &[("key", &field(key))])),
    );
    notes.extend(
        change
            .missing
            .iter()
            .map(|key| cli("cli-bib-missing", &[("key", &field(key))])),
    );
    notes.extend(change.skipped.iter().map(|skipped| {
        cli(
            "cli-bib-skipped",
            &[("name", &field(&skipped.file)), ("line", &skipped.line.to_string())],
        )
    }));
    notes
}

/// What `ibis bib` found or did.
pub(super) fn bib_report(result: &BibResult, out: Out) -> String {
    match result {
        BibResult::Checked { findings } if findings.is_empty() => cli("cli-bib-clean", &[]),
        BibResult::Checked { findings } => findings
            .iter()
            .map(|finding| {
                let code = serde_json::to_value(finding.code)
                    .ok()
                    .and_then(|code| code.as_str().map(str::to_owned))
                    .unwrap_or_default();
                let place = finding.line.map(|line| format!("{line}:")).unwrap_or_default();
                let words = cli(
                    "cli-bib-finding",
                    &[
                        ("code", &code),
                        ("field", &field(finding.field.as_deref().unwrap_or_default())),
                        ("with", &field(&finding.with.join(", "))),
                    ],
                );
                format!(
                    "{place}\t{}\t{words}",
                    field(finding.key.as_deref().unwrap_or_default())
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        BibResult::Preview(change) if !change.has_changes() => {
            let mut lines = bib_notes(change);
            lines.push(change.changes.summary.clone());
            lines.join("\n")
        }
        BibResult::Preview(change) => format!("{}\n{}", bib_preview(change, out), cli("cli-bib-preview", &[])),
        BibResult::Applied(change) => {
            let mut lines = bib_notes(change);
            lines.push(change.changes.summary.clone());
            if let Some(undo) = &change.undo {
                lines.push(cli(
                    "cli-bib-applied",
                    &[("name", &field(&change.changes.file)), ("undo", undo.as_str())],
                ));
            }
            lines.join("\n")
        }
        BibResult::Kept { files } if files.is_empty() => cli("cli-bib-nothing-halfway", &[]),
        BibResult::Kept { files } => {
            let files: Vec<_> = files.iter().map(|file| field(file)).collect();
            cli("cli-bib-halfway-kept", &[("files", &files.join(", "))])
        }
        BibResult::Undone { pdfs, claims } => {
            let whole = claims.is_empty().then(|| cli("cli-bib-undone", &[]));
            let said = [whole, catalogue::left(None, pdfs, claims)];
            said.into_iter().flatten().collect::<Vec<_>>().join(" ")
        }
        BibResult::Refused {
            message: Some(message), ..
        } => field(message),
        BibResult::Refused {
            refreshed: Some(change),
            ..
        } => {
            format!("{}\n{}", cli("cli-merge-changed", &[]), bib_preview(change, out))
        }
        BibResult::Refused {
            key: Some(key), take, ..
        } => {
            let mut text = cli("cli-bib-key-conflict", &[("key", &field(key))]);
            if let Some(choice) = take {
                text.push(' ');
                text.push_str(&cli("cli-bib-choice-conflict", &[("choice", &field(choice))]));
            }
            text
        }
        BibResult::Refused {
            take: Some(choice),
            also_take: Some(part),
            ..
        } => cli(
            "cli-bib-date-conflict",
            &[("choice", &field(choice)), ("part", &field(part))],
        ),
        BibResult::Refused { take: Some(choice), .. } => cli("cli-bib-bad-take", &[("choice", &field(choice))]),
        BibResult::Refused {
            refusal: ibis_engine::write::WriteProblem::Damaged,
            line: Some(line),
            ..
        } => cli("cli-bib-damaged-at", &[("line", &line.to_string())]),
        BibResult::Refused {
            refusal, files, pdfs, ..
        } => catalogue::problem(&refusal.told(files, pdfs), Audience::Cli),
    }
}

/// One line per key, the file's own state first, in the words the app uses.
pub(super) fn project_report(result: &ProjectResult) -> String {
    let name = field(&result.name);
    let lines = |lines: &[usize]| lines.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
    let mut report = vec![];
    match &result.mutation {
        Some(ibis_engine::ProjectMutation::Appended { keys, undo }) => report.push(cli(
            "cli-project-appended",
            &[
                ("name", &name),
                ("count", &keys.len().to_string()),
                ("undo", undo.as_str()),
            ],
        )),
        Some(ibis_engine::ProjectMutation::Undone { claims }) => {
            report.extend(ibis_engine::catalogue::left(None, &[], claims));
        }
        Some(ibis_engine::ProjectMutation::Refused { problem }) => report.push(ibis_engine::catalogue::problem(
            problem,
            ibis_engine::catalogue::Audience::Cli,
        )),
        Some(ibis_engine::ProjectMutation::Unchanged) | None => {}
    }
    if let Some(problem) = &result.problem {
        let why = match problem {
            ProjectProblem::Unavailable => cli("cli-project-unavailable", &[]),
            ProjectProblem::NotAFile => cli("cli-project-not-file", &[]),
            ProjectProblem::TooLarge => cli("cli-project-too-large", &[]),
            ProjectProblem::NotUtf8 => cli("cli-project-not-utf8", &[]),
            ProjectProblem::Changing => cli("cli-project-changing", &[]),
            ProjectProblem::NotBibtex => cli("cli-project-not-bibtex", &[]),
        };
        report.push(cli("cli-project-unreadable", &[("name", &name), ("reason", &why)]));
    }
    if !result.damaged_lines.is_empty() {
        report.push(cli(
            "cli-project-damaged",
            &[("name", &name), ("lines", &lines(&result.damaged_lines))],
        ));
    }
    for ProjectKey { key, check } in &result.keys {
        let status = match check {
            KeyCheck::In { line } => cli("cli-project-key-in", &[("name", &name), ("line", &line.to_string())]),
            KeyCheck::Missing => cli("cli-project-key-missing", &[("name", &name)]),
            KeyCheck::CouldNotCheck => cli("cli-project-key-unchecked", &[("name", &name)]),
            KeyCheck::Repeated { lines: found } => cli("cli-project-key-repeated", &[("lines", &lines(found))]),
            KeyCheck::MayNameAnother { line, doubt } => cli(
                "cli-project-key-doubt",
                &[
                    ("line", &line.to_string()),
                    (
                        "reason",
                        &match doubt {
                            Doubt::Fields => cli("cli-project-fields-differ", &[]),
                            Doubt::LetterCase => cli("cli-project-case-differs", &[]),
                            Doubt::Alias => cli("cli-project-alias", &[]),
                            Doubt::Helper => cli("cli-project-helper", &[]),
                            Doubt::Commented => cli("cli-project-commented", &[]),
                        },
                    ),
                ],
            ),
        };
        report.push(format!("{}\t{status}", field(key)));
    }
    report.join("\n")
}

/// One line per problem, at its line and column, then what was read.
fn check_report(result: &CheckResult) -> String {
    use ibis_engine::ManuscriptKind;
    let checked = match result {
        CheckResult::Refused { file, reason } => return check_refusal(*file, *reason),
        CheckResult::Checked(checked) => checked,
    };
    let offers = &checked.set_offers;
    let without_pdf = &checked.without_pdf;
    let mut report = Vec::new();
    for (key, revision) in &checked.revisions {
        let places = revision
            .places
            .iter()
            .map(|place| check_place(Some(*place)))
            .collect::<Vec<_>>()
            .join(", ");
        report.push(format!(
            "{}\t{}\t{}",
            if places.is_empty() { "-" } else { &places },
            field(key),
            revision.message(field, cli)
        ));
    }
    // A requested key already has its own line. Keep the details for
    // other changed references in the ordinary findings.
    report.extend(checked.read.findings.iter().map(|finding| {
        let shown = finding
            .key
            .as_ref()
            .is_some_and(|key| checked.revisions.contains_key(key));
        check_finding(finding, !shown)
    }));
    let checked = &checked.read;
    let counts = [
        ("citations", checked.citations.to_string()),
        ("keys", checked.keys.to_string()),
        ("problems", checked.findings.len().to_string()),
    ];
    let counts: Vec<_> = counts.iter().map(|(name, value)| (*name, value.as_str())).collect();
    report.push(cli("cli-check-summary", &counts));
    report.push(cli(
        match checked.kind {
            ManuscriptKind::Markdown => "cli-check-markers-pandoc",
            ManuscriptKind::Comments => "check-comment-markers",
            ManuscriptKind::Docx | ManuscriptKind::Odt => "cli-check-markers-office",
            ManuscriptKind::Latex => "cli-check-markers-latex",
            ManuscriptKind::Typst => "cli-check-markers-typst",
        },
        &[],
    ));
    if !checked.complete {
        report.push(cli("cli-check-incomplete", &[]));
    }
    if checked.cites_everything {
        report.push(cli("cli-check-cites-everything", &[]));
    }
    report.push(check_coverage(
        &checked.bibliography,
        &checked.unread_bibliography,
        &checked.unread_files,
    ));
    if !without_pdf.is_empty() {
        let keys = (without_pdf.iter())
            .map(|work| field(&work.key))
            .collect::<Vec<_>>()
            .join(", ");
        report.push(cli("cli-check-without-pdf", &[("keys", &keys)]));
    }
    report.extend(offers.iter().map(|offer| match offer {
        ibis_engine::SetOffer::Mint { key } => cli("cli-set-offer-mint", &[("key", &field(key))]),
        ibis_engine::SetOffer::MintItem { item } => {
            cli("cli-set-offer-mint-item", &[("item", &item.opaque_reference())])
        }
        ibis_engine::SetOffer::Forget { key } => cli("cli-set-offer-forget", &[("key", &field(key))]),
    }));
    report.join("\n")
}

/// Why a manuscript, or the set it is checked against, couldn't be read.
pub(crate) fn check_refusal(file: Which, reason: ibis_sources::document::Refusal) -> String {
    use ibis_sources::document::Refusal;
    let reason = cli(
        match reason {
            Refusal::Missing => "cli-check-file-missing",
            Refusal::NotLocal => "cli-check-file-not-local",
            Refusal::TimedOut => "cli-check-file-timed-out",
            Refusal::Unsupported => "cli-check-file-unsupported",
            Refusal::TooLarge => "cli-check-file-too-large",
            Refusal::NotText => "cli-check-file-not-text",
            Refusal::Damaged | Refusal::Unsafe | Refusal::Mismatch => "cli-check-file-damaged",
            Refusal::Unavailable => "cli-check-file-unavailable",
        },
        &[],
    );
    cli(
        match file {
            Which::Document => "cli-check-document-unreadable",
            Which::Set => "cli-check-set-unreadable",
        },
        &[("reason", &reason)],
    )
}

/// What the keys were checked against, and what couldn't be read of it.
pub(crate) fn check_coverage<T: AsRef<str>>(read: &[T], unread: &[T], unread_files: &[T]) -> String {
    let named = |names: &[T]| {
        let names: Vec<_> = names.iter().map(|name| field(name.as_ref())).collect();
        names.join(", ")
    };
    let mut coverage = Vec::new();
    if !read.is_empty() {
        coverage.push(cli("home-check-bibliography", &[("files", &named(read))]));
    } else if unread.is_empty() {
        coverage.push(cli("home-check-open-library", &[]));
    }
    if !unread.is_empty() {
        coverage.push(cli("check-unread-bibliography", &[("files", &named(unread))]));
    }
    if !unread_files.is_empty() {
        coverage.extend(catalogue::counted(
            "check-unread-files",
            &[("files", &named(unread_files))],
            &[("count", unread_files.len())],
        ));
    }
    coverage.join(" ")
}

/// The table by kind, each authority with its lines, then what was not traced.
fn authorities_report(read: &ibis_engine::authorities::Authorities) -> String {
    use ibis_engine::authorities::{AuthorityKind, MarkRefusal, MarkedCopy};
    let mut report = Vec::new();
    let mut kind = None;
    for authority in &read.authorities {
        if kind != Some(authority.kind) {
            kind = Some(authority.kind);
            report.push(cli(
                match authority.kind {
                    AuthorityKind::Cases => "cli-authorities-cases",
                    AuthorityKind::Statutes => "cli-authorities-statutes",
                    AuthorityKind::OtherAuthorities => "cli-authorities-other",
                    AuthorityKind::Rules => "cli-authorities-rules",
                    AuthorityKind::Treatises => "cli-authorities-treatises",
                    AuthorityKind::Regulations => "cli-authorities-regulations",
                    AuthorityKind::ConstitutionalProvisions => "cli-authorities-constitution",
                },
                &[],
            ));
        }
        let places = if authority.passim {
            cli("cli-authorities-passim", &[])
        } else {
            authority
                .places
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        report.push(format!("\t{}\t{places}", field(&authority.text)));
    }
    if read.authorities.is_empty() {
        report.push(cli("cli-authorities-none", &[]));
    }
    for untraced in &read.untraced {
        report.push(cli(
            if read.paragraphs {
                "cli-authorities-untraced-paragraph"
            } else {
                "cli-authorities-untraced"
            },
            &[("text", &field(&untraced.text)), ("line", &untraced.place.to_string())],
        ));
    }
    match &read.copy {
        None => {}
        Some(MarkedCopy::Written { marks, table }) => {
            report.push(cli("cli-authorities-marked", &[("marks", &marks.to_string())]));
            report.push(cli(
                if *table {
                    "cli-authorities-marked-table"
                } else {
                    "cli-authorities-marked-insert"
                },
                &[],
            ));
        }
        Some(MarkedCopy::Refused { reason }) => report.push(cli(
            match reason {
                MarkRefusal::NotWord => "cli-authorities-not-word",
                MarkRefusal::AlreadyMarked => "cli-authorities-already-marked",
                MarkRefusal::NothingToMark => "cli-authorities-nothing-to-mark",
                MarkRefusal::Unreadable => "cli-authorities-unreadable",
                MarkRefusal::SameFile => "cli-authorities-same-file",
                MarkRefusal::OutputExists => "cli-authorities-output-exists",
                MarkRefusal::OutputUnwritable => "cli-authorities-output-unwritable",
            },
            &[],
        )),
    }
    report.join("\n")
}

/// Each registration number with where it is, wrong lengths named.
fn trials_report(read: &ibis_engine::trials::Trials) -> String {
    if read.trials.is_empty() {
        return cli("cli-trials-none", &[]);
    }
    read.trials
        .iter()
        .map(|trial| {
            let places = trial.places.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
            let line = format!(
                "{}\t{}",
                field(&trial.text),
                cli(
                    match (read.paragraphs, trial.places.len()) {
                        (true, 1) => "cli-trials-paragraph",
                        (true, _) => "cli-trials-paragraphs",
                        (false, 1) => "cli-trials-line",
                        (false, _) => "cli-trials-lines",
                    },
                    &[("places", &places)]
                )
            );
            match trial.expected_digits {
                Some(digits) => format!(
                    "{line}\t{}",
                    cli("cli-trials-wrong-length", &[("digits", &digits.to_string())])
                ),
                None => line,
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn check_place(place: Option<ibis_core::contract::Place>) -> String {
    match place {
        None => "-".to_owned(),
        Some(place) if place.aside => cli("cli-check-aside", &[]),
        Some(place) => format!("{}:{}", place.line, place.column),
    }
}

fn check_finding(finding: &Finding, show_revision: bool) -> String {
    let key = finding.key.as_deref().map(field).unwrap_or_default();
    let current = finding.current.as_deref().map(field).unwrap_or_default();
    let problem = match finding.problem {
        DocumentProblem::Unclosed => cli("cli-check-unclosed", &[]),
        DocumentProblem::WithoutKey => cli("cli-check-without-key", &[]),
        DocumentProblem::TwoKeys => cli("cli-check-two-keys", &[]),
        DocumentProblem::Locator => cli("cli-check-locator", &[]),
        DocumentProblem::PageOutOfRange => cli("verify-page", &[]),
        DocumentProblem::InvalidScan => cli("cli-check-scan", &[]),
        DocumentProblem::DamagedField => cli("cli-check-field", &[]),
        DocumentProblem::TooLong => cli("cli-check-too-long", &[]),
        DocumentProblem::Missing => cli("cli-check-missing", &[]),
        DocumentProblem::Ambiguous => cli("cli-check-ambiguous", &[]),
        DocumentProblem::Duplicate => cli("cli-check-duplicate", &[]),
        DocumentProblem::Damaged => cli("cli-check-damaged", &[]),
        DocumentProblem::CutShort => cli("cli-check-cut-short", &[]),
        DocumentProblem::Invalid => cli("cli-check-invalid", &[]),
        DocumentProblem::NotInSet => cli("cli-check-not-in-set", &[]),
        DocumentProblem::Changed => cli("cli-check-changed", &[]),
        DocumentProblem::TwiceInSet => cli("cli-check-twice-in-set", &[]),
        DocumentProblem::Uncompared => cli("cli-check-uncompared", &[]),
        DocumentProblem::Renamed => cli("cli-check-renamed", &[("current", &current)]),
        DocumentProblem::TitleChanged => cli("cli-check-title-changed", &[("current", &current)]),
        DocumentProblem::LeftMark => cli("cli-check-mark", &[("words", &current)]),
        DocumentProblem::ProjectKeyChanged => cli("cli-set-key-changed", &[("key", &key)]),
        DocumentProblem::CitesEverything => cli("cli-check-cites-everything", &[]),
        DocumentProblem::QuoteNotFound
        | DocumentProblem::QuoteSimilar
        | DocumentProblem::QuoteOnOtherPage
        | DocumentProblem::QuotePageDiffers
        | DocumentProblem::QuotePageRange
        | DocumentProblem::QuotePageUnknown
        | DocumentProblem::QuoteBeginning
        | DocumentProblem::QuoteUnclear
        | DocumentProblem::QuoteUnchecked => finding
            .quote_message(field, cli)
            .unwrap_or_else(|| cli("cli-check-quote-unchecked", &[])),
        DocumentProblem::QuoteWithoutLocator => cli("cli-check-quote-without-locator", &[]),
        DocumentProblem::BibliographyCaseDuplicate => {
            cli("cli-check-bib-case-duplicate", &[("key", &key), ("current", &current)])
        }
        DocumentProblem::BibliographyNotClosed => cli(
            "cli-check-bib-not-closed",
            &[("line", &finding.line.unwrap_or_default().to_string())],
        ),
    };
    let place = check_place(finding.place);
    let mut line = format!("{place}\t{key}\t{problem}");
    if show_revision && let Some(revision) = &finding.revision {
        line.push_str(&format!("\n\t\t{}", revision.message(field, cli)));
    }
    if let Some(help) = &finding.help {
        if !help.near_keys.is_empty() {
            let keys: Vec<_> = help.near_keys.iter().map(|key| field(key)).collect();
            line.push_str(&format!(
                "\n\t\t{}",
                cli("cli-check-near", &[("keys", &keys.join(", "))])
            ));
        }
        for candidate in &help.candidates {
            let work = field(&ibis_engine::missing_work(candidate));
            line.push_str(&format!("\n\t\t{}", cli("cli-check-candidate", &[("work", &work)])));
        }
        // A likely typo is fixed in the manuscript; otherwise offer the add.
        let source = help.candidates.iter().find_map(|candidate| candidate.key.as_deref());
        if help.decided
            && help.near_keys.is_empty()
            && let (Some(cited), Some(source)) = (finding.key.as_deref(), source)
        {
            line.push_str(&format!(
                "\n\t\t{}",
                cli("cli-check-add", &[("key", &field(cited)), ("source", &field(source))])
            ));
        }
    }
    line
}

fn entry_refusal(reason: EntryRefusal) -> String {
    match reason {
        EntryRefusal::NoOriginal => cli("cli-entry-no-original", &[]),
        EntryRefusal::Changed => cli("cli-entry-changed", &[]),
        EntryRefusal::Repeated => cli("cli-entry-repeated", &[]),
        EntryRefusal::Dependency => cli("cli-entry-dependency", &[]),
    }
}

/// Citation languages for `ibis styles --locales`.
pub(super) fn locale_list(mut result: DispatchResult) -> DispatchResult {
    if let Response::Engine(Reply::Styles(data)) = &result.data {
        result.text = Some(
            data.locales
                .iter()
                .map(|locale| format!("{}\t{}", field(&locale.tag), field(&locale.english)))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    result
}

fn library_name(library: &LibraryInfo, names: &BTreeMap<String, String>) -> String {
    let id = library.id.as_str();
    field(&names.get(id).cloned().unwrap_or_else(|| match library.zotero {
        Some(ibis_core::zotero::Library::Group(group)) => format!("Zotero group {group}"),
        _ if library.kind == ibis_core::contract::LibraryKind::Zotero => "Zotero".into(),
        _ => id.into(),
    }))
}

fn terminal_libraries(libraries: &[LibraryInfo], names: &BTreeMap<String, String>, out: Out) -> Option<String> {
    let width = out.width?;
    let labels = libraries
        .iter()
        .map(|library| library_name(library, names))
        .collect::<Vec<_>>();
    let columns = labels
        .iter()
        .map(|name| out::width(name))
        .max()
        .unwrap_or(0)
        .min(width / 2);
    let mut lines = vec![format!(
        "{} {}",
        libraries.len(),
        if libraries.len() == 1 { "library" } else { "libraries" }
    )];
    for (library, name) in libraries.iter().zip(labels) {
        let count = library.objects;
        let total = library.warnings_total;
        let name = out::truncate(&name, columns);
        let counts = format!(
            "{count} {}{}",
            if count == 1 { "item" } else { "items" },
            match total {
                0 => String::new(),
                1 => ", 1 warning".into(),
                n => format!(", {n} warnings"),
            }
        );
        lines.push(format!(
            "{}{} — {}",
            out.bold(&name),
            " ".repeat(columns - out::width(&name)),
            out.dim(&out::truncate(&counts, width.saturating_sub(columns + 3)))
        ));
        for (present, message) in [
            (library.refresh_error.is_some(), cli("cli-library-refresh-failed", &[])),
            (library.watch_warning.is_some(), cli("cli-library-not-watched", &[])),
        ] {
            if present {
                lines.extend(wrap_warning(&message, width));
            }
        }
        let shown = &library.warnings;
        for warning in shown.iter().take(10) {
            lines.extend(wrap_warning(&entry_warning(warning), width));
        }
        let listed = shown.len().min(10);
        if total > listed {
            lines.extend(wrap_warning(&format!("and {} more; see --json", total - listed), width));
        }
    }
    Some(lines.join("\n"))
}

fn wrap_warning(text: &str, width: usize) -> Vec<String> {
    let indent = " ".repeat(2.min(width.saturating_sub(1)));
    let available = width.saturating_sub(indent.len());
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let word = out::truncate(word, available);
        if !line.is_empty() && out::width(&line) + 1 + out::width(&word) > available {
            lines.push(format!("{indent}{line}"));
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&word);
    }
    if !line.is_empty() {
        lines.push(format!("{indent}{line}"));
    }
    lines
}

pub(crate) fn entry_warning(warning: &SourceWarning) -> String {
    let label = warning
        .entry
        .as_deref()
        .or(warning.key.as_deref())
        .map(field)
        .or_else(|| warning.line.map(|line| format!("entry on line {line}")));
    let field = warning.field.as_deref().map(field);
    let subject = field.map_or_else(|| "a field".into(), |field| format!("the \"{field}\" field"));
    let what = match warning.code {
        ibis_engine::WarningCode::Field | ibis_engine::WarningCode::WorkLimit
            if warning.cause == Some(ibis_engine::WarningCause::TooLarge)
                && warning
                    .field
                    .as_deref()
                    .is_some_and(|field| matches!(field, "issued" | "accessed" | "original-date" | "date")) =>
        {
            cli("cli-warning-text-kept", &[("subject", &subject)])
        }
        ibis_engine::WarningCode::Field => match warning.cause {
            Some(ibis_engine::WarningCause::TexCommand) => cli("cli-warning-text-kept", &[("subject", &subject)]),
            Some(ibis_engine::WarningCause::Date) => cli("cli-warning-date", &[("subject", &subject)]),
            Some(ibis_engine::WarningCause::UnknownField) => cli("cli-warning-unknown-field", &[]),
            Some(ibis_engine::WarningCause::UnknownType) => cli("cli-warning-unknown-type", &[]),
            Some(ibis_engine::WarningCause::Link) => cli("cli-warning-link", &[("subject", &subject)]),
            Some(ibis_engine::WarningCause::Names) => cli("cli-warning-names", &[("subject", &subject)]),
            _ => cli("cli-warning-fields-kept", &[("subject", &subject)]),
        },
        ibis_engine::WarningCode::DuplicateKey => cli("cli-warning-duplicate-key", &[]),
        ibis_engine::WarningCode::RepeatedKey | ibis_engine::WarningCode::KeyCase => {
            catalogue::sentence("source-warning", warning.code, Audience::Cli, &[])
        }
        ibis_engine::WarningCode::Syntax => {
            use ibis_engine::WarningCause as Cause;
            let cause = warning
                .cause
                .map(|cause| catalogue::sentence("cause", cause, Audience::Cli, &[]));
            if warning.field.is_some()
                && matches!(
                    warning.cause,
                    Some(Cause::UnexpectedText | Cause::MissingValue | Cause::Unbalanced | Cause::NotClosed)
                )
            {
                cli("cli-warning-syntax-mark", &[("subject", &subject)])
            } else if let Some(cause) = cause.filter(|_| warning.field.is_none()) {
                cli("cli-warning-syntax-cause", &[("cause", &cause)])
            } else if warning.field.as_deref().is_some() {
                cli("cli-warning-syntax-field", &[("subject", &subject)])
            } else {
                cli("cli-warning-syntax-entry", &[])
            }
        }
        ibis_engine::WarningCode::WorkLimit if label.is_some() => cli("cli-warning-entry-too-large", &[]),
        ibis_engine::WarningCode::WorkLimit => cli("cli-warning-library-incomplete", &[]),
        ibis_engine::WarningCode::InvalidAttachment => cli("cli-warning-attachment-skipped", &[]),
        _ => warning_line(warning).trim().to_owned(),
    };
    match label {
        Some(label) => format!("{label}: {what}"),
        None => what,
    }
}

pub(super) fn search_notes(
    health: &SourceHealth,
    libraries: &[LibraryInfo],
    names: &BTreeMap<String, String>,
) -> Vec<String> {
    health
        .findings
        .iter()
        .filter_map(|finding| {
            let SourceFinding::RefreshFailed {
                library,
                last_successful_read_ms,
                ..
            } = finding
            else {
                return None;
            };
            let name = libraries
                .iter()
                .find(|info| &info.id == library)
                .map(|info| library_name(info, names))
                .unwrap_or_else(|| "A library".into());
            let time = i64::try_from(*last_successful_read_ms)
                .ok()
                .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                .map(|time| {
                    time.to_zoned_datetime(jiff::tz::TimeZone::system())
                        .strftime("%-I:%M %p")
                        .to_string()
                });
            Some(match time {
                Some(time) => cli("cli-search-stale-at", &[("name", &name), ("time", &time)]),
                None => cli("cli-search-stale", &[("name", &name)]),
            })
        })
        .collect()
}

/// A source warning as a sentence.
pub(super) fn warning_line(warning: &SourceWarning) -> String {
    let key = warning.key.as_deref().map(field);
    let what = match (warning.code, key) {
        (ibis_engine::WarningCode::DuplicateKey, Some(key)) => {
            // In CSL-JSON this is the record's `id`, which is never a citation key.
            cli("cli-warning-duplicate-key-named", &[("key", &key)])
        }
        (ibis_engine::WarningCode::KeyCase, _) => cli("source-warning-key-case", &[]),
        (ibis_engine::WarningCode::RepeatedKey, Some(key)) => cli("cli-warning-repeated-key", &[("key", &key)]),
        (ibis_engine::WarningCode::ZoteroNewerThanTested, _) => catalogue::sentence(
            "source-warning",
            ibis_engine::WarningCode::ZoteroNewerThanTested,
            Audience::Cli,
            &[],
        ),
        (ibis_engine::WarningCode::Syntax, _) => cli("cli-warning-syntax", &[]),
        (ibis_engine::WarningCode::Field, _) => cli("cli-warning-field", &[]),
        (ibis_engine::WarningCode::WorkLimit, _) => cli("cli-warning-work-limit", &[]),
        (ibis_engine::WarningCode::InvalidAttachment, _) => cli("cli-warning-invalid-attachment", &[]),
        (ibis_engine::WarningCode::PdfsNotKept, _) => cli("cli-warning-pdfs-not-kept", &[]),
        (ibis_engine::WarningCode::CloudSyncedDirectory, _) => cli("cli-warning-cloud-directory", &[]),
        (ibis_engine::WarningCode::CitationKeysUnavailable, _) => cli("cli-warning-keys-unavailable", &[]),
        _ => cli("cli-warning-unknown", &[]),
    };
    // Why, from the engine's words for the warning's cause, when it gives one.
    let why = catalogue::cause(warning)
        .map(|cause| format!(" ({cause})"))
        .unwrap_or_default();
    match warning.line {
        Some(line) => format!("  line {line}: {what}{why}"),
        None => format!("  {what}{why}"),
    }
}

/// A word for a command line, quoted when this system's shell would otherwise split it.
pub(super) fn collection_match(found: &ibis_engine::CollectionMatch) -> String {
    let mut path = vec![field(&found.library_name)];
    path.extend(found.parent.as_deref().map(field));
    path.push(field(&found.name));
    format!(
        "{} ({}/{})",
        path.join(" / "),
        found.library.as_str(),
        field(&found.key)
    )
}

pub(super) fn quoted(text: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "/._-:".contains(c) || (cfg!(windows) && c == '\\');
    if !text.is_empty() && text.chars().all(plain) {
        text.to_owned()
    } else if cfg!(windows) {
        format!("\"{text}\"")
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

pub(super) fn field(text: &str) -> String {
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    super::terminal_display(&line)
}

/// What a `cite` run asked for, so findings can name the key and the output.
pub(super) struct Citing {
    pub labels: Vec<String>,
    /// The per-key options each item was given, such as `--omit-author`.
    pub flags: Vec<Vec<&'static str>>,
    pub output: String,
    pub form: CitationForm,
}
impl Citing {
    fn label(&self, item: usize) -> String {
        self.labels
            .get(item)
            .map_or_else(|| format!("item {}", item + 1), |key| format!("'{}'", field(key)))
    }
}

/// Sentences for a citation's refusals, losses and notices, without repeats.
pub(super) fn citation_report(data: &CitationResult, citing: &Citing, printed: bool) -> Vec<String> {
    let outcomes = &data.outcomes;
    let losses = &data.losses;
    let notices = &data.notices;
    let warnings = &data.warnings;
    let output = field(&citing.output);
    let mut lines = Vec::new();
    let refused: Vec<_> = outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            ItemOutcome::Refused { item, error } => Some((*item, *error)),
            ItemOutcome::Rendered { .. } | ItemOutcome::Unknown => None,
        })
        .collect();
    // The formatter refuses a whole citation it cannot print in full, so no one key is to blame.
    if refused.len() > 1
        && citing.form == CitationForm::Normal
        && refused
            .iter()
            .all(|(_, error)| *error == CitationError::UnsupportedForm)
    {
        lines.push(cli("cli-together-refused", &[("output", &output)]));
    } else {
        for (item, error) in refused {
            let flags = citing
                .flags
                .get(item)
                .map_or_else(String::new, |flags| flags.join(" and "));
            lines.push(refusal(error, &citing.label(item), &output, citing.form, &flags));
        }
    }
    for warning in warnings {
        let label = citing.label(warning.item);
        let kind = match warning.code {
            CitationWarningCode::SourceField | CitationWarningCode::Unknown => "warning",
            CitationWarningCode::SentenceCaseExpected => "note",
        };
        let said = catalogue::sentence("warning", warning.code, Audience::Cli, &[("reference", &label)]);
        lines.push(format!("{kind}: {said}"));
    }
    for loss in losses {
        // A newer engine's field or reason is named as needing a check, never as one Ibis knows.
        let what = if loss.field == LossField::Unknown {
            cli("cli-loss-something", &[])
        } else {
            cli(&catalogue::id("loss", loss.field), &[])
        };
        let target = loss
            .item
            .map(|item| format!(" for {}", citing.label(item)))
            .unwrap_or_default();
        let id = match loss.reason {
            LossReason::Unsupported => "cli-loss-left-out",
            LossReason::Flattened => "cli-loss-flattened",
            LossReason::Unknown => "cli-loss-unknown",
        };
        lines.push(cli(id, &[("output", &output), ("what", &what), ("target", &target)]));
    }
    // Notices describe printed text; a refused citation printed none.
    for notice in notices.iter().copied().filter(|_| printed) {
        lines.push(format!(
            "note: {}",
            catalogue::sentence("notice", notice, Audience::Cli, &[])
        ));
    }
    // A person reading English output needs no note; any other language is a choice to see.
    if let Some(language) = data
        .language
        .as_deref()
        .filter(|language| printed && *language != "en-US")
    {
        lines.push(cli("cli-citation-language", &[("language", &field(language))]));
    }
    if printed && let Some(destination) = &data.destination {
        lines.push(destination_note(destination));
    }
    let mut seen = std::collections::BTreeSet::new();
    lines.retain(|line| seen.insert(line.clone()));
    lines
}

/// What the app would do with this citation; pasting is on and permitted here.
fn destination_note(destination: &Destination) -> String {
    let name = destination.name.as_deref().unwrap_or("this app");
    let id = match destination.delivery {
        Decision::Paste => "cli-destination-paste",
        Decision::Copy(CopyReason::UnsupportedSystem) => "cli-destination-unsupported",
        Decision::Copy(CopyReason::Terminal) => "cli-destination-terminal",
        Decision::Copy(CopyReason::RemoteDesktop | CopyReason::VirtualMachine) => "cli-destination-remote",
        Decision::Copy(CopyReason::NonstandardShortcut) => "cli-destination-shortcut",
        Decision::Copy(_) => "cli-destination-copy",
    };
    cli(id, &[("name", name)])
}

fn refusal(error: CitationError, label: &str, output: &str, form: CitationForm, flags: &str) -> String {
    let form = catalogue::id("form", form);
    let form = form.strip_prefix("form-").unwrap_or_default();
    let args = [
        ("reference", label),
        ("output", output),
        ("form", form),
        ("options", flags),
    ];
    catalogue::citation(error, Audience::Cli, &args)
}

/// One of the command line's own sentences from the catalogue.
pub(super) fn cli(id: &str, args: &[(&str, &str)]) -> String {
    catalogue::text(id, None, args).unwrap_or_else(|| id.to_owned())
}

/// Fixed words for output that could not be written; the OS message is not repeated.
pub(super) fn write_failure(error: &std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::StorageFull {
        cli("cli-output-disk-full", &[])
    } else {
        cli("cli-output-unwritten", &[])
    }
}

/// The fallback sentence for each contract error code.
pub(super) fn code_sentence(code: ErrorCode) -> String {
    catalogue::code(code, Audience::Cli)
}

pub(super) fn file_failure(path: &Path, error: EngineError) -> String {
    unopened(path, &file_reason(path, error))
}

pub(super) fn unopened(path: &Path, reason: &str) -> String {
    cli(
        "cli-file-unopened",
        &[("path", &field(&path.display().to_string())), ("reason", reason)],
    )
}

/// Why a library file did not open, without naming it.
pub(super) fn file_reason(path: &Path, error: EngineError) -> String {
    // A folder of PDFs has a library only once someone keeps it.
    let probed = path.to_owned();
    let unkept = crate::bounded(move || {
        probed.is_dir() && std::fs::symlink_metadata(probed.join(ibis_sources::folder::LIBRARY_FILE)).is_err()
    });
    if unkept == Some(true) {
        return cli("cli-folder-not-kept", &[]);
    }
    if let Some(reason) = error.reason {
        return reason_sentence(reason);
    }
    let code = error.code;
    path_reason(path).unwrap_or_else(|| match code {
        ErrorCode::BadInput => catalogue::text("cli-file-unreadable", None, &[]).unwrap_or_default(),
        ErrorCode::SourceUnavailable => cli("cli-file-busy", &[]),
        ErrorCode::ResourceLimit => cli("cli-file-too-large", &[]),
        code => code_sentence(code),
    })
}

/// What the path itself shows: missing, a folder, or a file this program may not read.
pub(super) fn path_reason(path: &Path) -> Option<String> {
    // The bounded read has already failed; looking again is bounded too, so a
    // stalled disk or a path just replaced by a pipe cannot hold the command.
    // Without an answer in time, the read's own reason stands.
    let path = path.to_owned();
    crate::bounded(move || {
        use std::io::ErrorKind;
        let reason = match std::fs::metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => "cli-file-missing",
            Err(error) if error.kind() == ErrorKind::PermissionDenied => "cli-file-permission",
            Ok(metadata) if metadata.is_dir() => "cli-file-is-folder",
            // Only open regular files. Opening a pipe or a device can block.
            Ok(metadata)
                if metadata.is_file()
                    && std::fs::File::open(&path).is_err_and(|error| error.kind() == ErrorKind::PermissionDenied) =>
            {
                "cli-file-permission"
            }
            _ => return None,
        };
        Some(cli(reason, &[]))
    })
    .flatten()
}

pub(super) fn zotero_failure(error: EngineError, profiles: &[String]) -> String {
    let reason = match (error.code, error.reason) {
        (_, Some(reason)) => reason_sentence(reason),
        (ErrorCode::SourceUnavailable, None) => cli("cli-zotero-unavailable", &[]),
        (ErrorCode::BadInput, None) => cli("cli-zotero-damaged", &[]),
        (ErrorCode::NewerFormat, None) => cli("cli-zotero-newer", &[]),
        (ErrorCode::ResourceLimit, None) => cli("cli-zotero-too-large", &[]),
        (code, None) => code_sentence(code),
    };
    if error.reason == Some(ErrorReason::ZoteroProfileNeeded) && !profiles.is_empty() {
        let names: Vec<_> = profiles.iter().map(|name| field(name)).collect();
        return cli(
            "cli-zotero-unreadable-profiles",
            &[("reason", &reason), ("profiles", &names.join(", "))],
        );
    }
    cli("cli-zotero-unreadable", &[("reason", &reason)])
}

/// Why a citation key did not select exactly one reference.
pub(super) fn key_failure(
    key: &str,
    error: EngineError,
    libraries_open: bool,
    warnings: &[ibis_engine::SourceWarning],
    libraries: &[String],
) -> String {
    let shown = field(&key.chars().take(80).collect::<String>());
    let lines: Vec<usize> = warnings.iter().filter_map(|warning| warning.line).collect();
    match (error.code, error.reason) {
        (_, Some(ErrorReason::DuplicateKey)) => {
            let at = match lines.as_slice() {
                [] => String::new(),
                [line] => format!(" (line {line})"),
                [rest @ .., last] => format!(
                    " (lines {} and {last})",
                    rest.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
                ),
            };
            cli("cli-key-duplicate", &[("key", &shown), ("at", &at)])
        }
        (_, Some(ErrorReason::DamagedEntry)) => {
            let at = lines.first().map(|line| format!(" on line {line}")).unwrap_or_default();
            let why = warnings
                .first()
                .and_then(catalogue::cause)
                .map(|cause| format!(" ({cause})"))
                .unwrap_or_default();
            cli("cli-key-damaged", &[("key", &shown), ("at", &at), ("reason", &why)])
        }
        (_, Some(reason @ ErrorReason::LibraryCutShort)) => cli(
            "cli-key-library-incomplete",
            &[("key", &shown), ("reason", &reason_sentence(reason))],
        ),
        (_, Some(ErrorReason::AmbiguousKey)) if libraries.len() > 1 => {
            let names: Vec<_> = libraries.iter().map(|name| field(name)).collect();
            cli(
                "cli-key-ambiguous-libraries",
                &[("key", &shown), ("libraries", &names.join(", "))],
            )
        }
        (_, Some(ErrorReason::AmbiguousKey)) => cli("cli-key-ambiguous", &[("key", &shown)]),
        (ErrorCode::NotFound, _) if !libraries_open => cli("cli-key-without-library", &[("key", &shown)]),
        (ErrorCode::NotFound, _) => cli("cli-key-not-found-search", &[("key", &shown)]),
        (ErrorCode::BadInput, _) if key.is_empty() => cli("cli-key-empty", &[]),
        (ErrorCode::BadInput, _) if key.len() > 64 * 1024 => cli("cli-key-too-long", &[("key", &shown)]),
        (code, reason) => reason.map_or_else(|| code_sentence(code), reason_sentence),
    }
}

/// The sentence for each reason an engine error gives.
pub(super) fn reason_sentence(reason: ErrorReason) -> String {
    catalogue::sentence("reason", reason, Audience::Cli, &[])
}

#[cfg(test)]
fn test_library(id: &str, objects: usize) -> LibraryInfo {
    LibraryInfo {
        id: LibraryId::new(id).unwrap(),
        kind: ibis_core::contract::LibraryKind::Zotero,
        capabilities: vec![],
        revision: ibis_core::contract::Fingerprint::of_bytes(id.as_bytes()),
        objects,
        warnings: vec![],
        warnings_total: 0,
        refresh_error: None,
        refresh_reason: None,
        updated_at_ms: 0,
        watch_warning: None,
        zotero: None,
        zotero_web: None,
        duplicate_keys: Default::default(),
        repeats: Vec::new(),
        damaged_keys: Default::default(),
        cut_short: false,
        zotero_read: None,
    }
}
#[cfg(test)]
fn test_libraries(libraries: Vec<LibraryInfo>) -> Response {
    Response::Engine(Reply::Libraries(ibis_engine::health::Checked {
        value: ibis_engine::LibrariesResult {
            libraries,
            zotero_profiles: None,
            zotero_groups: None,
            zotero_installed: None,
            zotero_web: None,
            zotero_web_key_saved: None,
        },
        source_health: SourceHealth::of(std::iter::empty()),
    }))
}
#[cfg(test)]
fn test_search(hits: Vec<ibis_engine::SearchHit>) -> Response {
    Response::Engine(Reply::Search(Box::new(ibis_engine::SearchResult {
        snapshot: Snapshot::new(vec![]).unwrap().fingerprints().clone(),
        hits,
        text_generation: 0,
        closest_passages: vec![],
        complete: true,
        more_matches: false,
        unread: Vec::new(),
        list: None,
        collections: vec![],
        shorthand: None,
        kept_words: false,
        parsed_query: Default::default(),
        ignored: Vec::new(),
        has_completions: false,
        hint: None,
        source_health: SourceHealth::of(std::iter::empty()),
    })))
}

#[cfg(test)]
mod terminal_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn change_preview_removes_interface_marks_but_escapes_file_data() {
        let shown = ShownChange {
            title: "Add to \u{2068}Thesis\u{2069}".into(),
            notices: vec!["\u{2068}reed\u{2069} is already there.".into()],
            documents: vec![ibis_core::contract::ability::ShownDocument {
                name: "test\u{2068}.bib".into(),
                edits: vec![],
            }],
            yes: None,
            made: None,
            claims: vec![],
        };
        let summary = change_summary(&shown);
        assert!(summary.starts_with("Add to Thesis\ntest\\u{2068}.bib\nreed is already there.\n"));
        assert_eq!(crate::terminal_display(&summary), summary);
    }

    fn search_hit(key: &str, title: &str) -> ibis_engine::SearchHit {
        let record = Record {
            id: ItemRef { library: LibraryId::new("invented").unwrap(), key: "record:invented".into() },
            added_at: None,
            csl: serde_json::from_value(json!({"title":title, "author":[{"family":"Valé"},{"family":"Fen"},{"family":"Ng"},{"family":"Park"}], "issued":{"date-parts":[[2024]]}})).unwrap(),
            citation_keys: vec![CitationKey { value: key.into(), source: CitationKeySource::Zotero }],
            aliases: vec![], warnings: vec![], identifiers: vec![],
        };
        ibis_engine::SearchHit {
            attachments: vec![],
            reference: None,
            item: SnapshotObject::new(LibraryObject::Record(record)).unwrap(),
            title: Some(title.into()),
            score: 1,
            display: None,
            matched: vec![],
            partial: false,
            clues: vec![],
            updates: Vec::new(),
            dead_link: false,
            typo: false,
            highlight: None,
            said: None,
        }
    }

    fn hit(key: &str, title: &str) -> record::Row {
        projection::hit(&search_hit(key, title)).unwrap_or_else(|| panic!("synthetic row"))
    }

    #[test]
    fn eighty_and_120_columns_keep_hits_aligned_and_truncate_titles_by_display_width() {
        let hits = vec![
            hit("vale2024", &"城市庭園 e\u{301}lan ".repeat(30)),
            hit("fen2024longer", &"Lantern gardens ".repeat(30)),
            hit(&"longkey".repeat(9), &"城市庭園 ".repeat(30)),
        ];
        for width in [80, 120] {
            let text = record::terminal_search(
                &hits,
                width,
                Out {
                    width: Some(width),
                    color: false,
                },
            )
            .unwrap_or_default();
            let lines: Vec<_> = text.lines().collect();
            assert_eq!(lines.len(), 4, "{text}");
            assert!(lines.iter().all(|line| out::width(line) <= width), "{text}");
            assert!(lines[0].starts_with("vale2024       Valé et al. 2024  "), "{text}");
            assert!(lines[1].starts_with("fen2024longer  Valé et al. 2024  "), "{text}");
            assert!(lines[3].starts_with("  Valé et al. 2024  "), "{text}");
            for line in [lines[0], lines[1], lines[3]] {
                assert!(line.ends_with('…'), "{text}");
                assert!(out::width(line) >= width - 1, "{text}");
            }
            assert!(!text.contains('\x1b'));
        }
        // Plain stdout keeps the original four TSV columns, authors and title.
        assert_eq!(
            record::search_row(&hit("vale2024", "城市庭園")),
            Some("vale2024\tValé, Fen, Ng, et al.\t2024\t城市庭園".into())
        );
        let key = "長".repeat(100);
        let text = record::terminal_search(
            &[hit(&key, &"城市庭園".repeat(30))],
            80,
            Out {
                width: Some(80),
                color: false,
            },
        )
        .unwrap_or_default();
        assert_eq!(text.lines().count(), 2);
        assert_eq!(text.lines().next(), Some(key.as_str()));
        assert!(
            text.lines()
                .skip(1)
                .all(|line| out::width(line) <= 80 && line.ends_with('…')),
            "{text}"
        );
        for width in [1, 4] {
            let text = record::terminal_search(
                &[hit(&key, "Lantern gardens")],
                width,
                Out {
                    width: Some(width),
                    color: false,
                },
            )
            .unwrap_or_default();
            assert_eq!(text.lines().next(), Some(key.as_str()));
            assert!(text.contains("2024"), "only titles and authors shrink: {text}");
        }
    }

    #[test]
    fn terminal_warnings_name_entries_wrap_and_cap_while_pipes_include_causes() {
        let warnings: Vec<_> = (0..12)
            .map(|i| json!({"code":"field","entry":format!("vale{i}"),"field":"title","cause":"tex-command"}))
            .collect();
        let mut library = test_library("invented", 165);
        library.warnings = warnings
            .into_iter()
            .map(|warning| serde_json::from_value(warning).unwrap())
            .collect();
        library.warnings_total = 12;
        let data = test_libraries(vec![library]);
        let out = Out {
            width: Some(80),
            color: false,
        };
        let text = summary_reply(&data, Holdings::References, &BTreeMap::new(), out).unwrap_or_default();
        assert!(
            text.starts_with("1 library\nZotero — 165 items, 12 warnings\n"),
            "{text}"
        );
        assert!(
            text.contains("vale0: the \"title\" field couldn’t be fully converted; Ibis uses the"),
            "{text}"
        );
        assert!(
            text.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .contains("Ibis uses the text as written"),
            "{text}"
        );
        assert!(text.contains("vale9:"), "{text}");
        assert!(!text.contains("vale10:"), "{text}");
        assert!(text.ends_with("and 2 more; see --json"), "{text}");
        assert!(text.lines().all(|line| out::width(line) <= 80));
        assert_eq!(
            entry_warning(
                &serde_json::from_value(
                    json!({"code":"field","entry":"Invented keyless title","field":"issued","cause":"value"})
                )
                .unwrap()
            ),
            "Invented keyless title: the \"issued\" field couldn’t be fully converted; Ibis kept the reference with the fields it could read"
        );
        for (warning, said) in [
            (
                json!({"code":"syntax","line":179,"field":"title","cause":"unexpected-text"}),
                "entry on line 179: a comma, brace or quote is missing or left over near the \"title\" field; Ibis skips this entry",
            ),
            (
                json!({"code":"syntax","line":3,"cause":"no-key"}),
                "entry on line 3: this entry can’t be used, as it has no citation key; Ibis skips it",
            ),
        ] {
            assert_eq!(entry_warning(&serde_json::from_value(warning).unwrap()), said);
        }
        let plain = summary_reply(
            &data,
            Holdings::References,
            &BTreeMap::new(),
            Out {
                width: None,
                color: false,
            },
        )
        .unwrap_or_default();
        assert_eq!(
            plain,
            format!(
                "1 library\nZotero\t165 items, 12 warnings\n{}",
                ["  a field couldn’t be fully converted; check this entry (it uses a TeX command Ibis doesn’t understand, kept as written)"; 12].join("\n")
            )
        );
        assert_eq!(
            summary_reply(&test_search(vec![]), Holdings::References, &BTreeMap::new(), out).as_deref(),
            Some("No references matched. Try a shorter query.")
        );
        let mut unfinished = test_search(vec![]);
        if let Response::Engine(Reply::Search(ref mut data)) = unfinished {
            data.unread = vec![ibis_engine::UnreadPdfs {
                reason: ibis_engine::UnreadReason::StillReading,
                count: Some(3),
            }];
        }
        assert_eq!(
            summary_reply(&unfinished, Holdings::References, &BTreeMap::new(), out).as_deref(),
            Some("No matches yet. Ibis hasn’t searched 3 PDFs (still reading).")
        );
        let libraries = test_libraries(vec![test_library("one", 1), test_library("two", 165)]);
        let names = BTreeMap::from([("one".into(), "甲文".into()), ("two".into(), "Zotero".into())]);
        assert_eq!(
            summary_reply(&libraries, Holdings::References, &names, out).as_deref(),
            Some("2 libraries\n甲文   — 1 item\nZotero — 165 items")
        );
    }
}
