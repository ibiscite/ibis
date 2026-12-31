//! The window belongs to one settings connection. Only displayed controls have
//! answers. Native effects are returned to the caller, never run by the view.
use super::{declaration as d, detail};
use SettingsChangeRequest as Change;
use SettingsDetailAction as Effect;
use SettingsPart as Part;
use ibis_core::contract::{EngineError, ErrorCode, Language, settings::*};
use std::collections::HashMap;
use std::sync::OnceLock;

// Only the localized declarations are fixed. Permissions and update availability
// belong to the current window and can change between two keystrokes.
fn search_declaration(language: Language) -> Result<&'static d::Declaration, EngineError> {
    static DECLARATIONS: [OnceLock<Result<d::Declaration, d::DeclarationError>>; Language::ALL.len()] =
        [const { OnceLock::new() }; Language::ALL.len()];
    let index = Language::ALL
        .iter()
        .position(|&item| item == language)
        .ok_or_else(bad)?;
    DECLARATIONS[index]
        .get_or_init(|| d::compile(d::Platform::HERE, language))
        .as_ref()
        .map_err(|_| bad())
}

#[derive(Default)]
pub(crate) struct Window {
    number: u64,
    page: Option<SettingsPageId>,
    path: Vec<SettingsDetailTarget>,
    query: String,
    controls: HashMap<String, Answer>,
    pending: Option<Pending>,
    opened: Option<(SettingsFile, bool)>,
    pub(crate) key_refusal: Option<(SettingsRowId, String)>,
    pub(crate) updates: Option<UpdatesResult>,
}

#[derive(Clone, Copy)]
enum Pending {
    Stay,
    Back,
    Inspect,
    OpenFile,
    Update,
    Key(SettingsRowId),
}

enum Answer {
    Record,
    Press(Effect),
    Set(bool, Effect),
    Choose(Vec<SettingsDetailChoice>),
    Field(SettingsEntry, bool),
}

fn words(id: &'static str) -> String {
    d::Platform::HERE
        .text(crate::catalogue::language(), id)
        .unwrap_or_else(|_| id.to_owned())
}
fn change(request: Change) -> Effect {
    Effect::Change {
        request,
        return_to_parent: false,
    }
}
fn bad() -> EngineError {
    ErrorCode::BadInput.into()
}

impl Window {
    pub(crate) fn opening(&mut self, file: &SettingsFile) {
        if matches!(self.pending, Some(Pending::OpenFile)) {
            self.opened = Some((file.clone(), false));
        }
    }

    fn step(&mut self, input: SettingsAct) -> Result<Option<Effect>, EngineError> {
        use SettingsAct::*;
        if let Some(pending) = self.pending {
            let Finished {
                screen,
                success,
                chosen,
            } = input
            else {
                return Err(bad());
            };
            if screen != self.number || (chosen.is_some() && !(success && matches!(pending, Pending::Inspect))) {
                return Err(bad());
            }
            self.pending = None;
            match pending {
                Pending::Back if success => {
                    self.path.pop();
                    self.query.clear();
                }
                Pending::Inspect if chosen.is_some() => {
                    self.path = vec![SettingsDetailTarget::ImportPreflight { file: chosen }];
                    self.query.clear();
                }
                Pending::OpenFile => {
                    if let Some((_, failed)) = &mut self.opened {
                        *failed = !success;
                    }
                }
                Pending::Key(row) if !success => self.key_refusal = Some((row, words("settings-choice-failed"))),
                Pending::Update if !success => {
                    if let Some(status) = &mut self.updates {
                        status.text = words("picker-native-request-failed");
                    }
                }
                _ => {}
            }
            return Ok(None);
        }
        let effect = match input {
            Show { page, detail } => {
                // What a key was refused for belongs to the visit it was pressed in.
                self.key_refusal = None;
                self.page = Some(page);
                self.path = detail.into_iter().collect();
                self.query.clear();
                return Ok(None);
            }
            Back { screen } if screen == self.number => {
                self.key_refusal = None;
                self.path.pop();
                self.query.clear();
                return Ok(None);
            }
            Refresh {} => return Ok(None),
            Filter { query } if query.len() <= 4096 && !self.path.is_empty() => {
                self.query = query;
                return Ok(None);
            }
            Record { screen, row, binding } if screen == self.number && binding.len() <= 4096 => {
                if !matches!(self.controls.get(&format!("{row:?}")), Some(Answer::Record)) {
                    return Err(bad());
                }
                change(Change::SetKey {
                    row,
                    binding: Some(binding),
                })
            }
            Press { screen, id } if screen == self.number => {
                let Some(Answer::Press(effect)) = self.controls.get(&id) else {
                    return Err(bad());
                };
                effect.clone()
            }
            Set { id, on } => {
                let Some(Answer::Set(was, effect)) = self.controls.get(&id) else {
                    return Err(bad());
                };
                if on == *was {
                    return Ok(None);
                }
                effect.clone()
            }
            Choose { id, option } => {
                let Some(Answer::Choose(options)) = self.controls.get(&id) else {
                    return Err(bad());
                };
                options.iter().find(|o| o.id == option).ok_or_else(bad)?.action.clone()
            }
            Enter { id, text } if text.len() <= 4096 => {
                let Some(Answer::Field(entry, back)) = self.controls.get(&id) else {
                    return Err(bad());
                };
                Effect::Change {
                    request: Change::Enter {
                        entry: entry.clone(),
                        text: (!text.is_empty()).then_some(text),
                    },
                    return_to_parent: *back,
                }
            }
            _ => return Err(bad()),
        };
        match effect {
            Effect::Navigate { target } if self.path.len() < 32 => {
                self.path.push(target);
                self.query.clear();
            }
            Effect::Navigate { .. } => return Err(bad()),
            Effect::Page { page } => {
                self.page = Some(page);
                self.path.clear();
                self.query.clear();
            }
            Effect::Refresh {} => (),
            other => {
                self.pending = Some(match &other {
                    Effect::Change {
                        return_to_parent: true, ..
                    } => Pending::Back,
                    Effect::PickFile { picker } if picker.entry.is_none() => Pending::Inspect,
                    Effect::Command {
                        row: SettingsRowId::SettingsFile,
                        ..
                    } if cfg!(target_os = "linux") => Pending::OpenFile,
                    Effect::Command { update: Some(_), .. } => Pending::Update,
                    Effect::Change {
                        request: Change::SetKey { row, .. },
                        ..
                    } => Pending::Key(*row),
                    _ => Pending::Stay,
                });
                return Ok(Some(other));
            }
        }
        Ok(None)
    }

    /// Rows the page leaves out for now, so a search never leads to them.
    fn hides(&self, row: &d::Row, has_grants: impl FnOnce() -> Result<bool, EngineError>) -> Result<bool, EngineError> {
        // Nothing to allow before an app is connected.
        if row.id == SettingsRowId::AiPermission {
            return Ok(!has_grants()?);
        }
        Ok(row.capability == d::Capability::Updates
            && self.updates.as_ref().is_some_and(|updates| {
                let status = matches!(row.control, d::Control::Status { .. }) && updates.managed_by.is_some();
                !updates.available && !status
            }))
    }

    /// The rows a search finds on the pages as they stand, in the engine's language.
    pub(crate) fn search(
        &self,
        query: &str,
        mut grants: impl FnMut() -> Result<bool, EngineError>,
    ) -> Result<d::SearchResult, EngineError> {
        if query.trim().is_empty() {
            return Ok(d::SearchResult { hits: Vec::new() });
        }
        let declaration = search_declaration(crate::catalogue::language())?;
        let rows = || declaration.pages.iter().flat_map(|p| &p.groups).flat_map(|g| &g.rows);
        let mut hits = Vec::new();
        for hit in declaration.search(query) {
            let row = rows().find(|row| row.id == hit.row).ok_or_else(bad)?;
            if !self.hides(row, &mut grants)? {
                hits.push(hit);
            }
        }
        Ok(d::SearchResult { hits })
    }

    pub(crate) fn act(
        &mut self,
        input: SettingsAct,
        saved: &SettingsResult,
        mut read: impl FnMut(SettingsDetailRequest) -> Result<detail::SettingsDetailResult, EngineError>,
    ) -> Result<SettingsScreen, EngineError> {
        // Do not strand a still-visible page if a detail cannot be read.
        let previous = (self.number, self.page, self.path.clone(), self.query.clone());
        let effect = self.step(input)?;
        let result = self.draw(effect, saved, &mut read);
        if result.is_err() {
            (self.number, self.page, self.path, self.query) = previous;
            self.pending = None;
        }
        result
    }

    fn draw(
        &mut self,
        effect: Option<Effect>,
        saved: &SettingsResult,
        read: &mut impl FnMut(SettingsDetailRequest) -> Result<detail::SettingsDetailResult, EngineError>,
    ) -> Result<SettingsScreen, EngineError> {
        let open = self.page.unwrap_or(SettingsPageId::General);
        let pages = d::platform_pages(d::Platform::HERE);
        let pane = pages.iter().find(|p| p.id == open).ok_or_else(bad)?;
        self.number = self.number.checked_add(1).ok_or_else(bad)?;
        let mut screen = SettingsScreen {
            number: self.number,
            open,
            detail: self.path.last().cloned(),
            back: !self.path.is_empty(),
            title: words(pane.title),
            pages: pages
                .iter()
                .map(|p| SettingsTab {
                    id: p.id,
                    title: words(p.title),
                    symbol: p.symbol.into(),
                })
                .collect(),
            body: vec![],
            reset: None,
            search: None,
            working: effect.is_some(),
            effect,
        };
        if screen.working {
            return Ok(screen);
        }
        if open == SettingsPageId::Ai && self.path.is_empty() {
            screen.body.push(SettingsSection {
                symbol: None,
                caption: None,
                title: None,
                footer: None,
                collapsed: false,
                rows: vec![native(SettingsSlot::Additions)],
            });
        }
        let mut view = View::default();
        if let Some(target) = self.path.last() {
            let page = read(SettingsDetailRequest {
                target: target.clone(),
                query: Some(self.query.clone()),
            })?;
            screen.title = page.title.clone();
            screen.search = page.search_prompt.clone();
            let scope = ibis_core::contract::Fingerprint::of_bytes(&serde_json::to_vec(target).map_err(|_| bad())?);
            screen.body = view.details(scope.as_str(), page, target);
            if let SettingsDetailTarget::OnlineServices { at: Some(at) } = target
                && let Some(line) = screen
                    .body
                    .iter_mut()
                    .flat_map(|section| &mut section.rows)
                    .find(|line| line.id.rsplit('/').next() == Some(at))
            {
                line.origin = Some(SettingsRowId::OnlineServices);
            }
        } else {
            let mac = matches!(d::Platform::HERE, d::Platform::MacOS);
            let rows = || pane.groups.iter().flat_map(|g| &g.rows);
            let changed = rows().any(|row| saved.changed_rows.contains(&row.id));
            let automatic_updates = rows().any(|r| r.id == SettingsRowId::AutomaticUpdates);
            if mac && (changed || automatic_updates) {
                let id = format!("reset/{open:?}");
                view.controls
                    .insert(id.clone(), Answer::Press(change(Change::ResetPage { page: open })));
                screen.reset = Some(SettingsPageReset {
                    id,
                    label: words(pane.reset),
                    changed,
                    automatic_updates,
                });
            }
            for (index, group) in pane.groups.iter().enumerate() {
                let (mut rows, mut own) = (vec![], vec![]);
                for (i, row) in group.rows.iter().enumerate() {
                    if self.hides(row, || {
                        Ok(read(SettingsDetailRequest {
                            target: SettingsDetailTarget::AssistantGrants {},
                            query: None,
                        })?
                        .has_grants())
                    })? {
                        continue;
                    }
                    if let d::Control::Detail {
                        target, button: None, ..
                    } = &row.control
                        && !matches!(row.binding, d::Binding::DetailLink)
                    {
                        let page = read(SettingsDetailRequest {
                            target: target.clone(),
                            query: None,
                        })?;
                        let mut inline = view.details(&format!("{:?}", row.id), page, target);
                        if matches!(row.id, SettingsRowId::OnlineServices | SettingsRowId::AiApps) {
                            rows.push(SettingsLine {
                                id: format!("{:?}/heading", row.id),
                                origin: Some(row.id),
                                label: words(row.label),
                                description: words(row.help_line),
                                help: Some(words(row.help)),
                                ..Default::default()
                            });
                        } else if let Some(item) = inline
                            .iter_mut()
                            .flat_map(|g| &mut g.rows)
                            // The mark beside the version has words too, but it is a picture.
                            .find(|line| !line.label.is_empty() && line.facts.is_empty())
                        {
                            item.origin = Some(row.id);
                        }
                        for (section_index, section) in inline.into_iter().enumerate() {
                            // Below the group's last row a titled part stands as a group of its own.
                            if section.title.is_some() && i + 1 == group.rows.len() && !group.collapsed {
                                own.push(section);
                                continue;
                            }
                            if let Some(label) = section.title {
                                rows.push(SettingsLine {
                                    id: format!("{:?}/section/{section_index}", row.id),
                                    label,
                                    ..Default::default()
                                });
                            }
                            rows.extend(section.rows);
                        }
                        continue;
                    }
                    if row.capability == d::Capability::Updates
                        && let Some(updates) = &self.updates
                    {
                        rows.push(view.update(row, updates)?);
                        continue;
                    }
                    let mut line = view.row(row, saved)?;
                    if mac {
                        if let d::Control::Detail {
                            direct: true, target, ..
                        } = &row.control
                        {
                            let picker = detail::backup_picker(matches!(target, SettingsDetailTarget::Import {}));
                            view.controls
                                .insert(line.id.clone(), Answer::Press(Effect::PickFile { picker }));
                        }
                        if let Some(d::Condition::On { key }) = row.enabled_when
                            && i > 0
                        {
                            line.indented = matches!(group.rows[i - 1].binding, d::Binding::Preference { key: above } if above == key);
                        }
                    }
                    if let Some((id, why)) = &self.key_refusal
                        && *id == row.id
                    {
                        line.description.clone_from(why);
                    }
                    if row.id == SettingsRowId::SettingsFile
                        && let Some((file, failed)) = &self.opened
                    {
                        let note = file.note.as_ref().unwrap_or(&line.description);
                        line.description = format!("{note}\n{}", file.path);
                        if *failed {
                            line.description =
                                format!("{}\n{}", words("settings-file-launch-failed"), line.description);
                        }
                    }
                    rows.push(line);
                    if row.id == SettingsRowId::SearchLibrary && matches!(d::Platform::HERE, d::Platform::Windows) {
                        rows.push(native(SettingsSlot::Palette));
                    }
                }
                if group.id == "picker-size" {
                    rows.insert(0, native(SettingsSlot::Sample));
                }
                if !rows.is_empty() {
                    screen.body.push(SettingsSection {
                        symbol: mac.then(|| symbol(group.id)).flatten().map(str::to_owned),
                        caption: if mac && open == SettingsPageId::Shortcuts && index == 0 {
                            group.rows.first().map(|r| words(r.help_line))
                        } else {
                            None
                        },
                        title: group.title.map(words),
                        footer: group.footer.map(words),
                        collapsed: group.collapsed,
                        rows,
                    });
                }
                screen.body.extend(own);
            }
        }
        self.controls = view.controls;
        Ok(screen)
    }
}

#[derive(Default)]
struct View {
    controls: HashMap<String, Answer>,
}

fn symbol(group: &str) -> Option<&'static str> {
    Some(match group {
        "startup" => "power",
        "appearance" => "circle.lefthalf.filled",
        "updates" => "arrow.down.circle",
        "privacy" => "hand.raised",
        "source" | "library" => "books.vertical",
        "online" => "network",
        "delivery" => "doc.on.clipboard",
        "formats" => "textformat",
        "behaviour" => "cursorarrow.click",
        "citing" => "quote.opening",
        "navigation" => "arrow.up.arrow.down",
        "view" => "macwindow",
        "help" => "questionmark.circle",
        "licences" => "doc.text",
        "links" => "link",
        _ => return None,
    })
}

fn native(slot: SettingsSlot) -> SettingsLine {
    SettingsLine {
        id: format!("native/{slot:?}"),
        parts: vec![Part::Native { slot }],
        ..Default::default()
    }
}

impl View {
    fn button(&mut self, id: String, label: String, main: bool, action: Effect) -> Part {
        self.controls.insert(id.clone(), Answer::Press(action));
        Part::Button { id, label, main }
    }
    fn toggle(&mut self, id: String, on: bool, action: Option<Effect>) -> Part {
        let enabled = action.is_some();
        if let Some(action) = action {
            self.controls.insert(id.clone(), Answer::Set(on, action));
        }
        Part::Switch { id, on, enabled }
    }
    fn choice(&mut self, id: String, selected: String, options: Vec<SettingsDetailChoice>, segmented: bool) -> Part {
        let choices = options
            .iter()
            .map(|o| SettingsCatalogueOption {
                id: o.id.clone(),
                label: o.label.clone(),
            })
            .collect();
        self.controls.insert(id.clone(), Answer::Choose(options));
        Part::Choice {
            id,
            selected,
            options: choices,
            segmented,
        }
    }
    fn details(
        &mut self,
        scope: &str,
        page: detail::SettingsDetailResult,
        target: &SettingsDetailTarget,
    ) -> Vec<SettingsSection> {
        use SettingsDetailTarget::*;
        let choices = matches!(
            target,
            DefaultFormat {}
                | DefaultKeyFormat {}
                | CitationLocale {}
                | AppFormat { .. }
                | ProjectFormat { .. }
                | ZoteroProfile {}
        );
        let mut groups = Vec::new();
        for (index, group) in page.groups.into_iter().enumerate() {
            let mut rows = vec![];
            if index == 0 && page.brand_mark {
                let mut brand = native(SettingsSlot::Brand);
                brand.label = words("about-fact-label");
                brand.facts = [
                    "about-fact-thoth",
                    "about-fact-scarlet",
                    "about-fact-bill",
                    "about-fact-flight",
                ]
                .map(words)
                .into();
                rows.push(brand);
            }
            for row in group.rows {
                let link = matches!(
                    row.controls.first(),
                    Some(SettingsDetailControl::Button {
                        action: Effect::Navigate { .. } | Effect::Page { .. } | Effect::OpenLink { .. },
                        ..
                    })
                );
                let selected = (choices && matches!(row.controls.as_slice(), [SettingsDetailControl::Button { .. }]))
                    .then_some(row.value.is_some());
                let mut parts = vec![];
                for (i, control) in row.controls.into_iter().enumerate() {
                    let id = format!("{scope}/{index}/{}/{i}", row.id);
                    use SettingsDetailControl::*;
                    parts.push(match control {
                        Button { label, action, main } => self.button(id, label, main, action),
                        Toggle { on, action } => self.toggle(id, on, action),
                        Choice { selected, options } => self.choice(id, selected, options, false),
                        Text {
                            value,
                            placeholder,
                            label,
                            typed,
                            entry,
                            return_to_parent,
                        } => {
                            self.controls.insert(id.clone(), Answer::Field(entry, return_to_parent));
                            Part::Field {
                                id,
                                value,
                                placeholder,
                                typed,
                                submit: Some(label),
                            }
                        }
                    });
                }
                rows.push(SettingsLine {
                    id: format!("{scope}/{index}/{}", row.id),
                    help: row.help.clone(),
                    selected,
                    link: link || selected.is_some(),
                    label: row.label,
                    description: [row.help, row.value]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join("\n"),
                    timestamp: row.timestamp,
                    key: row.settings_key,
                    parts,
                    ..Default::default()
                });
            }
            groups.push(SettingsSection {
                symbol: None,
                caption: None,
                title: group.title,
                footer: None,
                collapsed: false,
                rows,
            });
        }
        groups
    }

    fn update(&mut self, row: &d::Row, saved: &UpdatesResult) -> Result<SettingsLine, EngineError> {
        use UpdatesRequest::*;
        use d::StatusEffect;
        let command = |request| {
            let waiting = match request {
                Some(Install {}) => saved.version.as_ref().map(|version| {
                    crate::catalogue::say(None, d::update_state("downloading").text, &[("value", version)])
                }),
                Some(Check { .. } | SetChannel { .. }) => Some(words(d::update_state("checking").text)),
                _ => None,
            };
            Effect::Command {
                row: row.id,
                update: Some(SettingsUpdate { request, waiting }),
            }
        };
        let id = format!("{:?}", row.id);
        let mut line = SettingsLine {
            id: id.clone(),
            origin: Some(row.id),
            label: words(row.label),
            description: words(row.help_line),
            help: Some(words(row.help)),
            key: row.settings_key.as_deref().map(str::to_owned),
            ..Default::default()
        };
        match &row.control {
            d::Control::Status { .. } if saved.available || saved.managed_by.is_some() => {
                line.description.clone_from(&saved.text);
                line.timestamp = saved.checked_at;
                if let Some(url) = &saved.notes {
                    line.parts.push(self.button(
                        format!("{id}/notes"),
                        words("settings-updates-whats-new"),
                        false,
                        Effect::OpenLink { url: url.clone() },
                    ));
                }
                if saved.available
                    && let Some(action) = &d::update_state(saved.state.id()).action
                {
                    let request = match action.id {
                        StatusEffect::InstallUpdate => Some(Install {}),
                        StatusEffect::RestartToUpdate => None,
                        StatusEffect::CheckForUpdates => Some(Check { now: true }),
                        _ => return Err(bad()),
                    };
                    line.parts.push(self.button(
                        id,
                        words(action.label),
                        action.id != StatusEffect::CheckForUpdates,
                        command(request),
                    ));
                }
            }
            d::Control::Toggle { .. } => {
                line.parts
                    .push(self.toggle(id, saved.checks, Some(command(Some(SetChecks { on: !saved.checks })))))
            }
            d::Control::Choice { options, style, .. } => {
                let mut selected = String::new();
                let mut choices = Vec::new();
                for option in *options {
                    let channel = match option.id {
                        "stable" => UpdateChannel::Stable,
                        "nightly" => UpdateChannel::Nightly,
                        _ => return Err(bad()),
                    };
                    if channel == saved.channel {
                        selected = option.id.into();
                    }
                    choices.push(SettingsDetailChoice {
                        id: option.id.into(),
                        label: words(option.label),
                        action: command(Some(SetChannel { channel })),
                    });
                }
                line.parts
                    .push(self.choice(id, selected, choices, matches!(style, d::ChoiceStyle::Segmented)));
            }
            _ => return Err(bad()),
        }
        Ok(line)
    }

    fn row(&mut self, row: &d::Row, saved: &SettingsResult) -> Result<SettingsLine, EngineError> {
        use d::{Binding as B, Control as C};
        let id = format!("{:?}", row.id);
        let enabled = match row.enabled_when {
            Some(d::Condition::On { key }) => saved.preferences.value(key) == PreferenceValue::Switch(true),
            None => true,
        };
        let state = saved.row_state(row.id).unwrap_or_default();
        let mac = matches!(d::Platform::HERE, d::Platform::MacOS);
        let mut description = if row.help_line == row.label || (mac && (row.quiet || matches!(row.binding, B::Command)))
        {
            String::new()
        } else {
            words(row.help_line)
        };
        if row.id == SettingsRowId::SettingsFile
            && let Some(note) = &saved.file.note
        {
            description.clone_from(note);
        }
        let mut parts = vec![];
        let mut link = false;
        let mut trailing = String::new();
        let mut shortcut = None;
        let slot = |slot| Part::Native { slot };
        let part = match (&row.control, &row.binding) {
            (C::Toggle { .. }, B::Preference { key }) => {
                let PreferenceValue::Switch(on) = saved.preferences.value(*key) else {
                    return Err(bad());
                };
                self.toggle(
                    id,
                    on,
                    enabled.then(|| {
                        change(Change::Set {
                            key: *key,
                            value: PreferenceValue::Switch(!on),
                        })
                    }),
                )
            }
            (C::Choice { options, style, .. }, B::Preference { key }) => {
                let PreferenceValue::Choice(selected) = saved.preferences.value(*key) else {
                    return Err(bad());
                };
                let options = options
                    .iter()
                    .map(|o| SettingsDetailChoice {
                        id: o.id.into(),
                        label: words(o.label),
                        action: change(Change::Set {
                            key: *key,
                            value: PreferenceValue::Choice(o.id.into()),
                        }),
                    })
                    .collect();
                self.choice(id, selected, options, matches!(style, d::ChoiceStyle::Segmented))
            }
            (C::Detail { button, target, .. }, _) => {
                link = button.is_none() || (mac && matches!(row.control, C::Detail { direct: false, .. }));
                trailing = state.into();
                self.button(
                    id,
                    words(button.unwrap_or(row.label)),
                    false,
                    Effect::Navigate { target: target.clone() },
                )
            }
            (
                C::Text {
                    entry,
                    typed,
                    placeholder,
                },
                _,
            ) => {
                if enabled {
                    self.controls.insert(id.clone(), Answer::Field(entry.clone(), false));
                }
                Part::Field {
                    id,
                    value: state.into(),
                    placeholder: placeholder.map(words).unwrap_or_default(),
                    typed: *typed,
                    submit: None,
                }
            }
            (C::EditorEndpoint, _) => {
                let endpoint = &saved.editor_endpoint;
                if let Some(text) = &endpoint.address {
                    description = format!(
                        "{description}\n{}\n{text}\n{}",
                        words("citations-editor-address"),
                        words("citations-editor-address-description")
                    );
                    parts.push(self.button(
                        format!("{id}/copy"),
                        words("citations-editor-copy"),
                        false,
                        Effect::Copy { text: text.clone() },
                    ));
                } else if let Some(note) = &endpoint.note {
                    description.push_str(&format!("\n{note}"));
                }
                self.toggle(
                    id,
                    endpoint.on,
                    Some(change(Change::SetEditorEndpoint { on: !endpoint.on })),
                )
            }
            (
                C::Action { button },
                B::Action {
                    key: d::Action::CopyDiagnostics,
                },
            ) => self.button(id, words(button), false, Effect::CopyDiagnostics {}),
            (C::Shortcut { .. }, B::Command) if cfg!(target_os = "linux") => {
                if let Some(key) = saved.keys.iter().find(|key| key.row == Some(row.id)) {
                    shortcut = key.keys.first().cloned();
                    if key.custom {
                        parts.push(self.button(
                            format!("{id}/reset"),
                            words("shortcuts-use-default"),
                            false,
                            change(Change::SetKey {
                                row: row.id,
                                binding: None,
                            }),
                        ));
                    }
                }
                self.controls.insert(id, Answer::Record);
                slot(SettingsSlot::Shortcut)
            }
            (C::Shortcut { .. }, _) => slot(SettingsSlot::Shortcut),
            (C::Library { .. }, _) => slot(SettingsSlot::Library),
            (C::Integration { .. }, _) => slot(SettingsSlot::Integration),
            (C::Action { button }, _) => self.button(
                id,
                words(button),
                false,
                Effect::Command {
                    row: row.id,
                    update: None,
                },
            ),
            (
                _,
                B::Native {
                    key: d::Native::LoginItem,
                },
            ) => slot(SettingsSlot::Login),
            (_, B::Native { .. }) => slot(SettingsSlot::System),
            _ => return Err(bad()),
        };
        parts.push(part);
        if matches!(
            row.binding,
            B::Action {
                key: d::Action::OpenSettingsFile
            }
        ) && let Some(note) = &saved.file.note
        {
            description.clone_from(note);
        }
        let reset =
            (mac && saved.changed_rows.contains(&row.id) && matches!(row.control, C::Choice { .. } | C::Toggle { .. }))
                .then(|| {
                    self.button(
                        format!("reset/{:?}", row.id),
                        words("settings-reset-row"),
                        false,
                        change(Change::ResetRow { row: row.id }),
                    )
                });
        Ok(SettingsLine {
            id: format!("{:?}", row.id),
            reset,
            destructive: matches!(
                row.binding,
                B::Action {
                    key: d::Action::ResetSettings | d::Action::RemoveIbis
                }
            ),
            origin: Some(row.id),
            label: words(row.label),
            description,
            help: Some(words(row.help)),
            key: row.settings_key.as_ref().map(ToString::to_string),
            parts,
            disabled: !enabled,
            link,
            trailing,
            shortcut,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Owner, backup, native};

    #[test]
    fn settings_search_reuses_only_the_current_languages_words() {
        let window = Window::default();
        for language in Language::ALL.into_iter().chain([Language::English]) {
            let _language = crate::catalogue::speak(language);
            let declaration = search_declaration(language).unwrap();
            let fresh = d::compile(d::Platform::HERE, language).unwrap();
            let query = &fresh.words["settings-row-year"];
            let results = window.search(query, || unreachable!()).unwrap();
            assert!(!results.hits.is_empty());
            assert_eq!(results.hits, fresh.search(query));
            assert!(std::ptr::eq(declaration, search_declaration(language).unwrap()));
        }
    }

    #[test]
    fn lab_address_is_an_editable_field_even_offline() {
        let dir = tempfile::tempdir().unwrap();
        let owner = Owner::open(dir.path().join("settings.json"));
        let mut window = Window::default();
        let mut turn = |input| {
            let saved = native::read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
            window
                .act(input, &saved, |_| {
                    Ok(detail::SettingsDetailResult::new("settings-libraries", vec![]))
                })
                .unwrap()
        };
        let page = turn(SettingsAct::Show {
            page: SettingsPageId::Libraries,
            detail: None,
        });
        let field = page
            .body
            .iter()
            .flat_map(|g| &g.rows)
            .find(|r| r.key.as_deref() == Some("lab_catalogue"))
            .unwrap();
        let [
            Part::Field {
                id,
                typed: SettingsTextKind::Address,
                ..
            },
        ] = field.parts.as_slice()
        else {
            panic!()
        };
        let address = "https://catalogue.example.org/sru";
        let next = turn(SettingsAct::Enter {
            id: id.clone(),
            text: address.into(),
        });
        let Some(Effect::Change { request, .. }) = next.effect else {
            panic!()
        };
        native::change_settings(request, &owner, None, |_, _| unreachable!()).unwrap();
        let lab = native::get_key(&owner, "lab_catalogue").unwrap();
        assert_eq!(lab["address"], address);
        assert_eq!(lab["standard"], "sru");
    }

    #[test]
    fn switch_through_screen_cli_reset_and_backup() {
        let dir = tempfile::tempdir().unwrap();
        let owner = Owner::open(dir.path().join("settings.json"));
        let read = || native::read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        let change = |request| native::change_settings(request, &owner, None, |_, _| unreachable!()).unwrap();
        let key = "learn_search";
        let page = SettingsPageId::General;
        let mut window = Window::default();
        let mut turn = |input| {
            window.act(input, &read(), |_| {
                Ok(detail::SettingsDetailResult::new("settings-general", vec![]))
            })
        };
        let screen = turn(SettingsAct::Show { page, detail: None }).unwrap();
        let row = screen
            .body
            .iter()
            .flat_map(|g| &g.rows)
            .find(|r| r.key.as_deref() == Some(key))
            .unwrap();
        assert!(!row.label.trim().is_empty());
        let [Part::Switch { id, on, enabled: true }] = row.parts.as_slice() else {
            panic!()
        };
        let original = *on;
        assert_eq!(native::get_key(&owner, key).unwrap(), original);
        let next = turn(SettingsAct::Set {
            id: id.clone(),
            on: !original,
        })
        .unwrap();
        let Some(Effect::Change { request, .. }) = next.effect else {
            panic!()
        };
        change(request);
        let after = turn(SettingsAct::Finished {
            chosen: None,
            screen: next.number,
            success: true,
        })
        .unwrap();
        assert!(!after.working);
        assert_eq!(native::get_key(&owner, key).unwrap(), !original);
        let text = backup::export(owner.read().cites().unwrap(), "0").unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text).unwrap()["settings"][key],
            !original
        );
        change(Change::ResetRow {
            row: row.origin.unwrap(),
        });
        assert_eq!(native::get_key(&owner, key).unwrap(), original);
        native::set_key(&owner, key, serde_json::json!(!original)).unwrap();
        change(Change::ResetPage { page });
        assert_eq!(native::get_key(&owner, key).unwrap(), original);
        assert!(native::set_key(&owner, key, serde_json::json!("invalid")).is_err());
    }

    #[test]
    fn a_file_answer_belongs_to_one_preflight_chooser() {
        let mut window = Window {
            pending: Some(Pending::Inspect),
            path: vec![SettingsDetailTarget::ImportPreflight { file: None }],
            ..Default::default()
        };
        let finish = |success, chosen| SettingsAct::Finished {
            screen: 0,
            success,
            chosen,
        };
        let file = Some("Invented.bib".to_owned());
        assert!(window.step(finish(false, file.clone())).is_err());
        window.step(finish(false, None)).unwrap();
        assert_eq!(window.path, [SettingsDetailTarget::ImportPreflight { file: None }]);
        assert!(window.step(finish(true, file.clone())).is_err());
        window.pending = Some(Pending::Inspect);
        window.step(finish(true, file.clone())).unwrap();
        assert_eq!(window.path, [SettingsDetailTarget::ImportPreflight { file }]);
    }

    #[test]
    fn access_waits_for_a_connected_ai_app() {
        let dir = tempfile::tempdir().unwrap();
        let owner = Owner::open(dir.path().join("settings.json"));
        let saved = native::read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        let shown = |id: &str| {
            let show = SettingsAct::Show {
                page: SettingsPageId::Ai,
                detail: None,
            };
            let grants = || {
                let rows = vec![detail::SettingsDetailRow::new(id, "Example")];
                Ok(detail::SettingsDetailResult::new("settings-ai-apps", rows))
            };
            let mut window = Window::default();
            let screen = window.act(show, &saved, |_| grants()).unwrap();
            let mut lines = screen.body.iter().flat_map(|section| &section.rows);
            let shown = lines.any(|line| line.origin == Some(SettingsRowId::AiPermission));
            let rows = d::platform_pages(d::Platform::HERE)
                .into_iter()
                .flat_map(|p| p.groups)
                .flat_map(|g| g.rows);
            let label = rows
                .into_iter()
                .find(|row| row.id == SettingsRowId::AiPermission)
                .unwrap()
                .label;
            let found = window
                .search(&words(label), || Ok(grants()?.has_grants()))
                .unwrap()
                .hits;
            assert_eq!(found.iter().any(|hit| hit.row == SettingsRowId::AiPermission), shown);
            shown
        };
        assert!(!shown("empty"));
        assert!(shown("claude"));
    }

    #[test]
    fn a_refused_key_is_forgotten_with_the_page() {
        let dir = tempfile::tempdir().unwrap();
        let owner = Owner::open(dir.path().join("settings.json"));
        let saved = native::read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        let mut window = Window::default();
        let mut told = |input| {
            window
                .key_refusal
                .get_or_insert((SettingsRowId::OnlineActions, "Taken".into()));
            let screen = window
                .act(input, &saved, |_| {
                    Ok(detail::SettingsDetailResult::new("settings-general", vec![]))
                })
                .unwrap();
            let mut lines = screen.body.iter().flat_map(|section| &section.rows);
            lines.any(|line| line.description == "Taken")
        };
        let page = d::platform_pages(d::Platform::HERE)
            .into_iter()
            .find(|page| {
                page.groups
                    .iter()
                    .flat_map(|g| &g.rows)
                    .any(|row| row.id == SettingsRowId::OnlineActions)
            })
            .unwrap()
            .id;
        assert!(!told(SettingsAct::Show { page, detail: None }));
        assert!(told(SettingsAct::Refresh {}));
        assert!(!told(SettingsAct::Show { page, detail: None }));
    }

    #[test]
    fn page_order_and_press_authority() {
        let dir = tempfile::tempdir().unwrap();
        let owner = Owner::open(dir.path().join("settings.json"));
        let saved = native::read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        let mut window = Window::default();
        let failed = window.act(
            SettingsAct::Show {
                page: SettingsPageId::Libraries,
                detail: Some(SettingsDetailTarget::ZoteroWeb {}),
            },
            &saved,
            |_| Err(bad()),
        );
        assert!(failed.is_err());
        assert!(window.page.is_none() && window.path.is_empty());
        let mut turn = |input| {
            window.act(input, &saved, |_| {
                Ok(detail::SettingsDetailResult::new(
                    "settings-general",
                    vec![detail::SettingsDetailRow::new("example", "Example")],
                ))
            })
        };
        let target = SettingsDetailTarget::ZoteroWeb {};
        let detail = turn(SettingsAct::Show {
            page: SettingsPageId::Libraries,
            detail: Some(target.clone()),
        })
        .unwrap();
        assert_eq!(detail.detail, Some(target));
        for page in d::platform_pages(d::Platform::HERE) {
            let screen = turn(SettingsAct::Show {
                page: page.id,
                detail: None,
            })
            .unwrap();
            let rows = screen
                .body
                .iter()
                .flat_map(|group| &group.rows)
                .filter(|row| row.origin.is_some())
                .collect::<Vec<_>>();
            assert!(rows.iter().all(|r| !r.label.is_empty()));
            assert!(
                rows.iter()
                    .filter_map(|r| r.origin)
                    .eq(page.groups.iter().flat_map(|g| &g.rows).map(|r| r.id)),
                "{:?}",
                page.id
            );
            if cfg!(target_os = "linux") && page.id == SettingsPageId::Shortcuts {
                let row = page
                    .groups
                    .iter()
                    .flat_map(|g| &g.rows)
                    .find(|r| matches!(r.binding, d::Binding::Command))
                    .unwrap()
                    .id;
                let record = |screen| SettingsAct::Record {
                    screen,
                    row,
                    binding: "Ctrl+F8".into(),
                };
                let fresh = turn(SettingsAct::Refresh {}).unwrap();
                assert!(turn(record(screen.number)).is_err());
                let working = turn(record(fresh.number)).unwrap();
                let Some(Effect::Change {
                    request: Change::SetKey { row: recorded, .. },
                    ..
                }) = working.effect
                else {
                    panic!("recording must change the displayed shortcut");
                };
                assert_eq!(recorded, row);
                assert!(turn(record(fresh.number)).is_err());
                turn(SettingsAct::Finished {
                    chosen: None,
                    screen: working.number,
                    success: false,
                })
                .unwrap();
            }
            if let Some(Part::Button { id, .. }) = rows
                .iter()
                .flat_map(|r| &r.parts)
                .find(|p| matches!(p, Part::Button { .. }))
            {
                turn(SettingsAct::Refresh {}).unwrap();
                assert!(
                    turn(SettingsAct::Press {
                        screen: screen.number,
                        id: id.clone()
                    })
                    .is_err()
                );
            }
        }
    }
}
