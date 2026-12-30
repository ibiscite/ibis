use super::*;

pub(super) struct Page<'a> {
    page: PdfPage<'a>,
    pub info: PageInfo,
    crop: PdfRect,
}

/// The label the PDF gives a page.
pub(super) fn label(page: &PdfPage) -> Option<String> {
    page.label().filter(|label| valid_label(label)).map(String::from)
}

fn fixed(value: f32) -> i32 {
    (value * 1000.).round() as i32
}

impl<'a> Page<'a> {
    pub fn load(document: &'a PdfDocument, number: u32) -> Result<Self, RenderError> {
        if !(1..=document.pages().len() as u32).contains(&number) {
            return Err(RenderError::Page);
        }
        let page = document.pages().get(number as i32 - 1).map_err(|_| RenderError::Page)?;
        let crop = page.boundaries().bounding().map_err(|_| RenderError::Page)?.bounds;
        let info = PageInfo {
            page: number,
            width: fixed(page.width().value),
            height: fixed(page.height().value),
            rotation: page.rotation().map_err(|_| RenderError::Page)?.as_degrees() as u16,
            label: label(&page),
        };
        if !info.valid() {
            return Err(RenderError::Page);
        }
        Ok(Self { page, info, crop })
    }

    // PDF coordinates are in unrotated user space, with y increasing up.
    fn point(&self, x: PdfPoints, y: PdfPoints) -> (i32, i32) {
        let left = x.value - self.crop.left().value;
        let right = self.crop.right().value - x.value;
        let top = self.crop.top().value - y.value;
        let bottom = y.value - self.crop.bottom().value;
        let (x, y) = match self.info.rotation {
            90 => (bottom, left),
            180 => (right, bottom),
            270 => (top, right),
            _ => (left, top),
        };
        (fixed(x).clamp(0, self.info.width), fixed(y).clamp(0, self.info.height))
    }

    fn rect(&self, bounds: PdfRect) -> Option<PreviewRect> {
        let (x, y) = self.point(bounds.left(), bounds.top());
        let (x2, y2) = self.point(bounds.right(), bounds.bottom());
        (x != x2 && y != y2).then_some(PreviewRect {
            left: x.min(x2),
            right: x.max(x2),
            top: y.min(y2),
            bottom: y.max(y2),
        })
    }

    /// What lies outside the visible page is left out.
    pub fn places(&self, rects: &[[i32; 4]]) -> Vec<PreviewRect> {
        let side = |value: i32| value as f32 / 1000.;
        rects
            .iter()
            .filter_map(|&[left, bottom, right, top]| {
                self.rect(PdfRect::new_from_values(
                    side(bottom),
                    side(left),
                    side(top),
                    side(right),
                ))
            })
            .collect()
    }

    /// The `text` of the page, without where its characters are.
    pub fn words(&mut self) -> Result<String, RenderError> {
        self.reading(|page, _| page.words_as_turned())
    }

    fn words_as_turned(&self) -> Result<String, RenderError> {
        let text = self.page.text().map_err(|_| RenderError::Page)?;
        let chars = text.chars();
        if chars.len() > MAX_CHARS {
            return Err(RenderError::ResourceLimit);
        }
        Ok(chars.iter().map(|ch| scalar(&ch)).collect())
    }

    pub fn text(&mut self) -> Result<PageText, RenderError> {
        self.reading(Self::text_as_turned)
    }

    // PDFium orders lines by how the page is turned, so words that lie on their side come last line first. They are
    // read with the page turned to where most of its words stand upright. The turn is kept in the document, not only
    // in this page, so it is put back.
    fn reading<T>(&mut self, read: impl FnOnce(&Self, bool) -> Result<T, RenderError>) -> Result<T, RenderError> {
        let shown = self.info.rotation;
        let upright = self.upright()?.unwrap_or(shown);
        let sideways = !(shown + 360 - upright).is_multiple_of(180);
        if upright == shown {
            return read(self, sideways);
        }
        self.page.set_rotation(turn(upright));
        let answer = read(self, sideways);
        self.page.set_rotation(turn(shown));
        answer
    }

    /// The turn at which most words of the page stand upright, by a sample of its characters.
    fn upright(&self) -> Result<Option<u16>, RenderError> {
        const SAMPLE: usize = 400;
        let text = self.page.text().map_err(|_| RenderError::Page)?;
        let chars = text.chars();
        let mut turns = [0_usize; 4];
        for index in (0..chars.len()).step_by(chars.len() / SAMPLE + 1) {
            if let Ok(ch) = chars.get(index)
                && !scalar(&ch).is_whitespace()
                && !scalar(&ch).is_control()
                && let Ok(angle) = ch.angle_degrees()
            {
                turns[((360. - angle) / 90.).round() as usize % 4] += 1;
            }
        }
        Ok((0..4)
            .filter(|&n| turns[n] > 0)
            .max_by_key(|&n| turns[n])
            .map(|n| n as u16 * 90))
    }

    fn text_as_turned(&self, sideways: bool) -> Result<PageText, RenderError> {
        let text = self.page.text().map_err(|_| RenderError::Page)?;
        let chars = text.chars();
        if chars.len() > MAX_CHARS {
            return Err(RenderError::ResourceLimit);
        }
        let mut result = PageText {
            text: String::new(),
            chars: vec![],
            runs: vec![],
        };
        for ch in chars.iter() {
            let scalar = scalar(&ch);
            let font_size = fixed(ch.scaled_font_size().value).max(0);
            let rect = if scalar.is_control() {
                None
            } else {
                ch.loose_bounds()
                    .or_else(|_| ch.tight_bounds())
                    .ok()
                    .and_then(|r| self.rect(r))
            };
            let index = result.chars.len() as u32;
            if let Some(rect) = rect {
                // Keep runs in extraction order, including RTL. Do not bridge
                // across a line break or a large gap between columns.
                if let Some(last) = result.runs.last_mut()
                    && last.end == index
                    && result.chars[index as usize - 1].font_size == font_size
                    && neighbors(last.rect, rect, font_size, sideways)
                {
                    last.rect = last.rect.union(rect);
                    last.end += 1;
                } else {
                    result.runs.push(PreviewRun {
                        start: index,
                        end: index + 1,
                        rect,
                    });
                }
            }
            result.text.push(scalar);
            result.chars.push(PreviewChar { rect, font_size });
        }
        Ok(result)
    }

    pub fn objects(&self) -> Result<Vec<ObjectBounds>, RenderError> {
        let mut result = Vec::new();
        let mut remaining = MAX_OBJECTS;
        self.collect(
            self.page.objects().iter(),
            PdfMatrix::IDENTITY,
            0,
            &mut remaining,
            &mut result,
        )?;
        Ok(result)
    }

    // An image inside a Form XObject still has to meet the decode limits.
    // Apply the enclosing forms' transforms before the page crop and rotation.
    fn collect<'b>(
        &self,
        objects: impl Iterator<Item = PdfPageObject<'b>>,
        transform: PdfMatrix,
        depth: usize,
        remaining: &mut usize,
        result: &mut Vec<ObjectBounds>,
    ) -> Result<(), RenderError> {
        if depth > 16 {
            return Err(RenderError::ResourceLimit);
        }
        for object in objects {
            *remaining = remaining.checked_sub(1).ok_or(RenderError::ResourceLimit)?;
            if let Some(form) = object.as_x_object_form_object() {
                let matrix = form.matrix().map_err(|_| RenderError::Page)?;
                self.collect(form.iter(), matrix * transform, depth + 1, remaining, result)?;
                continue;
            }
            let kind = if let Some(image) = object.as_image_object() {
                let width = image.width().map_err(|_| RenderError::Page)?;
                let height = image.height().map_err(|_| RenderError::Page)?;
                if !(1..=65_536).contains(&width)
                    || !(1..=65_536).contains(&height)
                    || i64::from(width) * i64::from(height) > 64 * 1024 * 1024
                {
                    return Err(RenderError::ImageTooLarge);
                }
                ObjectKind::Image
            } else if object.as_path_object().is_some() {
                ObjectKind::Path
            } else {
                continue;
            };
            let bounds = object.bounds().map_err(|_| RenderError::Page)?.to_rect();
            if let Some(rect) = self.rect(bounds.transform(transform)) {
                result.push(ObjectBounds { kind, rect });
            }
        }
        Ok(())
    }

    pub fn render(&self, request: Tile) -> Result<(Reply, Vec<u8>), RenderError> {
        let (full, tile) = request.layout(&self.info)?;
        self.objects()?;
        // PDFium rounds glyphs whose origin falls outside the destination
        // differently. Include a small leading gutter, then discard it.
        let left = tile.x.min(32);
        let top = tile.y.min(32);
        let width = tile.width + left;
        let height = tile.height + top;
        let mut bitmap = PdfBitmap::empty(width as i32, height as i32, PdfBitmapFormat::BGRA)
            .map_err(|_| RenderError::ResourceLimit)?;
        // The default white paper underneath the page gives opaque BGRA.
        // set_origin preserves form rendering, unlike a clipping transform.
        let config = PdfRenderConfig::new()
            .set_fixed_size(full.width as i32, full.height as i32)
            .set_origin(left as i32 - tile.x as i32, top as i32 - tile.y as i32)
            .set_reverse_byte_order(false)
            .limit_render_image_cache_size(true);
        self.page
            .render_into_bitmap_with_config(&mut bitmap, &config)
            .map_err(|_| RenderError::Page)?;
        let mut bytes = bitmap.as_raw_bytes();
        let stride = width as usize * 4;
        if bytes.len() != height as usize * stride {
            return Err(RenderError::Page);
        }
        if left != 0 || top != 0 {
            let row_bytes = tile.width as usize * 4;
            for row in 0..tile.height as usize {
                let start = (row + top as usize) * stride + left as usize * 4;
                bytes.copy_within(start..start + row_bytes, row * row_bytes);
            }
            bytes.truncate(tile.height as usize * row_bytes);
        }
        Ok((Reply::Pixels(tile), bytes))
    }
}

fn turn(degrees: u16) -> PdfPageRenderRotation {
    match degrees {
        90 => PdfPageRenderRotation::Degrees90,
        180 => PdfPageRenderRotation::Degrees180,
        270 => PdfPageRenderRotation::Degrees270,
        _ => PdfPageRenderRotation::None,
    }
}

fn neighbors(a: PreviewRect, b: PreviewRect, size: i32, sideways: bool) -> bool {
    let dx = (a.left - b.right).max(b.left - a.right);
    let dy = (a.top - b.bottom).max(b.top - a.bottom);
    if sideways {
        dx < 0 && dy <= size
    } else {
        dy < 0 && dx <= size
    }
}

pub(super) fn outline(document: &PdfDocument) -> Result<Vec<Bookmark>, RenderError> {
    use PdfDestinationViewSettings::*;
    let mut levels = std::collections::HashMap::new();
    let mut result = Vec::new();
    for (i, bookmark) in document.bookmarks().iter().enumerate() {
        if i >= MAX_OUTLINE {
            return Err(RenderError::ResourceLimit);
        }
        let level = bookmark.parent().and_then(|p| levels.get(&p)).map_or(0, |n| n + 1);
        if let Some(dest) = bookmark.destination()
            && let Ok(index) = dest.page_index()
            && index >= 0
            && let Ok(page) = Page::load(document, index as u32 + 1)
            && let Some(title) = bookmark.title()
        {
            let (x, y) = match dest.view_settings() {
                Ok(SpecificCoordinatesAndZoom(x, y, _)) => (x, y),
                Ok(FitPageHorizontallyToWindow(y) | FitBoundsHorizontallyToWindow(y)) => (None, y),
                Ok(FitPageVerticallyToWindow(x) | FitBoundsVerticallyToWindow(x)) => (x, None),
                Ok(FitPageToRectangle(rect)) => (Some(rect.left()), Some(rect.top())),
                _ => (None, None),
            };
            let y = if x.is_none() && y.is_none() {
                0
            } else {
                page.point(x.unwrap_or(page.crop.left()), y.unwrap_or(page.crop.top()))
                    .1
            };
            let title = title.chars().filter(|c| !c.is_control()).take(256).collect();
            result.push(Bookmark {
                level,
                title,
                place: PreviewPlace {
                    page: page.info.page,
                    y,
                },
            });
        }
        levels.insert(bookmark, level);
    }
    Ok(result)
}

fn scalar(ch: &PdfPageTextChar) -> char {
    ch.unicode_char()
        .filter(|&c| c != '\0')
        .unwrap_or(char::REPLACEMENT_CHARACTER)
}
