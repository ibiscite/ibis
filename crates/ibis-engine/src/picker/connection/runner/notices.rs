//! A quiet opening has room for one message. Only a drawing the shell
//! actually displayed consumes a tip or a milestone.
use super::*;
use ibis_core::contract::picker::{NoticePrompt as Tip, PickerActionId as Id};

enum Message {
    Login,
    Update(String),
    Report(u64),
    Citation(u32),
    Library(usize),
    Tip(Tip, u32),
}

pub(super) struct Notice {
    message: Message,
    text: String,
    id: u64,
    visible: Option<u64>,
    seen: bool,
}

fn day() -> u32 {
    (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86400) as u32
}

const SHORTCUTS: [(Tip, Id); 3] = [
    (Tip::PageTip, Id::Page),
    (Tip::AddTip, Id::Toggle),
    (Tip::ActionsTip, Id::Actions),
];

fn used(button: &str) -> Option<Tip> {
    use Tip::*;
    let key = button.split_once(':').map_or(button, |(name, _)| name);
    match key {
        "page" => Some(PageTip),
        "add-row" => Some(AddTip),
        "details" => Some(DetailsTip),
        "copy-entry" => Some(BibliographyTip),
        "drag" => Some(DragTip),
        _ => SHORTCUTS
            .into_iter()
            .chain([
                (PeekTip, Id::Peek),
                (VerifyTip, Id::VerifyCitations),
                (BibliographyTip, Id::DeliverBibliography),
                (LookupTip, Id::LookupOnline),
                (DetailsTip, Id::CitationDetails),
            ])
            .find_map(|(tip, id)| {
                let spec = citing::commands::command(id);
                (spec.row == Some(key) || spec.button_id() == key).then_some(tip)
            }),
    }
}

fn hint(tip: Tip) -> &'static str {
    use Tip::*;
    match tip {
        FirstKeysTip if crate::SYSTEM == ibis_core::destination::System::Macos => "picker-first-return",
        FirstKeysTip => "picker-first-enter",
        PageTip => "picker-tip-page",
        AddTip => "picker-tip-add",
        ActionsTip => "picker-tip-actions",
        CommandsTip => "picker-tip-card-commands",
        PeekTip => "picker-tip-card-peek",
        DetailsTip => "picker-tip-card-details",
        LookupTip => "picker-tip-card-lookup",
        DragTip => "picker-tip-card-drag",
        BibliographyTip => "picker-tip-card-bibliography",
        VerifyTip => "picker-tip-card-verify",
        _ => "picker-tip-card-fields",
    }
}

impl Notice {
    pub(super) fn choose(cx: &Connection<'_>, session: &citing::Session, facts: &PickerPresentation) -> Option<Self> {
        let read = cx.owner().view();
        let saved = &read.settings;
        let memory = &saved.device.picker_notices;
        let totals = saved.device.delights.clone().unwrap_or_default();
        let say = |id| crate::catalogue::say(cx.language, id, &[]);
        let (message, text) = if let Some(written) = facts
            .crash_report
            .filter(|&v| v > memory.crash_report_answered.unwrap_or_default())
        {
            (Message::Report(written), say("picker-native-notice-crash"))
        } else if let Some(version) = facts.update_ready.as_ref().filter(|v| {
            !v.is_empty()
                && v.len() <= 64
                && v.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
                && !memory.retired.contains(&format!("update-{v}"))
        }) {
            (
                Message::Update(version.clone()),
                format!("{} ({version})", say("picker-native-notice-restart")),
            )
        } else if facts.offer_login && totals.paste_count >= 3 && !memory.retired.contains("login") {
            (Message::Login, say("picker-native-login-offer"))
        } else if saved.portable.small_surprises()
            && let Some(n) = totals.citation_milestone
        {
            (
                Message::Citation(n),
                crate::catalogue::count_in(cx.language, "delight-citation", n as usize)?,
            )
        } else if saved.portable.small_surprises()
            && let Some(count) = session.references
            && let Some((threshold, id)) = [
                (10_000, "delight-library10000"),
                (1000, "delight-library1000"),
                (100, "delight-library100"),
            ]
            .into_iter()
            .find(|(n, _)| *n > totals.library_milestone && count >= *n)
        {
            (Message::Library(threshold), say(id))
        } else if session.controls.show_tips {
            use Tip::*;
            let today = day();
            let available = |tip| {
                !memory.retired.contains(hint(tip)) && memory.tips_shown.get(hint(tip)).copied().unwrap_or_default() < 3
            };
            let candidate = SHORTCUTS.into_iter().find_map(|(tip, id)| {
                if !available(tip) || !memory.retired.contains(&format!("mouse-{}", hint(tip))) {
                    return None;
                }
                let keys = session.controls.chords(id);
                let key = crate::keys::Binding::from(keys.first()?).to_string();
                Some((tip, crate::catalogue::say(cx.language, hint(tip), &[("key", &key)])))
            });
            let (tip, text) = if let Some(pair) = candidate {
                pair
            } else if memory.welcome_practiced == Some(false) && available(FirstKeysTip) {
                (FirstKeysTip, say(hint(FirstKeysTip)))
            } else {
                if memory.daily_tip.is_some_and(|(d, _)| d == today) || totals.paste_count == 0 {
                    return None;
                }
                let tip = [
                    CommandsTip,
                    PeekTip,
                    DetailsTip,
                    LookupTip,
                    DragTip,
                    BibliographyTip,
                    VerifyTip,
                    FieldTip,
                ]
                .into_iter()
                .find(|&t| {
                    available(t)
                        && (t != LookupTip || session.online)
                        && (t != CommandsTip || session.controls.commands_in_search)
                })?;
                (tip, say(hint(tip)))
            };
            (Message::Tip(tip, today), text)
        } else {
            return None;
        };
        Some(Self {
            message,
            text,
            id: crate::picker::next_offer(),
            visible: None,
            seen: false,
        })
    }

    fn remember(&mut self, owner: &Owner, answered: bool) {
        if !answered && (self.seen || matches!(self.message, Message::Login | Message::Report(_) | Message::Update(_)))
        {
            return;
        }
        self.seen = true;
        let _ = owner.change(|s| {
            let memory = &mut s.device.picker_notices;
            match &self.message {
                Message::Login if answered => {
                    memory.retired.insert("login".into());
                }
                Message::Update(v) if answered => {
                    memory.retired.insert(format!("update-{v}"));
                }
                Message::Report(v) if answered => {
                    memory.crash_report_answered = Some(memory.crash_report_answered.unwrap_or_default().max(*v))
                }
                Message::Citation(n) => {
                    if let Some(d) = s.device.delights.as_mut()
                        && d.citation_milestone == Some(*n)
                    {
                        d.citation_milestone = None;
                    }
                }
                Message::Library(n) => {
                    let d = s.device.delights.get_or_insert_default();
                    d.library_milestone = d.library_milestone.max(*n);
                }
                Message::Tip(t, day) => {
                    if answered {
                        memory.retired.insert(hint(*t).into());
                    } else {
                        let shown = memory.tips_shown.entry(hint(*t).into()).or_default();
                        *shown = shown.saturating_add(1);
                        memory.daily_tip = Some((*day, *t));
                    }
                }
                _ => (),
            }
            Ok::<_, settings::SettingsError>(())
        });
    }

    pub(super) fn draw(&mut self, scene: &mut PickerScene, session: &citing::Session) {
        let language = session.language();
        self.visible = None;
        if scene.panel.is_some()
            || scene.citation.is_some()
            || scene.clue.is_some()
            || !scene.says.is_empty()
            || scene.searching
            || scene.field.typed != 0
            || scene.field.set.is_some()
        {
            return;
        }
        let mut button = |verb: &str, label: &str| {
            let id = format!("notice-{verb}-{}", self.id);
            scene.buttons.push(PickerButton {
                keys: session.controls.chords(if verb == "yes" {
                    Id::RespondToNotice
                } else {
                    Id::DismissNotice
                }),
                ..citing::button(&id, crate::catalogue::say(language, label, &[]))
            });
            id
        };
        let action = match self.message {
            Message::Login => Some("picker-native-login-offer-turn-on"),
            Message::Report(_) => Some("picker-native-notice-crash-action"),
            Message::Update(_) => Some("picker-native-notice-restart-action"),
            _ => None,
        };
        let dismiss = if matches!(self.message, Message::Login) {
            "picker-native-login-offer-not-now"
        } else {
            "picker-native-notice-dismiss"
        };
        let actions = action.map(|label| button("yes", label)).into_iter().collect();
        let mut offer = citing::notice(PickerSayKind::Offer, self.id, self.text.clone(), actions);
        offer.close = Some(button("no", dismiss));
        scene.says.push(offer);
        self.visible = Some(scene.number);
    }
}

impl Runner {
    pub(super) fn observation(&mut self, owner: &Owner, press: &PickerPress) -> bool {
        if self.session.opening != press.opening {
            return true;
        }
        match &press.what {
            PickerTouch::Shown { say } => {
                if let Some(n) = &mut self.notice
                    && n.visible == Some(press.scene)
                    && n.id == *say
                {
                    n.remember(owner, false);
                }
                true
            }
            PickerTouch::Used {
                button: Some(key),
                mouse,
            } => {
                if self.session.controls.show_tips
                    && self.session.desktop()
                    && let Some(t) = used(key)
                {
                    let name = if *mouse && SHORTCUTS.iter().any(|(tip, _)| *tip == t) {
                        format!("mouse-{}", hint(t))
                    } else {
                        hint(t).into()
                    };
                    if !owner.view().settings.device.picker_notices.retired.contains(&name) {
                        let _ = owner.change(|s| {
                            s.device.picker_notices.retired.insert(name);
                            Ok::<_, settings::SettingsError>(())
                        });
                    }
                }
                true
            }
            PickerTouch::Button { id, on: None } if id.starts_with("notice-") => {
                let Some(n) = &self.notice else {
                    return true;
                };
                let yes = *id == format!("notice-yes-{}", n.id);
                if n.visible != Some(press.scene) || !(yes || *id == format!("notice-no-{}", n.id)) {
                    return true;
                }
                if let Some(mut notice) = self.notice.take() {
                    notice.remember(owner, true);
                    self.draw();
                    if yes && let Ok(task) = task_id() {
                        let action = match notice.message {
                            Message::Login => PickerTask::EnableLogin {},
                            Message::Update(version) => PickerTask::RestartUpdate { version },
                            Message::Report(written) => PickerTask::CopyCrashReport { written },
                            _ => return true,
                        };
                        self.guard = press.clipboard_guard;
                        self.task(task, action);
                    }
                }
                true
            }
            _ => false,
        }
    }
}
