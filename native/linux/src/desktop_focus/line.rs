//! A one-shot AT-SPI geometry query for the X11 client we captured.
//! No listener, text, selections, accessible names or window titles.
use super::*;
use ibis_core::contract::picker::PickerBox;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const TEXT: &str = "org.a11y.atspi.Text";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const REGISTRY: &str = "org.a11y.atspi.Registry";
type Object = (String, OwnedObjectPath);

impl Focus {
    pub(crate) fn writing_window(&self, display: &gdk::Display, scale: i32) -> Option<WritingWindow> {
        let Target::X11(id) = self.target.borrow().clone()? else {
            return None;
        };
        let connection = connect_x11(display)?;
        let pid = pid_x11(&connection, id)?;
        if pid == std::process::id() || current_x11(&connection)? != id {
            return None;
        }
        // GTK may give keyboard focus to a 1x1 input child. AT-SPI's
        // window-relative coordinates start at the enclosing client.
        let mut client = id;
        for _ in 0..8 {
            let tree = connection.query_tree(client).ok()?.reply().ok()?;
            if tree.parent == tree.root || pid_x11(&connection, tree.parent) != Some(pid) {
                break;
            }
            client = tree.parent;
        }
        let size = connection.get_geometry(client).ok()?.reply().ok()?;
        let position = connection
            .translate_coordinates(client, size.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        let document = PickerBox {
            x: i32::from(position.dst_x).div_euclid(scale),
            y: i32::from(position.dst_y).div_euclid(scale),
            width: i32::from(size.width) / scale,
            height: i32::from(size.height) / scale,
        };
        Some(WritingWindow {
            root: size.root,
            connection,
            pid,
            id,
            document,
            scale,
        })
    }
}

pub(crate) struct WritingWindow {
    root: u32,
    connection: RustConnection,
    id: u32,
    pid: u32,
    pub(crate) document: PickerBox,
    scale: i32,
}

impl WritingWindow {
    pub(crate) fn still_focused(&self) -> bool {
        current_x11(&self.connection) == Some(self.id) && pid_x11(&self.connection, self.id) == Some(self.pid)
    }

    pub(crate) fn position(&self, window: &impl IsA<gtk::Window>, frame: PickerBox) {
        let Some(surface) = window
            .upcast_ref::<gtk::Window>()
            .surface()
            .and_downcast::<gdk4_x11::X11Surface>()
        else {
            return;
        };
        let Ok(cookie) = self.connection.intern_atom(true, b"_NET_MOVERESIZE_WINDOW") else {
            return;
        };
        let Ok(reply) = cookie.reply() else { return };
        if reply.atom == x11rb::NONE {
            return;
        }
        // EWMH: client coordinates, x and y only, source = application.
        let flags = u32::from(xproto::Gravity::STATIC) | (1 << 8) | (1 << 9) | (1 << 12);
        let message = xproto::ClientMessageEvent::new(
            32,
            surface.xid() as u32,
            reply.atom,
            [
                flags,
                (frame.x * self.scale) as u32,
                (frame.y * self.scale) as u32,
                0,
                0,
            ],
        );
        let mask = xproto::EventMask::SUBSTRUCTURE_NOTIFY | xproto::EventMask::SUBSTRUCTURE_REDIRECT;
        if let Ok(sent) = self.connection.send_event(false, self.root, mask, message) {
            let _ = sent.check();
        }
    }

    pub(crate) async fn caret(&self) -> Option<PickerBox> {
        let bus = accessibility_bus().await.ok()?;
        for (sender, root) in children(&bus, REGISTRY, ROOT).await? {
            if sender.starts_with(':') && sender_pid(&bus, &sender).await == Some(self.pid) {
                let line = focused_line(&bus, &sender, root).await?;
                return on_screen(self.document, line);
            }
        }
        None
    }
}

fn on_screen(document: PickerBox, line: PickerBox) -> Option<PickerBox> {
    if line.x < 0
        || line.y < 0
        || line.width < 0
        || line.height <= 0
        || line.x.checked_add(line.width.max(1))? > document.width
        || line.y.checked_add(line.height)? > document.height
    {
        return None;
    }
    Some(PickerBox {
        x: document.x + line.x,
        y: document.y + line.y,
        ..line
    })
}

async fn children(bus: &Connection, sender: &str, path: &str) -> Option<Vec<Object>> {
    bus.call_method(Some(sender), path, Some(ACCESSIBLE), "GetChildren", &())
        .await
        .ok()?
        .body()
        .deserialize()
        .ok()
}

async fn focused_line(bus: &Connection, sender: &str, root: OwnedObjectPath) -> Option<PickerBox> {
    // AT-SPI state bits. Search only the active top level and showing descendants,
    // and never follow a reference to an embedded app in another process.
    const ACTIVE: u32 = 1 << 1;
    const FOCUSED: u32 = 1 << 12;
    const SHOWING: u32 = 1 << 25;
    const MAX_OBJECTS: usize = 128;
    let mut stack = vec![(root, 0)];
    for _ in 0..MAX_OBJECTS {
        let (path, depth) = stack.pop()?;
        if depth != 0 {
            let states: Vec<u32> = bus
                .call_method(Some(sender), &path, Some(ACCESSIBLE), "GetState", &())
                .await
                .ok()?
                .body()
                .deserialize()
                .ok()?;
            let state = *states.first()?;
            if (depth == 1 && state & ACTIVE == 0) || state & SHOWING == 0 {
                continue;
            }
            if state & FOCUSED != 0 {
                let role: u32 = bus
                    .call_method(Some(sender), &path, Some(ACCESSIBLE), "GetRole", &())
                    .await
                    .ok()?
                    .body()
                    .deserialize()
                    .ok()?;
                if !writing_field(state, role) {
                    return None;
                }
                return character(bus, sender, &path).await;
            }
        }
        let nodes = children(bus, sender, &path).await?;
        if nodes.len() + stack.len() > MAX_OBJECTS {
            return None;
        }
        stack.extend(
            nodes
                .into_iter()
                .rev()
                .filter(|(owner, _)| owner == sender)
                .map(|(_, child)| (child, depth + 1)),
        );
    }
    None
}

fn writing_field(state: u32, role: u32) -> bool {
    const EDITABLE: u32 = 1 << 7;
    // AT-SPI Text, Paragraph and Entry. Never query passwords or unknown roles.
    state & EDITABLE != 0 && matches!(role, 61 | 73 | 79)
}

async fn character(bus: &Connection, sender: &str, path: &str) -> Option<PickerBox> {
    let offset: OwnedValue = bus
        .call_method(
            Some(sender),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(TEXT, "CaretOffset"),
        )
        .await
        .ok()?
        .body()
        .deserialize()
        .ok()?;
    let offset = i32::try_from(offset).ok().filter(|n| *n >= 0)?;
    // GTK 4 supports window-relative coordinates even when screen coordinates are refused.
    let extents = async |index: i32| {
        let (x, y, width, height): (i32, i32, i32, i32) = bus
            .call_method(Some(sender), path, Some(TEXT), "GetCharacterExtents", &(index, 1u32))
            .await
            .ok()?
            .body()
            .deserialize()
            .ok()?;
        Some(PickerBox { x, y, width, height })
    };
    let caret = extents(offset).await?;
    // GTK 4 can give a zero-height end caret. Only borrow a glyph on that same line.
    if caret.height == 0 && offset > 0 {
        return extents(offset - 1).await.filter(|previous| previous.y == caret.y);
    }
    Some(caret)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCUMENT: PickerBox = PickerBox {
        x: -1200,
        y: 15,
        width: 900,
        height: 700,
    };
    const CARET: PickerBox = PickerBox {
        x: 45,
        y: 62,
        width: 0,
        height: 20,
    };

    #[test]
    fn no_caret_request_for_passwords_read_only_text_or_unknown_roles() {
        let editable = 1 << 7;
        assert!(writing_field(editable, 61));
        assert!(!writing_field(editable, 40));
        assert!(!writing_field(0, 61));
        assert!(!writing_field(editable, u32::MAX));
    }

    #[test]
    fn a_zero_width_caret_follows_its_window_on_another_display() {
        assert_eq!(
            on_screen(DOCUMENT, CARET),
            Some(PickerBox {
                x: -1155,
                y: 77,
                ..CARET
            })
        );
    }

    #[test]
    fn unavailable_and_out_of_window_extents_give_no_line() {
        for line in [
            PickerBox { y: -1, ..CARET },
            PickerBox {
                x: DOCUMENT.width,
                ..CARET
            },
            PickerBox { height: 0, ..CARET },
            PickerBox {
                y: DOCUMENT.height - 1,
                ..CARET
            },
            PickerBox { width: -1, ..CARET },
            PickerBox {
                width: i32::MAX,
                ..CARET
            },
            PickerBox { y: i32::MAX, ..CARET },
        ] {
            assert_eq!(on_screen(DOCUMENT, line), None);
        }
    }
}
