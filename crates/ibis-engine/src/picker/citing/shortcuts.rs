//! Keyboard help for this screen, after menus and questions have hidden other actions.
use super::{Press, Session, wire::Binding};
use ibis_core::contract::{
    picker::{KeyModifier, PickerKeyChord},
    picking::{PickerPanel, PickerScene, PickerShortcut, PickerShortcutGroup},
};
use ibis_core::destination::System;

impl Session {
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
                if crate::SYSTEM == System::Macos {
                    fixed("picker-key-move-token", &["Left", "Right"], &[]);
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
        if crate::SYSTEM == System::Windows
            && pastes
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
