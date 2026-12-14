//! XMP (Adobe's Extensible Metadata Platform, ISO 16684-1): RDF/XML with properties as attributes or
//! elements of `rdf:Description`; lists are `rdf:Bag` / `rdf:Seq` / `rdf:Alt` with `rdf:li` items.
//!
//! Every property becomes one tag in the group `XMP-<prefix>` (XMP-dc, XMP-photoshop …), named after its
//! local name with a capital first letter ("dc:title" → Title), lists joined with "; ". Bounded: at most
//! 4 MB of XML, 200 000 parser events and 2 000 properties. quick-xml never fetches external entities.

use quick_xml::XmlVersion;
use quick_xml::events::Event;

const MAX_XML: usize = 4 << 20;
const MAX_EVENTS: usize = 200_000;
const MAX_TAGS: usize = 2000;
const MAX_TEXT: usize = 4000;

/// (group, name, value) in the order found.
pub fn read(xml: &[u8]) -> Vec<(String, String, String)> {
    let xml = &xml[..xml.len().min(MAX_XML)];
    let mut out: Vec<(String, String, Vec<String>)> = Vec::new();
    let add = |out: &mut Vec<(String, String, Vec<String>)>, qname: &str, text: String| {
        let text = text.trim().to_string();
        if text.is_empty() || out.len() >= MAX_TAGS {
            return;
        }
        let (group, name) = group_and_name(qname);
        let text: String = text.chars().take(MAX_TEXT).collect();
        match out.iter_mut().find(|(g, n, _)| *g == group && *n == name) {
            Some((_, _, v)) if !v.contains(&text) => v.push(text),
            Some(_) => {}
            None => out.push((group, name, vec![text])),
        }
    };
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut buf = Vec::new();
    // Open elements, by qualified name.
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    for _ in 0..MAX_EVENTS {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                attrs(&e, &mut |k, v| add(&mut out, k, v));
                stack.push(name);
                text.clear();
            }
            Ok(Event::Empty(e)) => attrs(&e, &mut |k, v| add(&mut out, k, v)),
            Ok(Event::Text(t)) => {
                // Entities come as their own events (GeneralRef), so the text needs no unescaping.
                text.push_str(&t.xml_content(XmlVersion::Implicit1_0));
            }
            Ok(Event::CData(t)) => text.push_str(&t),
            Ok(Event::GeneralRef(r)) => {
                if let Ok(Some(c)) = r.resolve_char_ref() {
                    text.push(c);
                } else if let Some(s) = quick_xml::escape::resolve_predefined_entity(&r.clone().into_inner()) {
                    text.push_str(s);
                }
            }
            Ok(Event::End(_)) => {
                let closed = stack.pop().unwrap_or_default();
                if !text.trim().is_empty() {
                    // The property is the nearest open element that is not RDF syntax.
                    let prop = if is_rdf(&closed) {
                        stack.iter().rev().find(|n| !is_rdf(n) && !n.starts_with("x:")).cloned()
                    } else {
                        Some(closed)
                    };
                    if let Some(p) = prop {
                        add(&mut out, &p, std::mem::take(&mut text));
                    }
                }
                text.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out.into_iter().map(|(g, n, v)| (g, n, v.join("; "))).collect()
}

fn is_rdf(qname: &str) -> bool {
    qname.starts_with("rdf:")
}

/// Properties written as attributes; namespace declarations and RDF / XML syntax are skipped.
fn attrs(e: &quick_xml::events::BytesStart, f: &mut dyn FnMut(&str, String)) {
    for a in e.attributes().flatten() {
        let k = a.key.as_ref().to_string();
        if k.starts_with("xmlns")
            || k.starts_with("rdf:")
            || k.starts_with("xml:")
            || k.starts_with("x:")
            || !k.contains(':')
        {
            continue;
        }
        let v = a.normalized_value(XmlVersion::Implicit1_0).map(|c| c.into_owned()).unwrap_or_default();
        f(&k, v);
    }
}

fn group_and_name(qname: &str) -> (String, String) {
    let (prefix, local) = qname.split_once(':').unwrap_or(("", qname));
    let mut name = String::with_capacity(local.len());
    let mut c = local.chars();
    if let Some(first) = c.next() {
        name.extend(first.to_uppercase());
        name.extend(c);
    }
    (format!("XMP-{prefix}"), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_elements_and_lists() {
        let x =
            br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
          <rdf:Description rdf:about="" xmp:Rating="4" photoshop:City="Lyon">
            <dc:title><rdf:Alt><rdf:li xml:lang="x-default">Bridge &amp; river</rdf:li></rdf:Alt></dc:title>
            <dc:subject><rdf:Bag><rdf:li>bridge</rdf:li><rdf:li>river</rdf:li></rdf:Bag></dc:subject>
            <dc:creator><rdf:Seq><rdf:li>A. Person</rdf:li></rdf:Seq></dc:creator>
            <xmp:CreateDate>2020-01-02T03:04:05</xmp:CreateDate>
          </rdf:Description></rdf:RDF></x:xmpmeta>"#;
        let t = read(x);
        let get = |g: &str, n: &str| t.iter().find(|x| x.0 == g && x.1 == n).map(|x| x.2.clone());
        assert_eq!(get("XMP-xmp", "Rating").as_deref(), Some("4"));
        assert_eq!(get("XMP-photoshop", "City").as_deref(), Some("Lyon"));
        assert_eq!(get("XMP-dc", "Title").as_deref(), Some("Bridge & river"));
        assert_eq!(get("XMP-dc", "Subject").as_deref(), Some("bridge; river"));
        assert_eq!(get("XMP-dc", "Creator").as_deref(), Some("A. Person"));
        assert_eq!(get("XMP-xmp", "CreateDate").as_deref(), Some("2020-01-02T03:04:05"));
        assert!(read(b"<<<not xml").is_empty());
        assert!(read(b"").is_empty());
    }
}
