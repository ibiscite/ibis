//! Follow hyperlinks encoded in an Office file's XML to their literal targets.
//! Unused Word relationships and internal anchors carry no web target.
use super::{Kind, Part, Refusal, archive::Archive, docx, xml};
use crate::document::DirectLinks;
use quick_xml::events::Event;
use std::collections::BTreeSet;

pub(super) fn read(archive: &mut Archive<'_>, kind: Kind, links: &mut DirectLinks) -> Result<(), Refusal> {
    match kind {
        Kind::Docx => {
            let stories = archive
                .names()
                .filter(|name| *name == docx::BODY || matches!(docx::story_part(name), Some(Part::Note | Part::Header)))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            for story in stories {
                word_links(archive, &story, links)?;
            }
        }
        Kind::Odt => {
            for path in ["content.xml", "styles.xml"] {
                if let Some(content) = archive.text(path)? {
                    elements(&content, |element| {
                        if element.name().as_ref() == "text:a"
                            && let Some(url) = xml::attribute(element, b"xlink:href")?
                        {
                            links.url(&url)?;
                        }
                        Ok(())
                    })?;
                }
            }
        }
    }
    Ok(())
}

fn word_links(archive: &mut Archive<'_>, story: &str, links: &mut DirectLinks) -> Result<(), Refusal> {
    let Some(file) = story.strip_prefix("word/") else {
        return Ok(());
    };
    let Some(relationships) = archive.text(&format!("word/_rels/{file}.rels"))? else {
        return Ok(());
    };
    let Some(content) = archive.text(story)? else {
        return Ok(());
    };
    let mut used = BTreeSet::new();
    elements(&content, |element| {
        if element.name().as_ref() == "w:hyperlink"
            && let Some(id) = xml::attribute(element, b"r:id")?
        {
            used.insert(id);
        }
        Ok(())
    })?;
    elements(&relationships, |element| {
        if element.local_name().as_ref() == "Relationship"
            && xml::attribute(element, b"Id")?.is_some_and(|id| used.contains(&id))
            && xml::attribute(element, b"Type")?.is_some_and(|kind| kind.ends_with("/hyperlink"))
            && xml::attribute(element, b"TargetMode")?.as_deref() == Some("External")
            && let Some(url) = xml::attribute(element, b"Target")?
        {
            links.url(&url)?;
        }
        Ok(())
    })
}

fn elements(
    content: &str,
    mut inspect: impl FnMut(&quick_xml::events::BytesStart<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    let mut events = xml::Events::new(content);
    loop {
        match events.next()? {
            Event::Start(element) | Event::Empty(element) => inspect(&element)?,
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}
