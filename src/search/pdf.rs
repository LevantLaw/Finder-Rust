//! 极简 PDF 正文提取：解压 FlateDecode 流后收集 Tj/TJ 字符串，够搜索索引使用；
//! 复杂字体（CID/ToUnicode）与加密 PDF 暂不处理，留给后续 Swift PDFKit 桥。

use std::io::Read;

use flate2::read::ZlibDecoder;

const MAX_PDF_BYTES: usize = 8 * 1024 * 1024;
const MAX_TEXT_CHARS: usize = 64 * 1024;

/// 从 PDF 字节里提取可读文本，按出现顺序拼接。
pub fn extract_pdf_text(data: &[u8]) -> String {
    let data = &data[..data.len().min(MAX_PDF_BYTES)];
    let mut out = String::new();
    let mut cursor = 0;
    while let Some(pos) = find(data, b"stream", cursor) {
        let mut start = pos + 6;
        if data.get(start) == Some(&b'\r') {
            start += 1;
        }
        if data.get(start) == Some(&b'\n') {
            start += 1;
        }
        let Some(end_rel) = find(&data[start..], b"endstream", 0) else {
            break;
        };
        let end = start + end_rel;
        let dict_start = data[..pos]
            .windows(2)
            .rposition(|w| w == b"<<")
            .unwrap_or(0);
        let dict = &data[dict_start..pos];
        let stream = &data[start..end];
        let decoded: Vec<u8> = if contains(dict, b"FlateDecode") {
            let mut buf = Vec::new();
            if ZlibDecoder::new(stream).read_to_end(&mut buf).is_ok() {
                buf
            } else {
                Vec::new()
            }
        } else {
            stream.to_vec()
        };
        if !decoded.is_empty() && looks_like_content_stream(&decoded) {
            extract_from_content(&decoded, &mut out);
        }
        cursor = end + 9;
        if out.chars().count() >= MAX_TEXT_CHARS {
            break;
        }
    }
    let mut result: String = out.chars().take(MAX_TEXT_CHARS).collect();
    while result.ends_with('\n') {
        result.pop();
    }
    result
}

fn looks_like_content_stream(bytes: &[u8]) -> bool {
    contains(bytes, b"Tj") || contains(bytes, b"TJ") || contains(bytes, b"BT")
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= haystack.len() || needle.is_empty() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    find(haystack, needle, 0).is_some()
}

fn extract_from_content(content: &[u8], out: &mut String) {
    let mut i = 0;
    let mut pending: Vec<Vec<u8>> = Vec::new();
    let mut last_was_string = false;
    while i < content.len() {
        let byte = content[i];
        match byte {
            b'(' => {
                let (text, next) = parse_literal_string(content, i);
                pending.push(text);
                last_was_string = true;
                i = next;
                continue;
            }
            b'<' if content.get(i + 1) != Some(&b'<') => {
                let (text, next) = parse_hex_string(content, i);
                pending.push(text);
                last_was_string = true;
                i = next;
                continue;
            }
            b'T' if matches!(content.get(i + 1), Some(b'j' | b'J')) => {
                if !pending.is_empty() {
                    for part in pending.drain(..) {
                        out.push_str(&decode_pdf_string(&part));
                    }
                    out.push('\n');
                }
                i += 2;
                last_was_string = false;
                continue;
            }
            b'T' if matches!(content.get(i + 1), Some(b'd' | b'D' | b'*')) => {
                if !last_was_string {
                    out.push('\n');
                }
                i += 2;
                continue;
            }
            b'\'' | b'"' => {
                if !pending.is_empty() {
                    for part in pending.drain(..) {
                        out.push_str(&decode_pdf_string(&part));
                    }
                    out.push('\n');
                }
                i += 1;
                continue;
            }
            _ => {}
        }
        if !byte.is_ascii_whitespace()
            && byte != b'['
            && byte != b']'
            && byte != b'-'
            && !byte.is_ascii_digit()
            && last_was_string
        {
            // 遇到非数组参数的操作符前先清掉未消费的字符串。
            pending.clear();
            last_was_string = false;
        }
        i += 1;
    }
}

fn parse_literal_string(data: &[u8], start: usize) -> (Vec<u8>, usize) {
    let mut out = Vec::new();
    let mut depth = 1;
    let mut i = start + 1;
    while i < data.len() {
        match data[i] {
            b'\\' => {
                i += 1;
                if i >= data.len() {
                    break;
                }
                match data[i] {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'(' | b')' | b'\\' => out.push(data[i]),
                    b'\r' => {
                        if data.get(i + 1) == Some(&b'\n') {
                            i += 1;
                        }
                    }
                    b'\n' => {}
                    b'0'..=b'7' => {
                        let mut value = 0u16;
                        let mut digits = 0;
                        while digits < 3 && matches!(data.get(i), Some(b'0'..=b'7')) {
                            value = value * 8 + u16::from(data[i] - b'0');
                            i += 1;
                            digits += 1;
                        }
                        out.push(value as u8);
                        continue;
                    }
                    other => out.push(other),
                }
                i += 1;
            }
            b'(' => {
                depth += 1;
                out.push(b'(');
                i += 1;
            }
            b')' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    break;
                }
                out.push(b')');
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    (out, i)
}

fn parse_hex_string(data: &[u8], start: usize) -> (Vec<u8>, usize) {
    let mut digits = Vec::new();
    let mut i = start + 1;
    while i < data.len() && data[i] != b'>' {
        if data[i].is_ascii_hexdigit() {
            digits.push(data[i]);
        }
        i += 1;
    }
    if digits.len() % 2 == 1 {
        digits.push(b'0');
    }
    let out = digits
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let hi = (pair[0] as char).to_digit(16).unwrap_or(0) as u8;
            let lo = (pair[1] as char).to_digit(16).unwrap_or(0) as u8;
            (hi << 4) | lo
        })
        .collect();
    (out, (i + 1).min(data.len()))
}

fn decode_pdf_string(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes(*pair))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}
