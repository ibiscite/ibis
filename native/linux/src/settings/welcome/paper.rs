//! The same document on the way in, while practising and in every style.
use super::*;
use crate::picker::rows::runs_markup;
use ibis_core::contract::picker::{PickerPracticePaper, PickerPracticePaperRequest};

pub(super) fn icon(id: Place) -> &'static str {
    match id {
        Place::GoogleDocs => "system-users-symbolic",
        Place::Word => "x-office-document-symbolic",
        Place::Latex => "text-x-generic-symbolic",
        Place::Markdown => "document-edit-symbolic",
        Place::Anywhere => "mail-unread-symbolic",
        Place::LibreOffice => "accessories-text-editor-symbolic",
    }
}

fn sentence(template: &str, citation: Option<&str>, current: bool) -> gtk::Label {
    let label = label("");
    label.add_css_class("ibis-welcome-sentence");
    let (before, after) = template.split_once("{IBIS_VALUE}").unwrap_or((template, ""));
    let escape = glib::markup_escape_text;
    if let Some(text) = citation {
        let text = escape(text);
        let ink = if current {
            format!("<b>{text}</b>")
        } else {
            text.to_string()
        };
        label.set_markup(&format!("{}{}{}", escape(before), ink, escape(after)));
    } else {
        label.set_markup(&format!("{}<b>│</b>", escape(before.trim_end())));
        label.update_property(&[gtk::accessible::Property::Label(before.trim_end())]);
    }
    label
}

impl Welcome {
    pub(super) fn paper(&self, place: &OnboardingPlace, state: Option<&WelcomeState>) -> gtk::Box {
        let opening = &self.declaration.onboarding.opening;
        let finished = place
            .finished
            .filter(|_| state.is_some_and(|s| s.output != place.output));
        let heading = self.text(opening.heading);
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.add_css_class("card");
        let title = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        title.add_css_class("ibis-document-bar");
        title.append(&symbol_small(icon(place.id)));
        title.append(&label(self.text(finished.unwrap_or(place.document))));
        page.append(&title);
        let body = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_GROUP);
        body.add_css_class("ibis-document");
        page.append(&body);
        let name = match if finished.is_some() { Place::Word } else { place.id } {
            Place::Anywhere => {
                let mail = &opening.mail;
                for (key, value) in [(mail.to, mail.people), (mail.subject, mail.topic)] {
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
                    let field = label(self.text(key));
                    field.add_css_class("dim-label");
                    row.append(&field);
                    row.append(&label(self.text(value)));
                    body.append(&row);
                }
                body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                None
            }
            Place::Word | Place::LibreOffice => {
                body.add_css_class("ibis-sample");
                Some(format!("1   {heading}"))
            }
            Place::GoogleDocs => Some(heading.to_owned()),
            Place::Latex => {
                body.add_css_class("monospace");
                Some(format!("\\section{{{heading}}}"))
            }
            Place::Markdown => {
                body.add_css_class("monospace");
                Some(format!("## {heading}"))
            }
        };
        if let Some(name) = name {
            let heading = label(&name);
            heading.add_css_class("title-2");
            body.append(&heading);
        }

        let papers = self.papers.borrow();
        let formatted = state.and_then(|s| papers.get(&s.output));
        for moment in &self.declaration.onboarding.moments {
            let Some(id) = moment.sentence else { continue };
            let Some(state) = state else {
                body.append(&sentence(self.text(id), Some(&place.citation), true));
                break;
            };
            let index = state.cited.iter().position(|line| line.moment == moment.id);
            let current = moment.id == state.moment;
            if !current && index.is_none() {
                continue;
            }
            let citation = index.and_then(|i| {
                let line = &state.cited[i];
                formatted
                    .and_then(|paper| paper.citations.get(i).map(String::as_str))
                    .or_else(|| (state.output == line.output).then_some(line.text.as_str()))
            });
            body.append(&sentence(self.text(id), citation, current));
        }
        if state.is_some_and(|s| s.moment == Moment::Style) {
            if let Some(paper) = formatted.filter(|paper| !paper.references.is_empty()) {
                let heading = label(self.text(self.declaration.onboarding.references));
                heading.add_css_class("heading");
                body.append(&heading);
                for entry in &paper.references {
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
                    for runs in [&entry.margin, &entry.content]
                        .into_iter()
                        .filter(|runs| !runs.is_empty())
                    {
                        let text = label("");
                        text.set_valign(gtk::Align::Start);
                        text.set_markup(&runs_markup(runs.iter()));
                        row.append(&text);
                    }
                    body.append(&row);
                }
            }
        } else {
            for width in [1.0, 0.91, 0.97, 0.62] {
                let line = gtk::Box::builder()
                    .accessible_role(gtk::AccessibleRole::Presentation)
                    .css_classes(["ibis-paper-line"])
                    .build();
                let inset = adw::Clamp::builder().child(&line).build();
                inset.set_margin_end(((1.0 - width) * 300.0) as i32);
                body.append(&inset);
            }
        }
        page
    }

    /// Format the entire document off the UI thread. A new landing or place
    /// invalidates even a reply already on its way back.
    pub(super) fn format(self: &Rc<Self>, state: &WelcomeState, place: &OnboardingPlace) {
        let revision = self.revision.get() + 1;
        self.revision.set(revision);
        self.papers.borrow_mut().clear();
        if state.cited.is_empty() {
            return;
        }
        let requests: Vec<_> = place
            .styles
            .iter()
            .map(|style| PickerPracticePaperRequest {
                output: style.output.to_owned(),
                citations: state.cited.iter().map(|line| line.items.clone()).collect(),
            })
            .collect();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = crate::engine::system_call(move |stream| {
                requests
                    .into_iter()
                    .map(|request| {
                        let paper = stream.request_picker_practice_paper(&request)?;
                        Ok((request.output, paper))
                    })
                    .collect::<std::io::Result<BTreeMap<String, PickerPracticePaper>>>()
            })
            .await;
            let Some(view) = weak.upgrade().filter(|view| view.revision.get() == revision) else {
                return;
            };
            match result {
                Ok(papers) => {
                    view.papers.replace(papers);
                    if let Some(state) = view
                        .state
                        .borrow()
                        .as_ref()
                        .filter(|s| !s.opening && s.moment != Moment::Library && s.moment != Moment::Ready)
                    {
                        view.show_paper(state);
                    }
                }
                Err(error) => view.problem(&error),
            }
        });
    }

    pub(super) fn show_paper(&self, state: &WelcomeState) {
        let place = self.place(state);
        self.sheet.set_child(Some(&self.paper(place, Some(state))));
        self.styles.set_sensitive(
            place
                .styles
                .iter()
                .all(|style| self.papers.borrow().contains_key(style.output)),
        );
    }
}
