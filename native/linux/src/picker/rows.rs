//! How one result, section or command is drawn.

use super::*;

#[derive(PartialEq)]
pub(super) struct SectionHead {
    pub index: usize,
    pub kind: PickerSectionKind,
    pub title: Option<String>,
    pub word: Option<(String, String)>,
    pub more: Option<String>,
}

pub(super) fn section_rows(sections: Vec<PickerSection>, query: &str) -> (Vec<Row>, Vec<SectionHead>) {
    let mut rows = Vec::new();
    let mut heads = Vec::new();
    for section in sections.into_iter().filter(|section| !section.rows.is_empty()) {
        // The engine says which sections stand under a heading.
        if section.heading {
            heads.push(SectionHead {
                index: rows.len(),
                kind: section.kind,
                title: section.title,
                word: section.word.map(|word| (query.to_owned(), word)),
                more: section.more,
            });
        }
        rows.extend(section.rows);
    }
    (rows, heads)
}

pub(super) fn section_header(kind: PickerSectionKind, title: Option<&str>, palette: bool) -> gtk::Label {
    // The engine names a command group; otherwise the palette lists actions, not matches.
    let label = match kind {
        _ if title.is_some() => title.unwrap_or_default().to_owned(),
        _ if palette => word("palette-actions-title"),
        PickerSectionKind::Chosen => word("picker-chosen-references"),
        PickerSectionKind::Best => word("picker-best-matches"),
        PickerSectionKind::Closest => word("picker-closest-matches"),
        PickerSectionKind::Pasted => word("picker-pasted-list"),
        PickerSectionKind::CitedHere | PickerSectionKind::RecentlyAdded => {
            let state = if kind == PickerSectionKind::CitedHere {
                "cited"
            } else {
                "added"
            };
            catalogue::text("picker-recent-heading", None, &[("state", state)]).unwrap_or_default()
        }
    };
    gtk::Label::builder()
        .label(label)
        .accessible_role(gtk::AccessibleRole::Heading)
        .xalign(0.0)
        .css_classes(["caption-heading", "dim-label", "ibis-results-heading"])
        .build()
}

pub(super) fn command_row(row: &Row, actions: &[PickerAction]) -> gtk::ListBoxRow {
    let line = gtk::Box::builder()
        .spacing(design::GAP_GROUP)
        .margin_start(design::GAP_GROUP)
        .margin_end(design::GAP_GROUP)
        .build();
    if let Some(action) = actions.iter().find(|a| Some(a.id) == row.command) {
        let icon = gtk::Image::from_icon_name(if action.checked == Some(true) {
            "object-select-symbolic"
        } else {
            &action.symbol
        });
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        line.append(&icon);
    }
    line.append(
        &gtk::Label::builder()
            .label(&row.title)
            .xalign(0.0)
            .hexpand(true)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .lines(2)
            .ellipsize(pango::EllipsizeMode::End)
            .build(),
    );
    // Refusals come back as both row metadata and the palette's reads_as.
    // Only a shortcut belongs beside the title or in the accessible row name.
    let shortcut = row.bylines.first().and_then(|text| Binding::parse(text));
    let detail = if let Some(key) = &shortcut {
        let key = keys::shown(&key.chord());
        line.append(
            &gtk::Label::builder()
                .label(&key)
                .css_classes(["dim-label", "caption"])
                .build(),
        );
        key
    } else {
        String::new()
    };
    let view = gtk::ListBoxRow::builder().focusable(false).child(&line).build();
    let label = joined([row.title.as_str(), detail.as_str()], " ");
    view.update_property(&[gtk::accessible::Property::Label(&label)]);
    view
}

pub(crate) fn joined<const N: usize>(parts: [&str; N], separator: &str) -> String {
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

pub(crate) fn apply_result_style(
    results: &gtk::ListBox,
    window: &impl IsA<gtk::Widget>,
    density: Density,
    size: TextSize,
) {
    for (class, shown) in [("ibis-medium", Density::Medium), ("ibis-large", Density::Large)] {
        if density == shown {
            results.add_css_class(class);
        } else {
            results.remove_css_class(class);
        }
    }
    let class = match size {
        TextSize::Smaller => Some("ibis-text-smaller"),
        TextSize::Default => None,
        TextSize::Larger => Some("ibis-text-larger"),
    };
    for known in ["ibis-text-smaller", "ibis-text-larger"] {
        if Some(known) != class {
            window.remove_css_class(known);
        }
    }
    if let Some(class) = class
        && !window.has_css_class(class)
    {
        window.add_css_class(class);
    }
}

fn marked(text: &str, marks: &[ibis_core::contract::picker::PickerMark]) -> String {
    let Some(mark) = marks.iter().find(|mark| mark.line == text) else {
        return glib::markup_escape_text(text).to_string();
    };
    let mut line = String::new();
    let mut chars = text.chars();
    let mut from = 0;
    for range in &mark.ranges {
        let before: String = chars.by_ref().take(range.start - from).collect();
        let found: String = chars.by_ref().take(range.end - range.start).collect();
        line.push_str(&glib::markup_escape_text(&before));
        line.push_str(&format!("<b><u>{}</u></b>", glib::markup_escape_text(&found)));
        from = range.end;
    }
    line.push_str(&glib::markup_escape_text(chars.as_str()));
    line
}

#[test]
fn marks_keep_a_title_literal_and_make_the_match_heavier() {
    use ibis_core::contract::picker::{PickerMark, PickerRange};
    let mark = PickerMark {
        line: "Vale & <Hérons>".into(),
        ranges: vec![PickerRange { start: 8, end: 14 }],
    };
    assert_eq!(
        marked("Vale & <Hérons>", &[mark]),
        "Vale &amp; &lt;<b><u>Hérons</u></b>&gt;"
    );
    let text = "𠀀 & <中国历史>";
    let mark = PickerMark {
        line: text.into(),
        ranges: vec![PickerRange { start: 5, end: 7 }],
    };
    assert_eq!(marked(text, &[mark]), "𠀀 &amp; &lt;<b><u>中国</u></b>历史&gt;");
}

pub(crate) fn reference_row(
    row: &Row,
    note: Option<&str>,
    icon: Option<&str>,
    added: bool,
) -> (gtk::ListBoxRow, gtk::Box) {
    let date = row_date(row).unwrap_or_default();
    let note = note.unwrap_or_default();
    let flag = row.flag.as_ref().map_or("", |flag| flag.title.as_str());
    let parts = [flag, row.bylines.first().map_or("", String::as_str), date, note];
    let spoken = joined(parts, " · ");
    let sentence = row
        .sentence
        .as_ref()
        .map(|s| s.words.iter().map(|w| w.text.as_str()).collect::<String>());
    let headline = sentence.as_deref().unwrap_or(&row.title);
    let reasons = row
        .sentence
        .as_ref()
        .map_or_else(|| row.match_reasons.join(" · "), |s| s.place.clone());
    let label = |value: &str, parts: &[&str], lines, classes: &[&str]| {
        let label = gtk::Label::builder()
            .label(value)
            .wrap(lines > 1)
            .lines(lines)
            .ellipsize(pango::EllipsizeMode::End)
            .wrap_mode(pango::WrapMode::WordChar)
            .visible(!value.is_empty())
            .xalign(0.0)
            .css_classes(classes.to_vec())
            .build();
        if !row.marks.is_empty() {
            let marked = parts
                .iter()
                .filter(|part| !part.is_empty())
                .map(|part| marked(part, &row.marks))
                .collect::<Vec<_>>();
            label.set_markup(&marked.join(" · "));
        }
        label
    };
    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .valign(gtk::Align::Center)
        .hexpand(true)
        .build();
    text.append(&label(headline, &[headline], 2, &["ibis-row-title"]));
    if sentence.is_some() {
        text.append(&label(&row.title, &[&row.title], 1, &["dim-label", "ibis-row-byline"]));
    }
    text.append(&label(&spoken, &parts, 1, &["dim-label", "ibis-row-byline"]));
    text.append(&label(
        &reasons,
        &[&reasons],
        1,
        &["dim-label", "ibis-row-byline", "ibis-match-reason"],
    ));
    text.set_accessible_role(gtk::AccessibleRole::Presentation);
    let trailing = gtk::Box::builder()
        .spacing(design::GAP_RELATED)
        .valign(gtk::Align::Center)
        .build();
    let content = gtk::Box::builder()
        .spacing(design::GAP_GROUP)
        .margin_start(design::GAP_GROUP)
        .margin_end(design::GAP_GROUP)
        .margin_top(design::GAP_RELATED)
        .margin_bottom(design::GAP_RELATED)
        .build();
    if let Some(icon) = icon {
        let icon = gtk::Image::from_icon_name(icon);
        icon.set_accessible_role(gtk::AccessibleRole::Presentation);
        icon.add_css_class("dim-label");
        content.append(&icon);
    }
    content.append(&text);
    content.append(&trailing);
    let number = gtk::Label::builder()
        .halign(gtk::Align::End)
        .valign(gtk::Align::Center)
        .margin_end(design::GAP_GROUP)
        .visible(false)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .css_classes(["ibis-keycap", "numeric"])
        .build();
    let overlay = gtk::Overlay::builder().child(&content).build();
    overlay.add_overlay(&number);
    let view = gtk::ListBoxRow::builder().child(&overlay).build();
    let cited = word("picker-native-cited");
    let name = joined(
        [
            sentence.as_deref().unwrap_or_default(),
            row.title.as_str(),
            &spoken,
            &reasons,
            if added { &cited } else { "" },
        ],
        " ",
    );
    view.update_property(&[gtk::accessible::Property::Label(&name)]);
    let tooltip = joined(
        [
            sentence.as_deref().unwrap_or_default(),
            row.title.as_str(),
            flag,
            &row.full_byline,
            &reasons,
            row.citation_key.as_deref().unwrap_or_default(),
        ],
        "
",
    );
    view.set_tooltip_text(Some(&tooltip));
    (view, trailing)
}

pub(crate) fn row_action(icon: &str, label: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(label)
        .focus_on_click(false)
        .css_classes(["flat"])
        .build();
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    button
}

/// Shows Alt+1 to 9 on `numbered`, in order, and hides every other row's keycap.
pub(super) fn show_row_numbers(results: &gtk::ListBox, numbered: &[gtk::ListBoxRow]) {
    let keycap = |row: &gtk::ListBoxRow| {
        row.child()
            .and_downcast::<gtk::Overlay>()
            .and_then(|overlay| overlay.last_child())
            .and_downcast::<gtk::Label>()
    };
    for row in std::iter::successors(results.first_child(), |row| row.next_sibling())
        .filter_map(|row| row.downcast::<gtk::ListBoxRow>().ok())
    {
        let Some(label) = keycap(&row) else { continue };
        match numbered.iter().position(|shown| *shown == row) {
            Some(index) => {
                let digit = gdk::Key::from_name((index + 1).to_string()).unwrap_or(gdk::Key::_1);
                label.set_text(&gtk::accelerator_get_label(digit, gdk::ModifierType::ALT_MASK));
                label.set_visible(true);
            }
            None => label.set_visible(false),
        }
    }
}

/// Pango markup for a rich citation, or None when its runs do not spell the plain text.
pub(crate) fn display_markup(display: &DisplayTree, text: &str) -> Option<String> {
    let runs = || display.nodes.iter().flat_map(|node| &node.content);
    if runs().map(|run| run.text.as_str()).collect::<String>() != text
        || runs()
            .all(|run| !run.italic && !run.bold && !run.small_caps && !run.underline && run.script == Script::Normal)
    {
        return None;
    }
    Some(runs_markup(runs()))
}

pub(crate) fn runs_markup<'a>(runs: impl Iterator<Item = &'a ibis_core::contract::citation::DisplayRun>) -> String {
    runs.map(|run| {
        let mut markup = glib::markup_escape_text(&run.text).to_string();
        for (on, open, close) in [
            (run.italic, "<i>", "</i>"),
            (run.bold, "<b>", "</b>"),
            (run.underline, "<u>", "</u>"),
            (run.small_caps, "<span font_variant=\"small-caps\">", "</span>"),
            (run.script == Script::Superscript, "<sup>", "</sup>"),
            (run.script == Script::Subscript, "<sub>", "</sub>"),
        ] {
            if on {
                markup = format!("{open}{markup}{close}");
            }
        }
        markup
    })
    .collect()
}

pub(super) fn restored_selection(previous: &[PickerEntry], entries: &[PickerEntry], index: usize) -> usize {
    previous
        .get(index)
        .and_then(|selected| {
            entries.iter().position(|entry| {
                entry.row.id == selected.row.id && entry.edit_target.occurrence == selected.edit_target.occurrence
            })
        })
        .unwrap_or_else(|| index.min(entries.len().saturating_sub(1)))
}
