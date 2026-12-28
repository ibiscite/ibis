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
        // GTK 4 reports caret coordinates from the visible window, while
        // the X client starts at the outer edge of the shadow.
        let document = visible_window(
            PickerBox {
                x: position.dst_x.into(),
                y: position.dst_y.into(),
                width: size.width.into(),
                height: size.height.into(),
            },
            shadow(&connection, client).unwrap_or_default(),
            scale,
        )?;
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

// _GTK_FRAME_EXTENTS is in X pixels, ordered left, right, top, bottom.
fn shadow(connection: &RustConnection, client: u32) -> Option<[u32; 4]> {
    let atom = connection
        .intern_atom(true, b"_GTK_FRAME_EXTENTS")
        .ok()?
        .reply()
        .ok()?
        .atom;
    if atom == x11rb::NONE {
        return None;
    }
    let reply = connection
        .get_property(false, client, atom, xproto::AtomEnum::CARDINAL, 0, 4)
        .ok()?
        .reply()
        .ok()?;
    if reply.bytes_after != 0 || reply.value_len != 4 {
        return None;
    }
    let mut values = reply.value32()?;
    Some([values.next()?, values.next()?, values.next()?, values.next()?])
}

fn visible_window(client: PickerBox, shadow: [u32; 4], scale: i32) -> Option<PickerBox> {
    let [left, right, top, bottom] = shadow.map(i32::try_from);
    let (left, top) = (left.ok()?, top.ok()?);
    let width = client.width.checked_sub(left)?.checked_sub(right.ok()?)? / scale;
    let height = client.height.checked_sub(top)?.checked_sub(bottom.ok()?)? / scale;
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(PickerBox {
        x: client.x.checked_add(left)?.div_euclid(scale),
        y: client.y.checked_add(top)?.div_euclid(scale),
        width,
        height,
    })
}

fn client_origin(frame: PickerBox, transform: (f64, f64), scale: i32) -> (i32, i32) {
    // The engine places the visible frame. X11 moves the whole client.
    let pixel = |position: i32, inset: f64| ((f64::from(position) - inset) * f64::from(scale)).round() as i32;
    (pixel(frame.x, transform.0), pixel(frame.y, transform.1))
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

    pub(crate) fn position(&self, window: &gtk::Window, frame: PickerBox) -> glib::ControlFlow {
        let Some(surface) = window.surface().and_downcast::<gdk4_x11::X11Surface>() else {
            return glib::ControlFlow::Break;
        };
        let xid = surface.xid() as u32;
        let Some(attributes) = self
            .connection
            .get_window_attributes(xid)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            return glib::ControlFlow::Break;
        };
        // Before MapRequest has been handled the WM can discard a move.
        if attributes.map_state != xproto::MapState::VIEWABLE || window.width() <= 0 {
            return glib::ControlFlow::Continue;
        }
        // On a non-composited display the solid border is part of the
        // requested size. A composited shadow lies outside that size.
        let shadow = if window.has_css_class("solid-csd") {
            (0., 0.)
        } else {
            window.surface_transform()
        };
        let (x, y) = client_origin(frame, shadow, self.scale);
        let Ok(cookie) = self.connection.intern_atom(true, b"_NET_MOVERESIZE_WINDOW") else {
            return glib::ControlFlow::Break;
        };
        let Ok(reply) = cookie.reply() else {
            return glib::ControlFlow::Break;
        };
        if reply.atom == x11rb::NONE {
            return glib::ControlFlow::Break;
        }
        // EWMH: client coordinates, x and y only, source = application.
        let flags = u32::from(xproto::Gravity::STATIC) | (1 << 8) | (1 << 9) | (1 << 12);
        let message = xproto::ClientMessageEvent::new(32, xid, reply.atom, [flags, x as u32, y as u32, 0, 0]);
        let mask = xproto::EventMask::SUBSTRUCTURE_NOTIFY | xproto::EventMask::SUBSTRUCTURE_REDIRECT;
        if let Ok(sent) = self.connection.send_event(false, self.root, mask, message) {
            let _ = sent.check();
        }
        glib::ControlFlow::Break
    }

    pub(crate) async fn caret(&self) -> Option<PickerBox> {
        let bus = accessibility_bus().await.ok()?;
        for (sender, root) in children(&bus, REGISTRY, ROOT).await? {
            if sender.starts_with(':') && sender_pid(&bus, &sender).await == Some(self.pid) {
                let line = focused_line(&bus, &sender, root, self.document).await?;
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

async fn focused_line(bus: &Connection, sender: &str, root: OwnedObjectPath, document: PickerBox) -> Option<PickerBox> {
    // AT-SPI state bits. Search only the active top level and showing descendants,
    // and never follow a reference to an embedded app in another process.
    const ACTIVE: u32 = 1 << 1;
    const FOCUSED: u32 = 1 << 12;
    const SHOWING: u32 = 1 << 25;
    const MAX_OBJECTS: usize = 128;
    let mut frame = None;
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
            if depth == 1 {
                frame = Some(path.clone());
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
                return character(bus, sender, &path, &frame?, document).await;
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

async fn character(bus: &Connection, sender: &str, path: &str, frame: &str, document: PickerBox) -> Option<PickerBox> {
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
    // GTK 3 includes client shadows in window-relative positions. Prefer
    // screen coordinates there. GTK 4 supports only window coordinates.
    let extents = async |index: i32, coordinates: u32| {
        let (x, y, width, height): (i32, i32, i32, i32) = bus
            .call_method(
                Some(sender),
                path,
                Some(TEXT),
                "GetCharacterExtents",
                &(index, coordinates),
            )
            .await
            .ok()?
            .body()
            .deserialize()
            .ok()?;
        Some(PickerBox { x, y, width, height })
    };
    let (mut caret, coordinates) = match extents(offset, 0).await {
        Some(bounds) => (bounds, 0),
        None => (extents(offset, 1).await?, 1),
    };
    // GTK 4 can give a zero-height end caret. Only borrow a glyph on that same line.
    if caret.height == 0 && offset > 0 {
        caret = extents(offset - 1, coordinates)
            .await
            .filter(|previous| previous.y == caret.y)?;
    }
    if coordinates == 0 {
        caret.x = caret.x.checked_sub(document.x)?;
        caret.y = caret.y.checked_sub(document.y)?;
    } else if let Some(bounds) = frame_extents(bus, sender, frame).await {
        caret = relative_to_client(document, bounds, caret)?;
    }
    Some(caret)
}

async fn frame_extents(bus: &Connection, sender: &str, frame: &str) -> Option<PickerBox> {
    let (x, y, width, height) = bus
        .call_method(
            Some(sender),
            frame,
            Some("org.a11y.atspi.Component"),
            "GetExtents",
            &(1u32,),
        )
        .await
        .ok()?
        .body()
        .deserialize()
        .ok()?;
    Some(PickerBox { x, y, width, height })
}

fn relative_to_client(document: PickerBox, frame: PickerBox, mut caret: PickerBox) -> Option<PickerBox> {
    // With a solid GTK 4 border the accessible frame starts at a negative
    // offset. Undo that offset, then translate from content to client.
    if frame.width == document.width && frame.height == document.height && frame.x < 0 && frame.y < 0 {
        caret.x = caret.x.checked_sub(frame.x)?.checked_sub(frame.x)?;
        caret.y = caret.y.checked_sub(frame.y)?.checked_sub(frame.y)?;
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
    fn writing_and_picker_shadows_are_independent_at_double_scale() {
        let document = visible_window(DOCUMENT, [52, 52, 46, 58], 2).unwrap();
        assert_eq!(
            document,
            PickerBox {
                x: -574,
                y: 30,
                width: 398,
                height: 298
            }
        );
        let line = on_screen(document, CARET).unwrap();
        assert_eq!((line.x, line.y), (-529, 92));
        assert_eq!(client_origin(line, (25., 25.), 2), (-1108, 134));
        assert_eq!(client_origin(line, (0., 0.), 1), (-529, 92));
        assert_eq!(visible_window(DOCUMENT, [0; 4], 1), Some(DOCUMENT));
        assert_eq!(visible_window(DOCUMENT, [u32::MAX; 4], 1), None);
    }

    #[test]
    fn a_solid_border_is_inside_the_client() {
        let frame = PickerBox {
            x: -5,
            y: -5,
            ..DOCUMENT
        };
        let line = relative_to_client(DOCUMENT, frame, CARET).unwrap();
        assert_eq!((line.x, line.y), (55, 72));
        assert_eq!(
            relative_to_client(DOCUMENT, PickerBox { x: 0, y: 0, ..frame }, CARET),
            Some(CARET)
        );
    }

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
