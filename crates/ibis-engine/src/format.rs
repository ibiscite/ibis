//! Which format a citation uses, decided once for every front end:
//! the writing chosen for this app, then this app's format,
//! then what the file in front needs, then your format for this kind of app,
//! then a suggestion for the kind.
//!
//! Your format is two values: a key syntax for LaTeX, Markdown, Obsidian and
//! Typst apps and code editors, and a style for documents (word processors,
//! mail, browsers). Unlisted desktop apps use keys unless the person chose
//! Anywhere in Welcome. Key formats come first because the people Ibis serves
//! first write in LaTeX, Markdown or Obsidian (maintainer, 2026-11-16).
//! A value of the other kind never applies, so a style chosen in
//! Word never reaches a LaTeX file. The answer says which
//! level won, for the picker's header ("MLA · for Word", "Thesis").
//!
//! In a browser the website in front stands in for the app when Ibis could
//! read it: its own format, then what the destination table
//! says it is, so Overleaf gets LaTeX keys while Google Docs keeps your
//! style. A site Ibis does not list falls back to the browser. Projects stay
//! with the app: an address never selects one.
//!
//! An editor for any kind of text, such as Visual Studio Code, gets the keys
//! the file in front can use: LaTeX, Typst or Markdown. Your key format holds
//! there when that kind of file takes it.
use crate::outputs;
use crate::settings::Settings;
use ibis_core::contract::{OutputSpec, TextKind, settings::WritingPlace};
use ibis_core::destination::{AppId, OutputClass, System, edits_any_text, is_browser, lookup};
pub use ibis_core::destination::{FormatChoice, FormatFrom, FormatKind, WritingName};

/// The kind of `app`, what is suggested for it when nothing is chosen, and
/// whether Ibis knows its kind. Unlisted apps take keys by default.
/// A listed app of unknown kind (Notepad, a terminal, an AI app) counts
/// as documents, and so does no app at all: with
/// nothing captured (a picker opened from Ibis) the text is copied for any app.
fn kind(app: Option<&AppId>) -> (FormatKind, &'static str, bool) {
    let Some(app) = app else {
        return (FormatKind::Documents, outputs::DEFAULT_STYLE, false);
    };
    match lookup(app).map(|entry| entry.output) {
        Some(Some(OutputClass::Key(id))) => (FormatKind::Keys, id, true),
        Some(Some(OutputClass::Formatted)) => (FormatKind::Documents, outputs::DEFAULT_STYLE, true),
        Some(None) => (FormatKind::Documents, outputs::DEFAULT_STYLE, false),
        // A website Ibis does not list is a page in a browser.
        None if app.system == System::Web => (FormatKind::Documents, outputs::DEFAULT_STYLE, false),
        None => (FormatKind::Keys, outputs::UNLISTED_APP_KEYS, false),
    }
}

/// Ignore choices for the other kind of app. Preserve unavailable document styles.
fn listed(id: Option<&str>, kind: FormatKind) -> Option<std::borrow::Cow<'static, outputs::OutputInfo>> {
    let entry = outputs::or_default(Some(id?));
    (kind_of(&entry.output) == kind).then_some(entry)
}

fn choice(entry: &outputs::OutputInfo, from: FormatFrom, kind: FormatKind) -> FormatChoice {
    FormatChoice {
        output: entry.output.clone(),
        id: Some(entry.id.clone()),
        from,
        kind,
        writing: None,
    }
}

/// The format for a citation into `app` (none when no app was captured).
pub fn choose(settings: &Settings, app: Option<&AppId>) -> FormatChoice {
    choose_in(settings, app, None)
}

/// As [`choose`], with the kind of the file in front in `app`, if it is known.
fn choose_in(settings: &Settings, app: Option<&AppId>, text: Option<TextKind>) -> FormatChoice {
    let owner = kind_owner(settings, app, None);
    if let Some(chosen) = writing_choice(settings, app, owner) {
        return chosen;
    }
    let (kind, _, _) = kind(owner);
    // This app's format was chosen in it, so it holds whatever its kind.
    if let Some(entry) = app
        .and_then(|app| settings.app_output(app))
        .map(|id| outputs::or_default(Some(id)))
    {
        return choice(&entry, FormatFrom::App, kind);
    }
    usual_at(settings, app, None, text)
}

/// The project chosen for `app`, with `kind_of`'s kind.
fn writing_choice(settings: &Settings, app: Option<&AppId>, kind_of: Option<&AppId>) -> Option<FormatChoice> {
    let writing = writing_for(settings, app?)?;
    let name = WritingName {
        id: writing.name.clone(),
        name: writing.name.clone(),
    };
    Some(for_writing(&writing.format, name, kind_of))
}

/// The website that chooses the format: `site`, when it is one and `app` is
/// a browser. Anything else leaves the app to choose.
fn site_for<'a>(app: Option<&AppId>, site: Option<&'a AppId>) -> Option<&'a AppId> {
    site.filter(|site| site.system == System::Web && !site.normalized().is_empty() && app.is_some_and(is_browser))
}

/// A listed site chooses the kind before the app does. With Anywhere, an
/// unlisted app uses the document style just like a copy with no destination.
/// Keep the actual app for its project and remembered format.
fn kind_owner<'a>(settings: &Settings, app: Option<&'a AppId>, site: Option<&'a AppId>) -> Option<&'a AppId> {
    // An unlisted destination has no known kind. Prefer a chosen document
    // style to guessing keys there, but keep an explicit key default.
    let documents = settings.device.documents_for_unlisted_apps
        || settings.portable.key_output.is_none() && settings.portable.output.is_some();
    site_for(app, site)
        .filter(|site| lookup(site).is_some())
        .or_else(|| app.filter(|app| !documents || lookup(app).is_some()))
}

/// As [`choose`], for `app` with the website in front in it, if any: the
/// project chosen for the app, then the site's own format, then what the
/// table says the site is; a site Ibis does not list goes on with the app.
pub fn choose_at(
    settings: &Settings,
    app: Option<&AppId>,
    site: Option<&AppId>,
    text: Option<TextKind>,
) -> FormatChoice {
    let Some(at) = site_for(app, site) else {
        return choose_in(settings, app, text);
    };
    let owner = kind_owner(settings, app, site);
    let mut chosen = if let Some(chosen) = writing_choice(settings, app, owner) {
        chosen
    } else if let Some(entry) = settings.app_output(at).map(|id| outputs::or_default(Some(id))) {
        choice(&entry, FormatFrom::App, kind(owner).0)
    } else if lookup(at).is_some() {
        usual(settings, Some(at))
    } else {
        choose(settings, app)
    };
    chosen.kind = kind(owner).0;
    chosen
}

/// The key format a file of this kind takes when nothing is chosen.
pub(crate) fn for_text(text: TextKind) -> Option<&'static str> {
    use crate::settings::declaration::key_format;
    match text {
        TextKind::Latex => key_format(WritingPlace::Latex),
        TextKind::Markdown | TextKind::Quarto => key_format(WritingPlace::Markdown),
        TextKind::Typst => Some("typst"),
    }
}

/// Whether a file of this kind can use `output`. A bare key fits any.
fn fits(output: &OutputSpec, text: TextKind) -> bool {
    let OutputSpec::Key { syntax, .. } = output else {
        return false;
    };
    matches!(
        (syntax.as_str(), text),
        ("keys", _)
            | ("latex" | "biblatex", TextKind::Latex)
            | ("typst", TextKind::Typst)
            | (
                "pandoc" | "myst" | "jupyter" | "jekyll-scholar" | "multi-markdown" | "wiki-link",
                TextKind::Markdown | TextKind::Quarto
            )
    )
}

/// As [`usual`], for `app` with the website or the kind of file in front in it.
pub fn usual_at(
    settings: &Settings,
    app: Option<&AppId>,
    site: Option<&AppId>,
    text: Option<TextKind>,
) -> FormatChoice {
    let (kind, suggestion, _) = kind(kind_owner(settings, app, site));
    if let Some(text) = text.filter(|_| app.is_some_and(edits_any_text))
        && let Some(suited) = for_text(text)
        && !listed(settings.portable.key_output.as_deref(), FormatKind::Keys)
            .is_some_and(|yours| fits(&yours.output, text))
    {
        return choice(&outputs::or_default(Some(suited)), FormatFrom::File, kind);
    }
    usual_of(settings, kind, suggestion)
}

/// The suggestion before any particular format is chosen.
pub(crate) fn suggestion_at(
    settings: &Settings,
    app: Option<&AppId>,
    site: Option<&AppId>,
    text: Option<TextKind>,
) -> &'static str {
    let text = text.filter(|_| app.is_some_and(edits_any_text));
    text.and_then(for_text)
        .unwrap_or(kind(kind_owner(settings, app, site)).1)
}

/// The app or website whose remembered format [`choose_at`] uses, if one does.
pub fn remembered_for<'a>(settings: &Settings, app: Option<&'a AppId>, site: Option<&'a AppId>) -> Option<&'a AppId> {
    let saved = |id: &&AppId| settings.app_output(id).is_some();
    match site_for(app, site) {
        Some(site) if saved(&site) => Some(site),
        Some(site) if lookup(site).is_some() => None,
        _ => app.filter(saved),
    }
}

/// Where a format the person chooses now is remembered: the website, when
/// one is in front in a browser, or else the app.
pub fn remembers_for(app: Option<&AppId>, site: Option<&AppId>) -> Option<AppId> {
    site_for(app, site).or(app).cloned()
}

/// Forget the remembered format [`choose_at`] uses, whichever of the website
/// or the app it belongs to.
pub fn forget_at(settings: &mut Settings, app: Option<&AppId>, site: Option<&AppId>) {
    if let Some(id) = remembered_for(settings, app, site).cloned() {
        settings.forget_app_output(&id);
    }
}

/// Your format for this kind, or its suggestion, without an app override.
pub fn usual(settings: &Settings, app: Option<&AppId>) -> FormatChoice {
    usual_at(settings, app, None, None)
}

/// Your style for documents, or its suggestion: what Settings shows for them.
pub fn documents(settings: &Settings) -> FormatChoice {
    usual_of(settings, FormatKind::Documents, outputs::DEFAULT_STYLE)
}

fn usual_of(settings: &Settings, kind: FormatKind, suggestion: &str) -> FormatChoice {
    let yours = match kind {
        FormatKind::Documents => settings.portable.output.as_deref(),
        FormatKind::Keys => settings.portable.key_output.as_deref(),
    };
    if let Some(entry) = listed(yours, kind) {
        return choice(&entry, FormatFrom::Yours, kind);
    }
    let entry = outputs::or_default(Some(suggestion));
    choice(&entry, FormatFrom::Suggestion, kind)
}

/// The answer when a writing is chosen, also one that holds only for this
/// session: its format, in any kind of app, since the person chose it there.
pub fn for_writing(output: &OutputSpec, writing: WritingName, app: Option<&AppId>) -> FormatChoice {
    FormatChoice {
        id: outputs::named(output)
            .map(|entry| entry.id.clone())
            .or_else(|| match output {
                OutputSpec::Csl { style } => Some(style.clone()),
                OutputSpec::Preset { name } => Some(name.clone()),
                _ => None,
            }),
        output: output.clone(),
        from: FormatFrom::Writing,
        kind: kind(app).0,
        writing: Some(writing),
    }
}

/// As [`choose`], with `yours` standing in for your format: what a request
/// names (the CLI's `--format` or `--style`, MCP's `format` or `style`). A
/// writing or the app's own format still wins, as in the app. For an app of
/// a known kind it must be of that kind, as your format is; an app Ibis does
/// not know takes it whatever its kind, so nothing named is lost there.
pub fn choose_with(settings: &Settings, app: Option<&AppId>, yours: Option<&OutputSpec>) -> FormatChoice {
    let chosen = choose(settings, app);
    let known = kind(app).2;
    match yours {
        Some(output)
            if matches!(chosen.from, FormatFrom::Yours | FormatFrom::Suggestion)
                && (!known || matches!(output, OutputSpec::Template { .. }) || kind_of(output) == chosen.kind) =>
        {
            FormatChoice {
                id: outputs::named(output).map(|entry| entry.id.clone()),
                output: output.clone(),
                from: FormatFrom::Yours,
                kind: kind_of(output),
                writing: None,
            }
        }
        _ => chosen,
    }
}

pub(crate) fn kind_of(output: &OutputSpec) -> FormatKind {
    if matches!(output, OutputSpec::Key { .. }) {
        FormatKind::Keys
    } else {
        FormatKind::Documents
    }
}

/// A website never selects a project, however it was named (docs/design/delivery.md).
fn writing_for<'s>(settings: &'s Settings, app: &AppId) -> Option<&'s crate::settings::writings::Writing> {
    if app.system == System::Web {
        return None;
    }
    let id = settings.device.writing_apps.get(&crate::app_context::app_key(app))?;
    settings.device.writings.iter().find(|writing| &writing.name == id)
}

#[cfg(test)]
mod tests;
