// SPDX-License-Identifier: LGPL-2.1-or-later
//! NtEnumerateValueKey/order、regshare.c 的 order_again 和 spell_other：值始终按写入次序放。
//! 大键另记名字对应的位置，不再每加一个值都从头找。索引只在内存里，种子、改动树和列举仍读原表。

use super::{same_name, upper, Pending, Status, Value};
use std::hash::{DefaultHasher, Hash, Hasher};

/// 攒够 32 项再建，降到一半以下才撤，免得边界上每次增删都重建。
const FIRST_INDEX: usize = 32;
const END: usize = usize::MAX;

#[derive(Debug)]
pub(super) enum Values {
    Plain(Vec<Value>),
    Indexed(Box<Indexed>),
}

/// 只记下标，不复制名字。每个桶从后往前串，名字仍用 same_name 比。
#[derive(Debug)]
pub(super) struct Indexed {
    rows: Vec<Value>,
    heads: Vec<usize>,
    next: Vec<usize>,
    /// q_regenum.h 的 full、cached：最长值名和最长数据的字节数。只在第一次问过后才维护。
    maxima: Option<(usize, usize)>,
}

fn measure(rows: &[Value]) -> (usize, usize) {
    rows.iter().fold((0, 0), |(name, data), row| (name.max(row.name.len() * 2), data.max(row.data.len())))
}

impl std::ops::Deref for Values {
    type Target = [Value];

    fn deref(&self) -> &[Value] {
        match self {
            Self::Plain(rows) => rows,
            Self::Indexed(table) => &table.rows,
        }
    }
}

fn bucket(name: &[u16], count: usize) -> usize {
    let mut short = [0; 64];
    let mut hasher = DefaultHasher::new();
    // 逐段换大写，长名字也不用再分配。
    for part in name.chunks(short.len()) {
        let folded = &mut short[..part.len()];
        for (out, &unit) in folded.iter_mut().zip(part) {
            *out = upper(unit);
        }
        folded.hash(&mut hasher);
    }
    hasher.finish() as usize % count
}

impl Indexed {
    fn rebuild(&mut self) {
        self.heads = vec![END; self.rows.len().next_power_of_two()];
        self.next = Vec::with_capacity(self.heads.len());
        for (at, row) in self.rows.iter().enumerate() {
            let slot = bucket(&row.name, self.heads.len());
            self.next.push(std::mem::replace(&mut self.heads[slot], at));
        }
    }

    fn remove(&mut self, at: usize) {
        self.rows.remove(at);
        // 最长的那行可能没了。连删时等下次问再一起量。
        self.maxima = None;
        let after = self.next.remove(at);
        // 链上只指向更早写入的位置，after 一定比 at 小或是 END，不用挪。其余在 at 后面的下标减一。
        for link in self.heads.iter_mut().chain(&mut self.next) {
            if *link == at {
                *link = after;
            } else if *link != END && *link > at {
                *link -= 1;
            }
        }
    }
}

impl Values {
    /// ADR 0200：两项可以来自不同的值。在同一把键锁下量，只给已有索引的大表留结果。
    pub(super) fn max_bytes(&mut self) -> (usize, usize) {
        match self {
            Self::Plain(rows) => measure(rows),
            Self::Indexed(table) => *table.maxima.get_or_insert_with(|| measure(&table.rows)),
        }
    }

    pub(super) fn find(&self, name: &[u16]) -> Option<usize> {
        self.search(name, None)
    }

    pub(super) fn has(&self, name: &[u16], kind: u32, data: &[u8]) -> bool {
        self.search(name, Some((kind, data))).is_some()
    }

    #[inline]
    fn search(&self, name: &[u16], expected: Option<(u32, &[u8])>) -> Option<usize> {
        let matches = |v: &Value| {
            same_name(&v.name, name) && expected.is_none_or(|(kind, data)| v.kind == kind && v.data == data)
        };
        let Self::Indexed(table) = self else {
            return self.iter().position(matches);
        };
        if self.first().is_some_and(matches) {
            return Some(0);
        }
        let mut at = table.heads[bucket(name, table.heads.len())];
        let mut found = None;
        while at != END {
            // 坏树里若有重名，照原来从头找的结果。
            if matches(&table.rows[at]) {
                found = Some(at);
            }
            at = table.next[at];
        }
        found
    }

    pub(super) fn named(&self, name: &[u16]) -> Option<&Value> {
        match self {
            Self::Plain(rows) => rows.iter().find(|row| same_name(&row.name, name)),
            Self::Indexed(table) => self.find(name).and_then(|at| table.rows.get(at)),
        }
    }

    pub(super) fn clear(&mut self) {
        match self {
            Self::Plain(rows) => rows.clear(),
            Self::Indexed(table) => {
                table.rows.clear();
                *self = Self::Plain(std::mem::take(&mut table.rows));
            }
        }
    }

    pub(super) fn push(&mut self, value: Value) {
        match self {
            Self::Plain(rows) => {
                rows.push(value);
                if rows.len() >= FIRST_INDEX {
                    let mut table = Box::new(Indexed {
                        rows: std::mem::take(rows),
                        heads: Vec::new(),
                        next: Vec::new(),
                        maxima: None,
                    });
                    table.rebuild();
                    *self = Self::Indexed(table);
                }
            }
            Self::Indexed(table) => {
                let at = table.rows.len();
                let slot = bucket(&value.name, table.heads.len());
                if let Some((name, data)) = &mut table.maxima {
                    *name = (*name).max(value.name.len() * 2);
                    *data = (*data).max(value.data.len());
                }
                table.rows.push(value);
                if at == table.heads.len() {
                    table.rebuild();
                } else {
                    table.next.push(std::mem::replace(&mut table.heads[slot], at));
                }
            }
        }
    }

    /// regshare.c 的 spell_other：同名只改种类和数据，原名不动，索引也不用改。
    pub(super) fn put(&mut self, value: Value) -> bool {
        self.put_pending(value, Pending::Local).unwrap_or(false)
    }

    /// ADR 0318：查完位置才写账，写不全时连索引和原名也不动。
    pub(super) fn put_pending(&mut self, value: Value, pending: Pending<'_>) -> Result<bool, Status> {
        let Some(at) = self.find(&value.name) else {
            pending.write()?;
            self.push(value);
            return Ok(true);
        };
        let old = &self[at];
        if old.kind == value.kind && old.data == value.data {
            // regshare.c 的 hears_same_value、ADR 0318 第 4 条：回放已有记录只补出处，
            // 不换名字、改时间或通知。尚未记账的同值写入仍什么都不做。
            if value.recorded && !old.recorded && matches!(pending, Pending::Local) {
                match self {
                    Self::Plain(rows) => rows[at].recorded = true,
                    Self::Indexed(table) => table.rows[at].recorded = true,
                }
            }
            return Ok(false);
        }
        pending.write()?;
        // regshare.c 的 spell_other：原名不变。只有缩短原先最长的数据才可能要重算。
        let old = match self {
            Self::Plain(rows) => &mut rows[at],
            Self::Indexed(table) => {
                let old = &mut table.rows[at];
                if let Some((_, max)) = &mut table.maxima {
                    if old.data.len() == *max && value.data.len() < *max {
                        table.maxima = None;
                    } else {
                        *max = (*max).max(value.data.len());
                    }
                }
                old
            }
        };
        (old.kind, old.data, old.recorded) = (value.kind, value.data, value.recorded);
        Ok(true)
    }

    pub(super) fn remove(&mut self, at: usize) {
        match self {
            Self::Plain(rows) => {
                rows.remove(at);
            }
            Self::Indexed(table) => {
                table.remove(at);
                if table.rows.len() < FIRST_INDEX / 2 {
                    *self = Self::Plain(std::mem::take(&mut table.rows));
                } else if table.rows.len() < table.heads.len() / 4 {
                    table.rebuild();
                }
            }
        }
    }

    pub(super) fn remove_name(&mut self, name: &[u16]) {
        while let Some(at) = self.find(name) {
            self.remove(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NtEnumerateValueKey/order：故意让一串不同的值名落进同一桶，分别抽走中间、最早和最后的值。
    #[test]
    fn collisions_and_resize() {
        let mut groups = vec![Vec::new(); FIRST_INDEX];
        for i in 0..=FIRST_INDEX * 4 {
            let name: Vec<_> = format!("v{i}").encode_utf16().collect();
            groups[bucket(&name, FIRST_INDEX)].push(name);
        }
        // 至少一桶有五个名字。前面放默认值，让它们都走索引。
        let chain = groups.iter().find(|part| part.len() >= 5).unwrap();
        let mut rows = Values::Plain(Vec::new());
        rows.push(Value { recorded: false, name: vec![], kind: 3, data: vec![] });
        for name in &chain[..5] {
            rows.push(Value { recorded: false, name: name.clone(), kind: 3, data: vec![] });
        }
        for i in 6..FIRST_INDEX {
            rows.push(Value { recorded: false, name: vec![i as u16], kind: 3, data: vec![] });
        }
        for at in [3, 1, 3] {
            rows.remove(at);
            for (index, row) in rows.iter().enumerate() {
                assert_eq!(rows.find(&row.name), Some(index));
            }
        }
        // 用十进制序号。直接拿连续码点会遇上大小写同名（例如 1040、1072）。
        while rows.len() < 512 {
            let name = rows.len().to_string().encode_utf16().collect();
            rows.push(Value { recorded: false, name, kind: 3, data: vec![] });
        }
        if let Values::Indexed(table) = &rows {
            let extra = size_of::<Indexed>() + (table.heads.capacity() + table.next.capacity()) * size_of::<usize>();
            println!("512 项，索引多 {extra} 字节");
        }
        while rows.len() > 15 {
            rows.remove(rows.len() / 2);
            for (index, row) in rows.iter().enumerate() {
                assert_eq!(rows.find(&row.name), Some(index));
            }
        }
        assert!(matches!(rows, Values::Plain(_)));
    }
}
