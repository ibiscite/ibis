// SPDX-License-Identifier: MIT
export const MAX_TRANSFER_BYTES = 512 * 1024;

const WORD = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const DATA = "urn:ibiscite:word-citations:1";
const PKG = "http://schemas.microsoft.com/office/2006/xmlPackage";
const REL = "http://schemas.openxmlformats.org/package/2006/relationships";
const DOCUMENT_REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const MAIN = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const BIBLIOGRAPHY = "ibis:bibliography";
const elements = new Set([
  "body", "p", "pPr", "ind", "sdt", "sdtPr", "sdtContent", "id", "tag",
  "r", "rPr", "b", "bCs", "i", "iCs", "smallCaps", "u", "vertAlign", "tab", "t",
]);

function invalidFile() {
  return new Error("Choose a citation file created by the Ibis Word prototype.");
}

function rootOf(xml, { DOMParser }) {
  if (typeof xml !== "string" || /<!DOCTYPE/i.test(xml)) throw invalidFile();
  const parsed = new DOMParser().parseFromString(xml, "text/xml");
  if (parsed.getElementsByTagName("parsererror").length) throw invalidFile();
  return parsed.documentElement;
}

function allowedAttribute(attribute) {
  if (attribute.namespaceURI === "http://www.w3.org/2000/xmlns/") {
    return attribute.value === WORD;
  }
  if (attribute.namespaceURI === "http://www.w3.org/XML/1998/namespace") {
    return attribute.localName === "space" && attribute.value === "preserve";
  }
  return attribute.namespaceURI === WORD && ["val", "left", "hanging"].includes(attribute.localName);
}

function controlTag(control) {
  if (control?.localName !== "sdt") throw invalidFile();
  const [properties, content, extra] = control.children;
  if (extra || properties?.localName !== "sdtPr" || content?.localName !== "sdtContent") {
    throw invalidFile();
  }
  const tags = properties.getElementsByTagNameNS(WORD, "tag");
  if (tags.length !== 1 || !content.children.length) throw invalidFile();
  return tags[0].getAttributeNS(WORD, "val");
}

function flatPackage(body) {
  return '<pkg:package xmlns:pkg="' + PKG + '">'
    + '<pkg:part pkg:name="/_rels/.rels" pkg:contentType="application/vnd.openxmlformats-package.relationships+xml">'
    + '<pkg:xmlData><Relationships xmlns="' + REL + '"><Relationship Id="rId1" Type="' + DOCUMENT_REL
    + '" Target="word/document.xml"/></Relationships></pkg:xmlData></pkg:part>'
    + '<pkg:part pkg:name="/word/document.xml" pkg:contentType="' + MAIN + '"><pkg:xmlData>'
    + '<w:document xmlns:w="' + WORD + '">' + body + '</w:document>'
    + '</pkg:xmlData></pkg:part></pkg:package>';
}

export function readTransfer(text, dom = globalThis) {
  if (new TextEncoder().encode(text).length > MAX_TRANSFER_BYTES) throw invalidFile();
  let transfer;
  try {
    transfer = JSON.parse(text);
  } catch {
    throw invalidFile();
  }
  if (transfer?.version !== 1) throw invalidFile();
  const body = rootOf(transfer.body, dom);
  if (body.localName !== "body") throw invalidFile();
  // Only citation and bibliography markup enters Word. This bundle has no
  // relationship, field, object, image, or application markup from its source.
  for (const element of [body, ...body.getElementsByTagName("*")]) {
    if (element.namespaceURI !== WORD || !elements.has(element.localName) ||
        !Array.from(element.attributes).every(allowedAttribute) ||
        Array.from(element.childNodes).some((node) => node.nodeType !== 1 &&
          (node.nodeType !== 3 || (element.localName !== "t" && node.textContent.trim())))) {
      throw invalidFile();
    }
  }
  const [paragraph, bibliography, extra] = body.children;
  if (extra || paragraph?.localName !== "p" || paragraph.children.length !== 1 ||
      body.getElementsByTagNameNS(WORD, "sdt").length !== 2 ||
      controlTag(bibliography) !== BIBLIOGRAPHY) throw invalidFile();
  const tag = controlTag(paragraph.firstElementChild);
  if (!/^ibis:cite:[A-Za-z0-9-]{1,48}$/.test(tag)) throw invalidFile();

  const metadata = rootOf(transfer.data, dom);
  if (metadata.namespaceURI !== DATA || metadata.localName !== "citations" ||
      metadata.childNodes.length) throw invalidFile();
  let state;
  try {
    state = JSON.parse(metadata.getAttribute("json"));
  } catch {
    throw invalidFile();
  }
  const occurrence = tag.slice("ibis:cite:".length);
  const citations = state?.citations;
  const references = state?.references;
  if (state?.style !== "apa" || !citations || Object.keys(citations).length !== 1 ||
      !Object.hasOwn(citations, occurrence) || !references || Object.keys(references).length !== 1) throw invalidFile();
  const reference = citations[occurrence]?.reference;
  if (typeof reference !== "string" || !/^[a-f0-9]{64}$/.test(reference) ||
      !Object.hasOwn(references, reference)) throw invalidFile();

  const serializer = new dom.XMLSerializer();
  return {
    tag,
    ooxml: flatPackage(serializer.serializeToString(body)),
    data: serializer.serializeToString(metadata),
  };
}

export async function insertCitation(word, transfer) {
  await word.run(async (context) => {
    const { document } = context;
    const { body, contentControls, customXmlParts } = document;
    const selection = document.getSelection();
    const location = selection.parentBody;
    const existing = customXmlParts.getByNamespace(DATA).getCount();
    body.load("text");
    contentControls.load("items");
    selection.load("isEmpty");
    location.load("type");
    await context.sync();

    if (existing.value || contentControls.items.length || body.text.trim() ||
        !selection.isEmpty || !["MainDoc", "Section"].includes(location.type)) {
      throw new Error("Place the cursor in the main body of a blank disposable Word document.");
    }

    const inserted = selection.insertOoxml(transfer.ooxml, "Replace");
    let part;
    try {
      await context.sync();
      const citation = contentControls.getByTag(transfer.tag);
      const bibliography = contentControls.getByTag(BIBLIOGRAPHY);
      citation.load("items");
      bibliography.load("items");
      await context.sync();
      if (citation.items.length !== 1 || bibliography.items.length !== 1) {
        throw new Error("Word did not retain both content controls.");
      }
      part = customXmlParts.add(transfer.data);
      await context.sync();
    } catch (cause) {
      try {
        inserted.delete();
        await context.sync();
        if (part) {
          part.delete();
          await context.sync();
        }
      } catch {
        throw new Error("Word could not finish or undo the insertion. Discard this disposable copy.", { cause });
      }
      throw new Error("Word could not finish the editable insertion.", { cause });
    }
  });
}
