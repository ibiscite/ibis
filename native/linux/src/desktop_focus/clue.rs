//! A one-shot read of the object that had focus before the picker appeared.
//! No clipboard, window titles, address bars, siblings or fallback to a new focus.
use super::*;
use ibis_core::contract::picker::{PasteChoice, PickerCapturePolicyRequest};
use ibis_core::contract::picking::PickerTouch;
use ibis_core::destination::{AppId, AppPaste, System, is_browser, paste_hazard};
use ibis_core::search::{SHORT_SELECTION, selected_words};
use std::time::Duration;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const TEXT: &str = "org.a11y.atspi.Text";
const LIMIT: Duration = Duration::from_millis(200);

pub(crate) struct Source {
    start: Instant,
    app: AppId,
    pid: u32,
    sender: String,
    frame: String,
    field: String,
}

impl Focus {
    pub(super) fn source(&self, pid: u32, id: &str) -> Option<Source> {
        let Target::AtSpi(sender, frame) = self.at_spi.borrow().clone()? else {
            return None;
        };
        let (owner, field) = self.field.borrow().clone()?;
        let app = AppId {
            system: System::Linux,
            id: id.to_owned(),
        };
        if self.at_spi_pid.get() != Some(pid)
            || pid == std::process::id()
            || owner != sender
            || paste_hazard(&app).is_some()
        {
            return None;
        }
        Some(Source {
            start: Instant::now(),
            app,
            pid,
            sender,
            frame,
            field,
        })
    }

    pub(crate) fn take_clue(&self) -> Option<Box<Source>> {
        self.clue.take()
    }
}

impl Source {
    pub(crate) async fn read(self) -> Option<PickerTouch> {
        let app = self.app.id.clone();
        self.read_with(async move {
            crate::engine::system_call(move |stream| {
                stream.request_picker_capture_policy(&PickerCapturePolicyRequest { app, identity: None })
            })
            .await
            .ok()
        })
        .await
    }

    async fn read_with(&self, policy: impl Future<Output = Option<PasteChoice>>) -> Option<PickerTouch> {
        let read = async {
            let policy = policy.await?;
            self.permitted(policy).await
        };
        glib::future_with_timeout(LIMIT.checked_sub(self.start.elapsed())?, read)
            .await
            .ok()?
            .filter(|_| self.start.elapsed() < LIMIT)
    }

    async fn permitted(&self, policy: PasteChoice) -> Option<PickerTouch> {
        if !policy.enabled || policy.preference == Some(AppPaste::CopyOnly) {
            return None;
        }
        let bus = accessibility_bus().await.ok()?;
        if sender_pid(&bus, &self.sender).await? != self.pid {
            return None;
        }
        let mut path = self.field.clone();
        let mut document = None;
        // Walk up to the exact frame from the activation event. Never follow
        // an embedded peer, even if the two processes have the same app ID.
        for depth in 0..32 {
            let role: u32 = self.get(&bus, &path, ACCESSIBLE, "GetRole", &()).await?;
            if matches!(role, 40 | 60) {
                // PASSWORD_TEXT, TERMINAL
                return None;
            }
            let attributes: HashMap<String, String> = self.get(&bus, &path, ACCESSIBLE, "GetAttributes", &()).await?;
            if sensitive(&attributes) {
                return None;
            }
            if matches!(role, 82 | 95) && is_browser(&self.app) {
                // Only the outer web document, never a cross-origin frame.
                document = Some(path.clone());
            }
            if depth == 0 && !matches!(role, 29 | 61 | 73 | 79 | 82 | 85 | 88 | 94 | 95 | 116) {
                return None;
            }
            if path == self.frame {
                if depth == 0 || !matches!(role, 16 | 23 | 69) {
                    return None;
                }
                return self.clue(&bus, document.as_deref()).await;
            }
            let parent: OwnedValue = self
                .get(
                    &bus,
                    &path,
                    "org.freedesktop.DBus.Properties",
                    "Get",
                    &(ACCESSIBLE, "Parent"),
                )
                .await?;
            let (owner, next) = <(String, OwnedObjectPath)>::try_from(parent).ok()?;
            if owner != self.sender {
                return None;
            }
            path = next.to_string();
        }
        None
    }

    async fn clue(&self, bus: &Connection, document: Option<&str>) -> Option<PickerTouch> {
        // A web document may implement Document without implementing Text.
        let count: i32 = if document == Some(&self.field) {
            let interfaces: Vec<String> = self.get(bus, &self.field, ACCESSIBLE, "GetInterfaces", &()).await?;
            if interfaces.iter().any(|i| i == TEXT) {
                self.get(bus, &self.field, TEXT, "GetNSelections", &()).await?
            } else {
                0
            }
        } else {
            self.get(bus, &self.field, TEXT, "GetNSelections", &()).await?
        };
        if count == 1 {
            let range = || self.get::<(i32, i32)>(bus, &self.field, TEXT, "GetSelection", &(0i32,));
            let (start, end) = range().await?;
            if start < 0 || end <= start || end - start > SHORT_SELECTION as i32 {
                return None;
            }
            let text: String = self.get(bus, &self.field, TEXT, "GetText", &(start, end)).await?;
            if text.chars().count() != (end - start) as usize || range().await? != (start, end) {
                return None;
            }
            return Some(PickerTouch::Selected {
                text: selected_words(&text)?.to_owned(),
            });
        }
        if count != 0 {
            return None;
        }
        let url: String = self
            .get(
                bus,
                document?,
                "org.a11y.atspi.Document",
                "GetAttributeValue",
                &("DocURL",),
            )
            .await?;
        let page = ibis_core::identifier::BrowserPage::read(&url)?;
        Some(PickerTouch::Browser {
            url: serde_json::to_string(&page).ok()?,
        })
    }

    async fn get<T: serde::de::DeserializeOwned + zbus::zvariant::Type>(
        &self,
        bus: &Connection,
        path: &str,
        interface: &str,
        method: &str,
        args: &(impl serde::Serialize + zbus::zvariant::Type),
    ) -> Option<T> {
        bus.call_method(Some(self.sender.as_str()), path, Some(interface), method, args)
            .await
            .ok()?
            .body()
            .deserialize()
            .ok()
    }
}

fn sensitive(attributes: &HashMap<String, String>) -> bool {
    attributes.iter().any(|(name, value)| {
        let key = name.to_ascii_lowercase();
        let value = value.to_ascii_lowercase();
        (["private", "incognito", "protected", "password"]
            .iter()
            .any(|term| key.contains(term))
            && !matches!(value.as_str(), "false" | "0"))
            || matches!(value.as_str(), "password" | "private" | "incognito" | "terminal")
    })
}

// The focused state event carries only an object identity and a boolean.
// Keep no text or selection event subscription. The window monitor used for
// paste is independent so unsupported focus events never disable paste.
pub(super) type Field = RefCell<Option<(String, String)>>;

pub(super) async fn watch(field: &Field) -> Result<(), Box<dyn std::error::Error>> {
    let bus = accessibility_bus().await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.a11y.atspi.Event.Object")?
        .member("StateChanged")?
        .arg(0, "focused")?
        .build();
    let mut events = MessageStream::for_match_rule(rule, &bus, Some(16)).await?;
    bus.call_method(
        Some("org.a11y.atspi.Registry"),
        "/org/a11y/atspi/registry",
        Some("org.a11y.atspi.Registry"),
        "RegisterEvent",
        &("Object:StateChanged:focused", Vec::<String>::new(), ""),
    )
    .await?;
    while let Some(event) = events.next().await {
        let event = event?;
        let header = event.header();
        let (Some(sender), Some(path)) = (header.sender(), header.path()) else {
            continue;
        };
        let object = (sender.to_string(), path.to_string());
        // Read only the standard state name and detail1 prefix.
        let (_, active): (String, i32) = event.body().deserialize_unchecked()?;
        if active == 1 {
            field.replace(Some(object));
        } else if field.borrow().as_ref() == Some(&object) {
            field.take();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
