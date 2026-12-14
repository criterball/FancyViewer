//! IPTC (the IPTC-NAA Information Interchange Model, record 2 "application"), as stored by Photoshop and
//! many news and archive tools: in a JPEG it sits in an APP13 "Photoshop 3.0" segment, inside an image
//! resource block "8BIM" with the id 0x0404. Each dataset is 0x1C, record, number, a length and the data.

const MAX_DATASETS: usize = 2000;

/// The IIM bytes from a Photoshop image-resource block (the part after "Photoshop 3.0\0" in APP13).
pub fn from_photoshop(irb: &[u8]) -> Option<&[u8]> {
    let mut i = 0usize;
    for _ in 0..1000 {
        if irb.get(i..i + 4)? != b"8BIM" {
            return None;
        }
        let id = u16::from_be_bytes(irb.get(i + 4..i + 6)?.try_into().ok()?);
        // A Pascal string (length byte + text), padded so the whole is even.
        let name_len = *irb.get(i + 6)? as usize;
        let mut j = i + 6 + 1 + name_len;
        if (1 + name_len) % 2 == 1 {
            j += 1;
        }
        let size = u32::from_be_bytes(irb.get(j..j + 4)?.try_into().ok()?) as usize;
        let data = irb.get(j + 4..(j + 4).checked_add(size)?)?;
        if id == 0x0404 {
            return Some(data);
        }
        i = j + 4 + size + size % 2;
    }
    None
}

fn name(dataset: u8) -> Option<&'static str> {
    Some(match dataset {
        5 => "ObjectName",
        7 => "EditStatus",
        10 => "Urgency",
        15 => "Category",
        20 => "SupplementalCategories",
        25 => "Keywords",
        40 => "SpecialInstructions",
        55 => "DateCreated",
        60 => "TimeCreated",
        80 => "By-line",
        85 => "By-lineTitle",
        90 => "City",
        92 => "Sub-location",
        95 => "Province-State",
        100 => "Country-PrimaryLocationCode",
        101 => "Country-PrimaryLocationName",
        103 => "OriginalTransmissionReference",
        105 => "Headline",
        110 => "Credit",
        115 => "Source",
        116 => "CopyrightNotice",
        118 => "Contact",
        120 => "Caption-Abstract",
        122 => "Writer-Editor",
        _ => return None,
    })
}

/// (name, value) for the record-2 datasets we know; repeated ones (keywords) joined with "; ".
pub fn read(iim: &[u8]) -> Vec<(String, String)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    let mut i = 0usize;
    for _ in 0..MAX_DATASETS {
        let Some(&0x1C) = iim.get(i) else { break };
        let (Some(&rec), Some(&ds), Some(l)) = (iim.get(i + 1), iim.get(i + 2), iim.get(i + 3..i + 5)) else { break };
        let len = u16::from_be_bytes([l[0], l[1]]) as usize;
        if len & 0x8000 != 0 {
            break; // extended lengths are only used for big binary data: stop here
        }
        let Some(data) = iim.get(i + 5..i + 5 + len) else { break };
        i += 5 + len;
        if rec != 2 {
            continue;
        }
        let Some(n) = name(ds) else { continue };
        // Most files are UTF-8 today; older ones Latin-1.
        let text = match std::str::from_utf8(data) {
            Ok(s) => s.to_string(),
            Err(_) => data.iter().map(|&c| c as char).collect(),
        };
        let text = text.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
        if text.is_empty() {
            continue;
        }
        match out.iter_mut().find(|(k, _)| k == n) {
            Some((_, v)) => v.push(text),
            None => out.push((n.to_string(), vec![text])),
        }
    }
    out.into_iter().map(|(k, v)| (k, v.join("; "))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ds(n: u8, s: &str) -> Vec<u8> {
        let mut v = vec![0x1C, 2, n];
        v.extend((s.len() as u16).to_be_bytes());
        v.extend(s.as_bytes());
        v
    }

    #[test]
    fn keywords_and_caption_from_photoshop_block() {
        let iim = [ds(25, "bridge"), ds(25, "river"), ds(120, "A bridge"), ds(80, "A. Person")].concat();
        let mut irb = b"8BIM".to_vec();
        irb.extend(0x0404u16.to_be_bytes());
        irb.extend([0, 0]); // empty name, padded
        irb.extend((iim.len() as u32).to_be_bytes());
        irb.extend(&iim);
        let got = read(from_photoshop(&irb).unwrap());
        assert_eq!(got[0], ("Keywords".into(), "bridge; river".into()));
        assert!(got.contains(&("Caption-Abstract".into(), "A bridge".into())));
        assert!(got.contains(&("By-line".into(), "A. Person".into())));
        assert!(from_photoshop(b"8BIM\x04\x04").is_none());
        assert!(read(&[0x1C, 2, 25, 0xFF]).is_empty());
    }
}
