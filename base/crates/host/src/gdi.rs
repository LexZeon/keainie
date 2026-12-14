// SPDX-License-Identifier: LGPL-2.1-or-later
//! 进程的 GDI 对象表（ADR 0224）：程序内存里的那张表（布局是 Wine 的，[`crate::wine`]）和底座记着的每项是什么对象。
//! 现在只有库存对象和系统颜色画刷：都是删不掉的（删答成功、什么都不变，Window/stock_delete、syscolor_delete）。

use std::collections::BTreeMap;

use base_nt::gdi::{self, Object};

use crate::wine;

/// 要写进程序内存的一项：在哪、24 个字节
pub type Write = (u64, [u8; 24]);

pub struct Table {
    /// 表在程序内存里的地址
    at: u64,
    /// 用着的项：第几项 → Unique、对象
    objects: BTreeMap<u32, (u16, Object)>,
    /// 下一个空着的项（库存对象后面接着放）
    next: u32,
    /// 系统颜色画刷：第几号 → 句柄（第一次要时放进表，之后一直是这个）
    sys_brushes: BTreeMap<i32, u32>,
}

impl Table {
    /// 表在 `at`（全是 0，就是全空着）：放好库存对象，答要写的那些项
    pub fn new(at: u64) -> (Table, Vec<Write>) {
        let mut table = Table { at, objects: BTreeMap::new(), next: 0, sys_brushes: BTreeMap::new() };
        let stock = (0..wine::DEFAULT_BITMAP_STOCK)
            .filter_map(|n| Some((n, gdi::stock(n)?)))
            .chain([(wine::DEFAULT_BITMAP_STOCK, gdi::DEFAULT_BITMAP)]);
        let writes = stock.filter_map(|(n, object)| table.put(wine::FIRST_GDI_HANDLE + n, object, true)).collect();
        table.next = wine::FIRST_GDI_HANDLE + wine::DEFAULT_BITMAP_STOCK + 1;
        (table, writes)
    }

    fn put(&mut self, slot: u32, object: Object, stock: bool) -> Option<Write> {
        let unique = wine::gdi_unique(object.kind(), stock)?;
        self.objects.insert(slot, (unique, object));
        Some((self.at + u64::from(slot) * wine::GDI_ENTRY_SIZE, wine::gdi_entry(unique)))
    }

    /// 句柄是哪个对象：照 gdi32 的认法（Wine 的 handle_entry），高 16 位是 0 或者和这一项的 Unique 一样
    pub fn find(&self, handle: u32) -> Option<Object> {
        let (unique, object) = self.objects.get(&(handle & 0xffff))?;
        let high = (handle >> 16) as u16;
        (high == 0 || high == *unique).then_some(*object)
    }

    /// 第 `index` 号系统颜色的画刷：答句柄和要写的那一项（第一次要时才有）；超范围的、表满了的答 None
    pub fn sys_color_brush(&mut self, index: i32) -> Option<(u32, Option<Write>)> {
        if let Some(&handle) = self.sys_brushes.get(&index) {
            return Some((handle, None));
        }
        let object = gdi::sys_color_brush(index)?;
        let slot = self.next;
        if u64::from(slot) >= wine::GDI_HANDLE_COUNT {
            return None;
        }
        let write = self.put(slot, object, false)?;
        self.next += 1;
        let handle = wine::gdi_handle(slot, self.objects[&slot].0);
        self.sys_brushes.insert(index, handle);
        Some((handle, Some(write)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_are_found_with_or_without_the_high_word() {
        let (table, writes) = Table::new(0x1_0000);
        assert_eq!(writes.len(), 20, "0～19 去掉 9，加默认位图");
        let white = wine::gdi_handle(wine::FIRST_GDI_HANDLE, wine::gdi_unique(gdi::OBJ_BRUSH, true).unwrap());
        assert_eq!(table.find(white), gdi::stock(0));
        assert_eq!(table.find(white & 0xffff), gdi::stock(0));
        assert_eq!(table.find(white ^ 0x0100_0000), None, "别的一代");
        assert_eq!(table.find(wine::FIRST_GDI_HANDLE + 9), None);
        assert_eq!(writes[0].0, 0x1_0000 + 32 * 24);
    }
}
