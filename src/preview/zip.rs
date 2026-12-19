//! 只读 ZIP 条目提取：支持存储（0）与 deflate（8），足够读取 XMind / MindManager 等压缩包内的 XML/JSON。
//! 不校验 CRC；解析失败时返回 None，由调用方按格式不支持处理。

use std::io::Read;

use flate2::read::DeflateDecoder;

const EOCD_SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const CD_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];

fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

/// 按名字读取 ZIP 里的一个条目（大小写敏感，与压缩包内记录一致）。
pub fn read_zip_entry(data: &[u8], name: &str) -> Option<Vec<u8>> {
    let eocd = find_eocd(data)?;
    let count = u16_at(data, eocd + 10)? as usize;
    let mut cursor = u32_at(data, eocd + 16)? as usize;
    for _ in 0..count {
        if data.get(cursor..cursor + 4)? != CD_SIG {
            return None;
        }
        let method = u16_at(data, cursor + 10)?;
        let compressed = u32_at(data, cursor + 20)? as usize;
        let name_len = u16_at(data, cursor + 28)? as usize;
        let extra_len = u16_at(data, cursor + 30)? as usize;
        let comment_len = u16_at(data, cursor + 32)? as usize;
        let local_offset = u32_at(data, cursor + 42)? as usize;
        let entry_name =
            std::str::from_utf8(data.get(cursor + 46..cursor + 46 + name_len)?).ok()?;
        cursor += 46 + name_len + extra_len + comment_len;
        if entry_name != name {
            continue;
        }
        let local_name_len = u16_at(data, local_offset + 26)? as usize;
        let local_extra_len = u16_at(data, local_offset + 28)? as usize;
        let start = local_offset + 30 + local_name_len + local_extra_len;
        let raw = data.get(start..start + compressed)?;
        return match method {
            0 => Some(raw.to_vec()),
            8 => {
                let mut out = Vec::new();
                DeflateDecoder::new(raw).read_to_end(&mut out).ok()?;
                Some(out)
            }
            _ => None,
        };
    }
    None
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    let start = data.len().saturating_sub(65_557);
    (start..data.len().saturating_sub(3))
        .rev()
        .find(|&i| data[i..i + 4] == EOCD_SIG)
}
