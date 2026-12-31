//! Picker commands, in shortcut order. Rank preserves browsing order, independently
//! of where a shortcut appears in Settings. Buttons have no bindable shortcut.
use super::copies::{Kind, Request};
use super::files::Action;
use super::{Out, Press, Screen, Session, Way};
use PickerActionId::*;
use ibis_core::contract::picking::{PickerCapture, PickerTask};
use ibis_core::contract::settings::{PickerSize, TextSize};

use ibis_core::contract::picker::*;
use ibis_core::contract::settings::SettingsRowId;

use ibis_core::destination::System;

type KeyList = &'static [&'static str];
type Keys = (KeyList, KeyList, KeyList);
const NONE: Keys = (&[], &[], &[]);
const fn all(keys: KeyList) -> Keys {
    (keys, keys, keys)
}
const fn desktop(mac: KeyList, other: KeyList) -> Keys {
    (mac, other, other)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Section {
    Citing,
    Navigation,
    Library,
    Online,
    Word,
    View,
    Help,
}

#[derive(Clone, Copy)]
pub(crate) struct Command {
    pub id: PickerActionId,
    pub label: &'static str,
    pub short: Option<&'static str>,
    pub symbol: &'static str,
    pub group: &'static str,
    pub rank: u8,
    pub words: &'static str,
    pub suggest: bool,
    pub desktop: bool,
    pub existing: Option<&'static str>,
    pub row: Option<&'static str>,
    pub off: Option<&'static str>,
    /// The folder in `abilities` that does the work. Without it the command isn't offered.
    pub needs: Option<&'static str>,
    pub(super) bind: fn(&Context<'_>) -> Option<Press>,
    pub(super) run: fn(&mut Session, &mut Vec<Out>),
    pub shortcut: Option<(Section, u8, SettingsRowId)>,
    pub keys: Keys,
    pub repeat: bool,
    pub web: Option<KeyList>,
    pub web_icon: Option<&'static str>,
}
impl Command {
    pub(crate) fn installed(&self) -> bool {
        self.needs.is_none_or(|id| crate::abilities::find(id).is_some())
    }
    pub(in crate::picker) fn button_id(&self) -> String {
        self.existing
            .map(str::to_owned)
            .unwrap_or_else(|| format!("cmd-{:?}", self.id))
    }
}

const REVEAL_PDF_LABEL: &str = match crate::SYSTEM {
    System::Macos => "picker-row-reveal-pdf",
    System::Windows => "picker-row-reveal-pdf-windows",
    _ => "picker-row-reveal-pdf-linux",
};

const fn symbol(mac: &'static str, windows: &'static str, linux: &'static str) -> &'static str {
    match crate::SYSTEM {
        System::Macos => mac,
        System::Windows => windows,
        _ => linux,
    }
}

macro_rules! commands {
    ($($key:ident $([$row:ident, $section:ident, $order:literal])? => { $($spec:tt)* })* @buttons $($button:ident => { $($extra:tt)* })*) => {
        pub const COMMANDS: [PickerActionId; [$(stringify!($key)),*].len()] = [$($key),*];
        pub(crate) const ALL: &[PickerActionId] = &[$($key,)* $($button),*];
        pub(crate) const fn command(id: PickerActionId) -> &'static Command {
            match id {
                $($key => {
                    const ROW: Command = Command {
                        $(shortcut: Some((Section::$section, $order, SettingsRowId::$row)),)?
                        ..spec!($key, $($spec)*)
                    };
                    &ROW
                },)*
                $($button => {
                    const ROW: Command = spec!($button, $($extra)*);
                    &ROW
                },)*
            }
        }
    };
}

macro_rules! spec {
    ($id:ident, $label:expr, $icon:expr, $group:expr, $rank:expr $(, $field:ident: $value:expr)*) => {
        Command { $($field: $value,)* ..row($id, $label, $icon, $group, $rank) }
    }
}

const fn row(id: PickerActionId, label: &'static str, symbol: &'static str, group: &'static str, rank: u8) -> Command {
    Command {
        id,
        label,
        symbol,
        group,
        rank,

        words: "",
        suggest: false,
        desktop: false,
        existing: None,
        row: None,
        off: None,
        needs: None,
        bind: |_| None,
        run: |_, _| {},
        short: None,
        shortcut: None,
        keys: NONE,
        repeat: false,
        web: None,
        web_icon: None,
    }
}
ibis_core::picker_commands!(commands);

/// Bind once to the work or offer on this drawing. Running the command never
/// consults a later selection.
pub(super) struct Context<'a> {
    pub s: &'a Session,
    pub screen: &'a Screen,
    pub id: PickerActionId,
    pub ready: bool,
    pub row: Option<usize>,
    pub shelf: Option<&'a PickerRow>,
    pub page: Option<std::num::NonZeroU32>,
}

impl Context<'_> {
    fn text_size(&self, target: TextSize) -> Option<Press> {
        let current = self.s.controls.text_size;
        let next = match (current, target) {
            (TextSize::Larger, TextSize::Smaller) | (TextSize::Smaller, TextSize::Larger) => TextSize::Default,
            _ => target,
        };
        (current != next).then_some(Press::ResizeText(current, next))
    }

    fn simple(&self) -> Option<Press> {
        Some(Press::Command(self.id))
    }
    fn library(&self) -> Option<Press> {
        (self.s.desktop() && self.s.correction.is_none()).then_some(Press::Command(self.id))
    }
    fn online(&self) -> Option<Press> {
        if self.screen.searching || !self.s.online {
            return None;
        }
        Some(Press::CheckOnline(
            self.id,
            self.s.online_target(&self.screen.shown, self.id)?,
        ))
    }
    fn word(&self) -> Option<Press> {
        // The document's own style is the one in force, so a restyle first asks for another.
        if self.id == WordRestyle && self.s.restyles() {
            return Some(Press::Formats(String::new()));
        }
        Some(Press::Word(
            self.id,
            self.s.word_format(self.id)?,
            Box::new(self.s.known.front.clone()),
        ))
    }
    pub(super) fn paper(&self) -> Option<&PickerRow> {
        if self.screen.searching {
            return None;
        }
        if let Some(row) = self.shelf {
            return Some(row);
        }
        if let Some(at) = self.row {
            return Some(&self.screen.shown.picks.get(at)?.row);
        }
        let focus = self.s.person.focus.as_ref();
        self.screen
            .citation
            .iter()
            .find(|c| Some(&c.token) == focus)
            .map(|c| &c.row)
            .or_else(|| Some(&self.screen.shown.picks.get(self.screen.shown.marked?)?.row))
            .or_else(|| self.screen.citation.last().map(|c| &c.row))
    }
    fn copy(&self, kind: Kind) -> Option<Press> {
        let paper = self.paper()?;
        if !paper.is_reference() || self.s.correction.is_some() {
            return None;
        }
        let mut cites = self
            .screen
            .citation
            .iter()
            .filter(|c| c.row.id == paper.id && c.row.cite == paper.cite);
        let one = cites.next();
        let duplicate = cites.next().is_some();
        if duplicate && matches!(kind, Kind::Citation | Kind::OpenTime | Kind::CopyTime) {
            return None;
        }
        let details = one.map(|c| c.details.clone()).unwrap_or_default();
        if matches!(kind, Kind::Question) && (self.screen.citation.len() != 1 || one.is_none()) {
            return None;
        }
        if matches!(kind, Kind::OpenTime | Kind::CopyTime)
            && details.locator.as_ref()?.term != ibis_core::contract::LocatorTerm::Timestamp
        {
            return None;
        }
        if let Kind::Export("selection") = kind {
            crate::outputs::template("selection")?;
        }
        Some(Press::One(std::sync::Arc::new(Request {
            kind,
            item: paper.id.clone(),
            cite: paper.cite.clone(),
            details,
            style: self.s.current_style().unwrap_or_default().to_owned(),
            library: self.s.known.library?,
        })))
    }
    fn file(&self, action: Action) -> Option<Press> {
        self.s.file_press(self.paper()?, action)
    }
    fn open(&self, at_page: bool) -> Option<Press> {
        if !at_page
            && self.row.is_none()
            && self.shelf.is_none()
            && self.s.person.focus.is_none()
            && !self.screen.searching
            && let Some(link) = self.s.typed_link()
        {
            return Some(Press::OpenIdentifier(link));
        }
        let row = self.paper()?;
        let page = if at_page {
            Some(self.page.or_else(|| {
                let mut matching = self.screen.citation.iter().filter(|c| c.row.id == row.id);
                let cite = matching
                    .clone()
                    .find(|c| Some(&c.token) == self.s.person.focus.as_ref())
                    .or_else(|| matching.next())?;
                let locator = cite.details.locator.as_ref()?;
                (locator.term == ibis_core::contract::LocatorTerm::Page).then(|| locator.value.parse().ok())?
            })?)
        } else {
            None
        };
        Some(Press::Open(row.id.clone(), row.cite.clone(), page))
    }
    fn reopen(&self, last: bool) -> Option<Press> {
        let shown = &self.screen.shown;
        let draft = if last { &self.s.last } else { &self.s.list };
        draft
            .clone()
            .filter(|_| {
                shown.words.is_empty() && shown.added.is_empty()
                    || last && shown.offer.is_some() && self.s.sent().is_none() && !self.screen.reading.conflict
            })
            .map(Press::Reopen)
    }
}

fn choose_manuscript(s: &mut Session, out: &mut Vec<Out>) {
    if s.can_choose_document && s.person.field.is_empty() {
        out.push(Out::Task(PickerTask::ChooseFile {
            title: crate::catalogue::say(s.language, "picker-choose-manuscript", &[]),
            extensions: crate::home::document::EXTENSIONS
                .iter()
                .filter(|ext| ibis_core::contract::TextKind::of(std::path::Path::new(&format!("x.{ext}"))).is_some())
                .map(|ext| (*ext).to_owned())
                .collect(),
        }));
    }
}

impl Session {
    fn missing_library(&self) -> bool {
        self.source
            .as_ref()
            .is_some_and(|s| s.condition == ibis_core::contract::picker::PickerLibraryCondition::Missing)
    }
    fn source_uri(&self) -> Option<String> {
        let source = self.source.as_ref()?;
        if source.kind == ibis_core::contract::LibraryKind::Zotero {
            return Some("zotero://select/library".into());
        }
        if source.condition != ibis_core::contract::picker::PickerLibraryCondition::Ready {
            return None;
        }
        url::Url::from_file_path(source.file.as_deref()?).ok().map(Into::into)
    }
}

#[test]
fn a_command_goes_with_the_folder_it_needs() {
    let folders = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/abilities");
    for row in ALL.iter().map(|id| command(*id)) {
        let folder = row.needs.map(|id| folders.join(id.replace('-', "_")));
        assert_eq!(
            row.installed(),
            folder.is_none_or(|folder| folder.is_dir()),
            "{:?}",
            row.id
        );
    }
}
