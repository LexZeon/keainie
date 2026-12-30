// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0318：流水账和改动树共用的字段。数是小端，串的前四字节是字节数，名字是 UTF-16。
//! 种子（ADR 0262）另有摆法，名字前面是两个字节的单元数。

pub(super) struct Rest<'a> {
    pub bytes: &'a [u8],
    pub at: usize,
}

impl<'a> Rest<'a> {
    pub fn take(&mut self, size: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(size)?;
        let taken = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }
    pub fn number(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    pub fn time(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    pub fn data(&mut self) -> Option<&'a [u8]> {
        let size = self.number()? as usize;
        self.take(size)
    }
    pub fn text(&mut self) -> Option<Vec<u16>> {
        Some(self.data()?.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect())
    }
}

pub(super) fn put_number(out: &mut Vec<u8>, number: usize) {
    out.extend_from_slice(&(number as u32).to_le_bytes());
}

pub(super) fn put(out: &mut Vec<u8>, data: &[u8]) {
    put_number(out, data.len());
    out.extend_from_slice(data);
}

pub(super) fn put_text(out: &mut Vec<u8>, text: &[u16]) {
    put_number(out, text.len() * 2);
    super::append_name(out, text);
}
