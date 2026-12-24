//! NDEF: the format NFC tags store their content in.
//!
//! A message is a list of records. Each record has a header byte (first/last record flags,
//! short-record flag, ID flag, and the "type name format"), a type such as `U` (link) or
//! `T` (text) or a MIME type, and a payload.

use serde::{Deserialize, Serialize};

pub const TNF_EMPTY: u8 = 0;
pub const TNF_WELL_KNOWN: u8 = 1;
pub const TNF_MIME: u8 = 2;
pub const TNF_ABSOLUTE_URI: u8 = 3;
pub const TNF_EXTERNAL: u8 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub tnf: u8,
    pub kind: Vec<u8>,
    pub id: Vec<u8>,
    pub payload: Vec<u8>,
}

/// Link prefixes the URI record shortens to one byte (NFC Forum URI RTD).
const URI_PREFIXES: [&str; 36] = [
    "",
    "http://www.",
    "https://www.",
    "http://",
    "https://",
    "tel:",
    "mailto:",
    "ftp://anonymous:anonymous@",
    "ftp://ftp.",
    "ftps://",
    "sftp://",
    "smb://",
    "nfs://",
    "ftp://",
    "dav://",
    "news:",
    "telnet://",
    "imap:",
    "rtsp://",
    "urn:",
    "pop:",
    "sip:",
    "sips:",
    "tftp:",
    "btspp://",
    "btl2cap://",
    "btgoep://",
    "tcpobex://",
    "irdaobex://",
    "file://",
    "urn:epc:id:",
    "urn:epc:tag:",
    "urn:epc:pat:",
    "urn:epc:raw:",
    "urn:epc:",
    "urn:nfc:",
];

impl Record {
    pub fn uri(uri: &str) -> Record {
        // Longest matching prefix wins ("https://www." before "https://").
        let (code, rest) = URI_PREFIXES
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, p)| uri.starts_with(*p))
            .max_by_key(|(_, p)| p.len())
            .map(|(i, p)| (i as u8, &uri[p.len()..]))
            .unwrap_or((0, uri));
        let mut payload = vec![code];
        payload.extend_from_slice(rest.as_bytes());
        Record { tnf: TNF_WELL_KNOWN, kind: b"U".to_vec(), id: vec![], payload }
    }

    pub fn text(text: &str, lang: &str) -> Record {
        let lang = if lang.is_empty() || lang.len() > 63 { "en" } else { lang };
        let mut payload = vec![lang.len() as u8];
        payload.extend_from_slice(lang.as_bytes());
        payload.extend_from_slice(text.as_bytes());
        Record { tnf: TNF_WELL_KNOWN, kind: b"T".to_vec(), id: vec![], payload }
    }

    pub fn mime(mime: &str, data: &[u8]) -> Record {
        Record { tnf: TNF_MIME, kind: mime.as_bytes().to_vec(), id: vec![], payload: data.to_vec() }
    }

    /// Android Application Record: opens (or offers to install) an app.
    pub fn android_app(package: &str) -> Record {
        Record { tnf: TNF_EXTERNAL, kind: b"android.com:pkg".to_vec(), id: vec![], payload: package.as_bytes().to_vec() }
    }

    pub fn empty() -> Record {
        Record { tnf: TNF_EMPTY, kind: vec![], id: vec![], payload: vec![] }
    }

    /// The link of a URI record (or absolute-URI record).
    pub fn as_uri(&self) -> Option<String> {
        if self.tnf == TNF_WELL_KNOWN && self.kind == b"U" && !self.payload.is_empty() {
            let prefix = URI_PREFIXES.get(self.payload[0] as usize).copied().unwrap_or("");
            return Some(format!("{prefix}{}", String::from_utf8_lossy(&self.payload[1..])));
        }
        if self.tnf == TNF_ABSOLUTE_URI {
            return Some(String::from_utf8_lossy(&self.kind).into_owned());
        }
        None
    }

    /// (text, language) of a text record.
    pub fn as_text(&self) -> Option<(String, String)> {
        if self.tnf != TNF_WELL_KNOWN || self.kind != b"T" || self.payload.is_empty() {
            return None;
        }
        let status = self.payload[0];
        let lang_len = (status & 0x3f) as usize;
        if 1 + lang_len > self.payload.len() {
            return None;
        }
        let lang = String::from_utf8_lossy(&self.payload[1..1 + lang_len]).into_owned();
        let body = &self.payload[1 + lang_len..];
        let text = if status & 0x80 != 0 {
            // UTF-16 (big-endian unless a byte-order mark says otherwise).
            let mut units: Vec<u16> = body.chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            if units.first() == Some(&0xFFFE) {
                units = units.iter().map(|u| u.swap_bytes()).collect();
            }
            if units.first() == Some(&0xFEFF) {
                units.remove(0);
            }
            String::from_utf16_lossy(&units)
        } else {
            String::from_utf8_lossy(body).into_owned()
        };
        Some((text, lang))
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParseError {
    Truncated,
    Chunked,
}

/// Bytes of an NDEF message (what a tag holds) for these records.
pub fn encode(records: &[Record]) -> Vec<u8> {
    let records: Vec<Record> = if records.is_empty() { vec![Record::empty()] } else { records.to_vec() };
    let mut out = Vec::new();
    let n = records.len();
    for (i, r) in records.iter().enumerate() {
        let short = r.payload.len() < 256;
        let mut h = r.tnf & 0x07;
        if i == 0 {
            h |= 0x80;
        }
        if i == n - 1 {
            h |= 0x40;
        }
        if short {
            h |= 0x10;
        }
        if !r.id.is_empty() {
            h |= 0x08;
        }
        out.push(h);
        out.push(r.kind.len() as u8);
        if short {
            out.push(r.payload.len() as u8);
        } else {
            out.extend_from_slice(&(r.payload.len() as u32).to_be_bytes());
        }
        if !r.id.is_empty() {
            out.push(r.id.len() as u8);
        }
        out.extend_from_slice(&r.kind);
        out.extend_from_slice(&r.id);
        out.extend_from_slice(&r.payload);
    }
    out
}

/// Records of an NDEF message.
pub fn decode(bytes: &[u8]) -> Result<Vec<Record>, ParseError> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let h = bytes[i];
        i += 1;
        if h & 0x20 != 0 {
            return Err(ParseError::Chunked);
        }
        let get = |i: &mut usize, n: usize| -> Result<&[u8], ParseError> {
            let s = bytes.get(*i..*i + n).ok_or(ParseError::Truncated)?;
            *i += n;
            Ok(s)
        };
        let type_len = get(&mut i, 1)?[0] as usize;
        let payload_len = if h & 0x10 != 0 {
            get(&mut i, 1)?[0] as usize
        } else {
            let b = get(&mut i, 4)?;
            u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
        };
        let id_len = if h & 0x08 != 0 { get(&mut i, 1)?[0] as usize } else { 0 };
        let kind = get(&mut i, type_len)?.to_vec();
        let id = get(&mut i, id_len)?.to_vec();
        let payload = get(&mut i, payload_len)?.to_vec();
        out.push(Record { tnf: h & 0x07, kind, id, payload });
        if h & 0x40 != 0 {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_prefixes() {
        let r = Record::uri("https://www.example.com/menu");
        assert_eq!(r.payload[0], 0x02);
        assert_eq!(&r.payload[1..], b"example.com/menu");
        assert_eq!(r.as_uri().unwrap(), "https://www.example.com/menu");
        assert_eq!(Record::uri("https://cafe.example/x").payload[0], 0x04);
        assert_eq!(Record::uri("tel:+6512345678").payload[0], 0x05);
        assert_eq!(Record::uri("geo:1.3,103.8").payload[0], 0x00);
        assert_eq!(Record::uri("geo:1.3,103.8").as_uri().unwrap(), "geo:1.3,103.8");
    }

    #[test]
    fn round_trip() {
        let recs = vec![Record::uri("https://example.com"), Record::text("Hello", "en"), Record::android_app("com.example.app")];
        let bytes = encode(&recs);
        // First record: MB + SR + well-known.
        assert_eq!(bytes[0], 0x91);
        assert_eq!(decode(&bytes).unwrap(), recs);
        let t = decode(&bytes).unwrap()[1].as_text().unwrap();
        assert_eq!(t, ("Hello".to_string(), "en".to_string()));
    }

    #[test]
    fn long_records() {
        let long = "x".repeat(400);
        let recs = vec![Record::text(&long, "en")];
        let bytes = encode(&recs);
        assert_eq!(bytes[0] & 0x10, 0, "not a short record");
        assert_eq!(decode(&bytes).unwrap(), recs);
    }

    #[test]
    fn empty_message() {
        let bytes = encode(&[]);
        assert_eq!(bytes, vec![0xD0, 0x00, 0x00]);
        assert_eq!(decode(&bytes).unwrap(), vec![Record::empty()]);
    }

    #[test]
    fn utf16_text() {
        // status: UTF-16 flag + 2-letter language
        let mut payload = vec![0x82, b'e', b'n', 0xFE, 0xFF];
        for u in "Hi".encode_utf16() {
            payload.extend_from_slice(&u.to_be_bytes());
        }
        let r = Record { tnf: TNF_WELL_KNOWN, kind: b"T".to_vec(), id: vec![], payload };
        assert_eq!(r.as_text().unwrap().0, "Hi");
    }

    #[test]
    fn broken_bytes() {
        assert_eq!(decode(&[0xD1, 0x01]), Err(ParseError::Truncated));
        assert_eq!(decode(&[0xB1, 0x01, 0x05, b'T']), Err(ParseError::Chunked));
    }
}
