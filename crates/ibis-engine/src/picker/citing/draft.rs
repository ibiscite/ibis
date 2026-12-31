//! The references on the shelf, and edits to them.
use super::view::Cite;
use crate::picker::draft::{KeptItem, PickerDraft};
use crate::service::verification::ConfirmedWork;
use ibis_core::contract::picker::{PickerDetails, PickerRow};

#[derive(Default)]
pub(in crate::picker) struct Draft {
    pub items: Vec<Item>,
    /// Cited in this order, whatever the style would do.
    pub keep_order: bool,
    /// A format for this citation only.
    pub style: Option<String>,
    last_occurrence: u64,
}

#[derive(Clone)]
pub(in crate::picker) struct Item {
    /// Its name in this session. The same paper can stand here twice.
    pub occurrence: u64,
    pub kept: KeptItem,
    /// The row it was added from. A citation from an earlier start has none until its papers are read.
    pub row: Option<PickerRow>,
}

/// One step of undo. It names what it changes, so everything else stays as it is by then.
pub(in crate::picker) enum Edit {
    /// Each at its place, in order.
    Insert(Vec<(usize, Item)>),
    Take(Vec<u64>),
    Replace(Vec<u64>, Box<Edit>),
    // A format or ordering choice made after a delivery began belongs to
    // the next citation, even if its receipt has not arrived yet.
    Order {
        after: u64,
        order: Vec<u64>,
        keep: bool,
    },
    Page {
        id: u64,
        locator: Option<ibis_core::contract::Locator>,
        proposed: bool,
    },
    /// Change the references and their one-time options together. Before the
    /// first Add there can be options to reset without a reference to remove.
    Recall(Option<Box<Edit>>, bool, Option<String>),
    Style {
        after: u64,
        style: Option<String>,
    },
}

impl Edit {
    pub(super) fn restores(&self, stale: &impl Fn(&KeptItem) -> bool) -> bool {
        match self {
            Self::Insert(items) => items.iter().any(|(_, i)| stale(&i.kept)),
            Self::Recall(Some(edit), ..) | Self::Replace(_, edit) => edit.restores(stale),
            _ => false,
        }
    }

    /// These references are in a document now: no step brings them back. False when
    /// nothing is left to do.
    pub fn forget(&mut self, gone: &[u64], delivered: u64) -> bool {
        match self {
            Self::Recall(edit, ..) => edit.as_mut().is_some_and(|edit| edit.forget(gone, delivered)),
            Self::Insert(items) => {
                items.retain(|(_, item)| !gone.contains(&item.occurrence));
                !items.is_empty()
            }
            Self::Take(names) => {
                names.retain(|name| !gone.contains(name));
                !names.is_empty()
            }
            Self::Replace(names, _) => !names.iter().any(|id| gone.contains(id)),
            Self::Page { id, .. } => !gone.contains(id),
            Self::Order { order, after, .. } => {
                order.retain(|id| !gone.contains(id));
                *after >= delivered && !order.is_empty()
            }
            Self::Style { after, .. } => *after >= delivered,
        }
    }
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn upcoming(&self) -> u64 {
        self.last_occurrence + 1
    }

    pub fn new_item(&mut self, row: PickerRow, details: &PickerDetails) -> Item {
        Item {
            occurrence: self.next_occurrence(),
            kept: KeptItem::new(&row, details, false),
            row: Some(row),
        }
    }

    pub fn next_occurrence(&mut self) -> u64 {
        self.last_occurrence = self.upcoming();
        self.last_occurrence
    }

    pub fn order(&self) -> Vec<u64> {
        self.items.iter().map(|item| item.occurrence).collect()
    }

    /// Make the edit and give the one that takes it back. None when it changes nothing.
    pub fn apply(&mut self, edit: Edit) -> Option<Edit> {
        Some(match edit {
            Edit::Recall(edit, keep, style) => {
                let inverse = match edit {
                    Some(edit) => Some(Box::new(self.apply(*edit)?)),
                    None if self.keep_order == keep && self.style == style => return None,
                    None => None,
                };
                Edit::Recall(
                    inverse,
                    std::mem::replace(&mut self.keep_order, keep),
                    std::mem::replace(&mut self.style, style),
                )
            }
            Edit::Replace(names, insert) => {
                let before = self.apply(Edit::Take(names))?;
                let Some(Edit::Take(added)) = self.apply(*insert) else {
                    self.apply(before);
                    return None;
                };
                Edit::Replace(added, Box::new(before))
            }
            Edit::Insert(items) => {
                let names = items.iter().map(|(_, item)| item.occurrence).collect::<Vec<_>>();
                for (at, item) in items {
                    // Several added at one place keep their order.
                    let mut at = at.min(self.items.len());
                    while self
                        .items
                        .get(at)
                        .is_some_and(|there| there.occurrence < item.occurrence && names.contains(&there.occurrence))
                    {
                        at += 1;
                    }
                    self.items.insert(at, item);
                }
                (!names.is_empty()).then_some(Edit::Take(names))?
            }
            Edit::Take(names) => {
                let mut taken = Vec::new();
                let items = std::mem::take(&mut self.items);
                for (at, item) in items.into_iter().enumerate() {
                    if names.contains(&item.occurrence) {
                        taken.push((at, item));
                    } else {
                        self.items.push(item);
                    }
                }
                (!taken.is_empty()).then_some(Edit::Insert(taken))?
            }
            Edit::Order { order, keep, after } => {
                let before = Edit::Order {
                    after,
                    order: self.order(),
                    keep: self.keep_order,
                };
                let place = |item: &Item| order.iter().position(|name| *name == item.occurrence);
                self.items.sort_by_key(|item| place(item).unwrap_or(usize::MAX));
                let same = matches!(&before, Edit::Order { order, .. } if *order == self.order());
                if same && self.keep_order == keep {
                    return None;
                }
                self.keep_order = keep;
                before
            }
            Edit::Page { id, locator, proposed } => {
                let kept = &mut self.item(id)?.kept;
                if kept.details.locator == locator {
                    return None;
                }
                Edit::Page {
                    id,
                    locator: std::mem::replace(&mut kept.details.locator, locator),
                    proposed: std::mem::replace(&mut kept.page_proposed, proposed),
                }
            }
            Edit::Style { style, after } => {
                if self.style == style {
                    return None;
                }
                Edit::Style {
                    after,
                    style: std::mem::replace(&mut self.style, style),
                }
            }
        })
    }

    fn item(&mut self, occurrence: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|item| item.occurrence == occurrence)
    }

    pub fn set_details(&mut self, occurrence: u64, details: PickerDetails) -> bool {
        let details = crate::picker::details::tidy(details);
        self.item(occurrence).is_some_and(|item| {
            let changed = item.kept.details != details;
            item.kept.page_proposed &= item.kept.details.locator == details.locator;
            item.kept.details = details;
            changed
        })
    }

    /// What was typed for a reference that is here already.
    pub fn set_typed(&mut self, occurrence: u64, cite: &Cite) -> bool {
        self.item(occurrence).is_some_and(|item| {
            let changed = item.kept.details != cite.details;
            item.kept.details = cite.details.clone();
            item.kept.page_proposed = cite.page_proposed;
            changed
        })
    }

    /// The person means the record that stands at this reference's address now.
    pub fn accept(&mut self, occurrence: u64, row: &PickerRow) -> bool {
        self.item(occurrence).is_some_and(|item| {
            item.kept.item = row.id.clone();
            item.kept.work = ConfirmedWork::shown(row);
            item.kept.origin = Default::default();
            item.row = Some(row.clone());
            true
        })
    }

    fn recalled(&mut self, kept: KeptItem) -> Item {
        Item {
            occurrence: self.next_occurrence(),
            kept,
            row: None,
        }
    }

    pub(super) fn insert(&mut self, items: impl IntoIterator<Item = KeptItem>) -> Edit {
        Edit::Insert(items.into_iter().map(|kept| (0, self.recalled(kept))).collect())
    }

    pub fn restore(&mut self, kept: PickerDraft) {
        self.keep_order = kept.keep_order;
        self.style = kept.held;
        for kept in kept.items {
            let item = self.recalled(kept);
            self.items.push(item);
        }
    }

    pub fn kept(&self) -> PickerDraft {
        PickerDraft {
            items: self.items.iter().map(|item| item.kept.clone()).collect(),
            keep_order: self.keep_order,
            held: self.style.clone(),
            waiting: None,
        }
    }
}
