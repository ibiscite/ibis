//! Keyboard help for this screen, after menus and questions have hidden other actions.
use super::{Press, Session, commands, view::Screen, wire::Binding};
use ibis_core::contract::{
    picker::{KeyModifier, PickerActionId, PickerKeyChord},
    picking::{PickerPanel, PickerScene, PickerShortcut, PickerShortcutGroup},
};
use ibis_core::destination::finds_in_app;

impl Session {
    pub(super) fn return_may_open(&self) -> bool {
        self.controls.return_opens_in_zotero && self.known.front.app.as_ref().is_some_and(finds_in_app)
    }

    /// Over Zotero a person may want Return to open the marked paper. The two
    /// buttons then trade keys. Papers already gathered are always cited, and so
    /// is one with nothing to open.
    pub(super) fn open_on_return(&self, screen: &Screen, scene: &mut PickerScene, bindings: &[Binding]) {
        if !self.return_may_open()
            || scene.panel.is_some()
            || screen.searching
            || !self.person.draft.is_empty()
            || !self.links(&screen.shown).is_some_and(|links| links.opens)
            || scene.main.as_deref() != Some("cite")
        {
            return;
        }
        let open = commands::command(PickerActionId::OpenReference).button_id();
        let at = |id: &str| scene.buttons.iter().position(|b| b.id == id && b.off.is_none());
        let (Some(cite), Some(opens)) = (at("cite"), at(&open)) else {
            return;
        };
        if !bindings.iter().any(|b| b.0 == open && matches!(b.2, Press::Open(..))) {
            return;
        }
        let keys = std::mem::take(&mut scene.buttons[cite].keys);
        scene.buttons[cite].keys = std::mem::replace(&mut scene.buttons[opens].keys, keys);
        scene.main = Some(open);
        scene.footer.push("cite".into());
    }

    pub(super) fn shortcuts(&self, scene: &mut PickerScene, bindings: &[Binding], pastes: bool) {
        let say = |id: &str| crate::catalogue::say(self.language, id, &[]);
        let mut navigation = vec![];
        let mut delivery = vec![];
        let mut actions = vec![];
        let mut seen = std::collections::BTreeSet::new();
        let mut fixed = |id: &str, names: &[&str], modifiers: &[KeyModifier]| {
            let keys = names
                .iter()
                .map(|name| PickerKeyChord {
                    key: (*name).into(),
                    modifiers: modifiers.to_vec(),
                })
                .collect::<Vec<_>>();
            seen.extend(keys.iter().cloned());
            navigation.push(PickerShortcut { label: say(id), keys });
        };
        let menu = matches!(scene.panel, Some(PickerPanel::Menu { .. }));
        if menu || scene.panel.is_none() {
            fixed("picker-key-move", &["Up", "Down"], &[]);
        }
        if menu {
            if scene.main.is_some() {
                fixed("picker-key-run-action", &["Return"], &[]);
            }
        } else {
            fixed("picker-key-next-control", &["Tab"], &[]);
            if !scene.buttons.iter().any(|b| {
                b.off.is_none()
                    && b.keys
                        .iter()
                        .any(|k| k.key == "Tab" && k.modifiers == [KeyModifier::Shift])
            }) {
                fixed("picker-key-previous-control", &["Tab"], &[KeyModifier::Shift]);
            }
            if scene.panel.is_none() && !self.person.draft.is_empty() {
                if self.person.field.is_empty() {
                    fixed("picker-key-remove-last", &["Backspace"], &[]);
                }
                fixed("picker-key-move-token", &["Left", "Right"], &[]);
                if self.person.draft.items.len() > 1 {
                    fixed("picker-key-reorder-token", &["Up", "Down"], &[]);
                }
            }
        }
        for button in &scene.buttons {
            if button.off.is_some()
                || button.keys.is_empty()
                || (button.id == "cite" && scene.main.as_deref() != Some("cite"))
            {
                continue;
            }
            let mut keys: Vec<_> = button
                .keys
                .iter()
                .filter(|k| seen.insert((*k).clone()))
                .cloned()
                .collect();
            if keys.is_empty() {
                continue;
            }
            let action = bindings.iter().find(|b| b.0 == button.id).map(|b| &b.2);
            let group = match action {
                Some(Press::Escape | Press::Cancel) => &mut navigation,
                Some(Press::Cite(..) | Press::CiteRow(..) | Press::QuickAdd) => &mut delivery,
                _ => &mut actions,
            };
            if matches!(action, Some(Press::CiteRow(..))) && keys.len() > 1 {
                keys[0].key = format!("{}–{}", keys[0].key, keys[keys.len() - 1].key);
                keys.truncate(1);
            }
            group.push(PickerShortcut {
                label: button.label.clone(),
                keys,
            });
        }
        for (id, items) in [
            ("picker-keys-navigation", navigation),
            ("picker-keys-deliver", delivery),
            ("palette-ibis", actions),
        ] {
            if !items.is_empty() {
                scene.shortcuts.push(PickerShortcutGroup { title: say(id), items });
            }
        }
        if pastes
            && scene.main.as_deref() == Some("cite")
            && let Some(key) = scene
                .buttons
                .iter()
                .find(|b| b.id == "copy" && b.off.is_none())
                .and_then(|b| b.keys.first())
                .map(|key| crate::keys::Binding::from(key).label(crate::SYSTEM))
            && let Some(cite) = scene.buttons.iter_mut().find(|b| b.id == "cite")
        {
            let mut description = cite.description.take().unwrap_or_else(|| cite.label.clone());
            description.push('\n');
            description.push_str(&crate::catalogue::say(
                self.language,
                "picker-copy-instead",
                &[("key", &key)],
            ));
            cite.description = Some(description);
        }
    }
}
