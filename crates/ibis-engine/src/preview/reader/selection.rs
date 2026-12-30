use super::*;

impl Screen {
    pub(super) fn selected(&mut self, id: u64, select: &Select, pages: Vec<(PageInfo, Option<PageText>)>) -> Reply {
        self.selection = None;
        self.selection_unresolved = true;
        let result = select_pages(id, select, &pages);
        for (page, _) in pages {
            self.keep(page);
        }
        let selection = match result {
            Ok(selection) => selection,
            Err(gap) => {
                let (page, key) = match gap {
                    Gap::Failed(page) => (page, "preview-selection-gap"),
                    Gap::NoText(page) => (page, "preview-selection-no-text"),
                };
                let label = self.label(page).unwrap_or_else(|| page.to_string());
                return problem(word(key, &[("page", &label)]));
            }
        };
        if select
            .expected
            .as_ref()
            .is_some_and(|text| text.is_empty() || text != &selection.text)
            || selection.region.is_none() && selection.text.trim().is_empty()
        {
            return failed_action("pdf-selection-required");
        }
        if !selection.text.trim().is_empty() {
            self.place_confirmed = true;
        }
        self.selection = Some(selection);
        self.selection_unresolved = false;
        Reply::Empty {}
    }
}
/// Whether a click at this point means this character, not the blank paper around it.
fn beside(rect: PreviewRect, point: Point) -> bool {
    let reach = (rect.bottom - rect.top) / 2;
    (rect.left - reach..=rect.right + reach).contains(&point.x)
        && (rect.top - reach..=rect.bottom + reach).contains(&point.y)
}

fn nearest(words: &PageText, point: Point, clicked: bool) -> Option<usize> {
    let mut best = i64::MAX;
    let mut found = None;
    for (i, (c, ch)) in words.chars.iter().zip(words.text.chars()).enumerate() {
        let r = match c.rect {
            Some(r) if r.valid() && beside(r, point) && !(clicked && ch.is_whitespace()) => r,
            _ => continue,
        };
        let (x, y) = glyph_center(r);
        let dx = i64::from(point.x) - i64::from(x);
        let dy = i64::from(point.y) - i64::from(y);
        let distance = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
        if distance == best && found.is_some_and(|j: usize| words.chars[j].rect == Some(r)) {
            found = None;
        }
        if distance < best {
            best = distance;
            found = Some(i);
        }
    }
    found
}

/// The character, word or line around one character, as a half-open range of characters.
fn unit(text: &str, mode: Mode, index: usize) -> (usize, usize) {
    let around = |pieces: &mut dyn Iterator<Item = &str>| {
        let mut start = 0;
        for piece in pieces {
            let end = start + piece.chars().count();
            if index < end {
                return (start, end);
            }
            start = end;
        }
        (index, index + 1)
    };
    match mode {
        Mode::Word => around(&mut text.split_word_bounds()),
        Mode::Line => around(&mut text.split_inclusive('\n')),
        Mode::Text | Mode::Region => (index, index + 1),
    }
}

#[derive(Debug)]
pub(super) enum Gap {
    Failed(u32),
    NoText(u32),
}

pub(super) fn select_pages(id: u64, select: &Select, pages: &[(PageInfo, Option<PageText>)]) -> Result<Selection, Gap> {
    let mut text = Vec::new();
    let mut rects = Vec::new();
    let mut region = None;
    // Inspect has finished. A missing entry means the page itself failed.
    let mut pages = pages.iter();
    for n in select.from.page..=select.to.page {
        let (page, words) = pages.next().filter(|(page, _)| page.page == n).ok_or(Gap::Failed(n))?;
        let start = (n == select.from.page).then_some(select.from);
        let end = (n == select.to.page).then_some(select.to);
        let selected = match select.mode {
            Mode::Region => vec![PreviewRect {
                left: select.from.x.min(select.to.x).clamp(0, page.width),
                top: start.map_or(0, |p| p.y).clamp(0, page.height),
                right: select.from.x.max(select.to.x).clamp(0, page.width),
                bottom: end.map_or(page.height, |p| p.y).clamp(0, page.height),
            }],
            Mode::Text | Mode::Word | Mode::Line => {
                let words = words.as_ref().ok_or(Gap::Failed(n))?;
                let inside = start.is_none() && end.is_none();
                let clicked = !matches!(select.mode, Mode::Text);
                if !inside && words.chars.len() != words.text.chars().count() {
                    return Err(Gap::NoText(n));
                }
                let index =
                    |point: Option<Point>, edge: usize| point.map_or(Some(edge), |p| nearest(words, p, clicked));
                let last = words.text.chars().count().saturating_sub(1);
                let (Some(first), Some(last)) = (index(start, 0), index(end, last)) else {
                    if clicked && start.is_some() && end.is_some() {
                        continue;
                    }
                    return Err(Gap::NoText(n));
                };
                let (mut lo, mut hi) = (first.min(last), first.max(last));
                // Over a page break, the number printed on the page is no part
                // of what it says.
                let (above, below) = crate::service::reading::printed_number(&words.text, page.label.as_deref());
                if start.is_none() {
                    lo = lo.max(above);
                }
                if end.is_none() {
                    hi = hi.min(below.saturating_sub(1));
                }
                if (start.is_none() || end.is_none()) && (lo > hi || below == 0) {
                    if inside {
                        return Err(Gap::NoText(n));
                    }
                    continue;
                }
                let (lo, hi) = (
                    unit(&words.text, select.mode, lo).0,
                    unit(&words.text, select.mode, hi).1,
                );
                if !inside
                    && words.chars[lo..hi]
                        .iter()
                        .zip(words.text.chars().skip(lo))
                        .any(|(c, ch)| !ch.is_whitespace() && c.rect.is_none_or(|r| !r.valid()))
                {
                    return Err(Gap::NoText(n));
                }
                let part = PageWords::selection(&words.text, lo..hi);
                if inside
                    && (!crate::service::reading::page_body(&words.text, page.label.as_deref())
                        || !ibis_sources::reading::has_searchable_text(&part))
                {
                    return Err(Gap::NoText(n));
                }
                if part.is_empty() {
                    continue;
                }
                text.push((n, part));
                text_rects(words, lo, hi)
            }
        };
        if matches!(select.mode, Mode::Region) && start.is_some() && end.is_some() {
            region = selected
                .first()
                .copied()
                .filter(|rect| rect.left < rect.right && rect.top < rect.bottom);
        }
        if !selected.is_empty() {
            rects.push(PreviewSelectionPage {
                page: n,
                rects: selected,
            });
        }
    }
    // Recognized words need no boxes. Regions use the drag itself.
    Ok(Selection {
        id,
        first: text.first().map_or(select.from.page, |part| part.0),
        last: text.last().map_or(select.to.page, |part| part.0),
        text: text.into_iter().map(|(_, part)| part).collect::<Vec<_>>().join("\n"),
        rects,
        region,
    })
}

/// Device pixels for the selected rectangle, at two pixels per point with an
/// upper bound matching the renderer's allocation budget.
pub(super) fn region_tile(page: &PageInfo, rect: PreviewRect) -> Tile {
    let longest = rect
        .right
        .saturating_sub(rect.left)
        .max(rect.bottom.saturating_sub(rect.top)) as u32;
    let scale = (2_000_000_000 / longest.max(1)).clamp(1, 2_000);
    let px = |point: i32| (i64::from(point) * i64::from(scale) / 1_000_000) as u32;
    let width = ((i64::from(page.width) * i64::from(scale) + 500_000) / 1_000_000).max(1) as u32;
    let height = ((i64::from(page.height) * i64::from(scale) + 500_000) / 1_000_000).max(1) as u32;
    let x = px(rect.left).min(width - 1);
    let y = px(rect.top).min(height - 1);
    Tile {
        page: page.page,
        scale,
        clip: Some(PixelRect {
            x,
            y,
            width: (px(rect.right) - x).max(1),
            height: (px(rect.bottom) - y).max(1),
        }),
    }
}

pub(super) fn write_bitmap(file: &mut std::fs::File, tile: &TileLease) -> std::io::Result<()> {
    let bytes = tile.clip.byte_len().ok_or(std::io::ErrorKind::InvalidData)? as u32;
    let width = tile.clip.width as i32;
    let height = -(tile.clip.height as i32);
    // A Windows DIB header with top-down BGRA, which is also readable by
    // Quick Look and GNOME's image viewer.
    file.write_all(b"BM")?;
    file.write_all(&(54 + bytes).to_le_bytes())?;
    file.write_all(&[0; 4])?;
    file.write_all(&54_u32.to_le_bytes())?;
    file.write_all(&40_u32.to_le_bytes())?;
    file.write_all(&width.to_le_bytes())?;
    file.write_all(&height.to_le_bytes())?;
    file.write_all(&1_u16.to_le_bytes())?;
    file.write_all(&32_u16.to_le_bytes())?;
    file.write_all(&0_u32.to_le_bytes())?;
    file.write_all(&bytes.to_le_bytes())?;
    file.write_all(&[0; 16])?;
    std::io::copy(&mut std::fs::File::open(tile.path())?, file)?;
    Ok(())
}
