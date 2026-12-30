// SPDX-License-Identifier: LGPL-2.1-or-later
//! 进程的 GDI 对象表（ADR 0224）：程序内存里的那张表（布局是 Wine 的，[`crate::wine`]）和底座记着的每项是什么对象。
//! 库存对象和系统颜色画刷删不掉（删答成功、什么都不变，Window/stock_delete、syscolor_delete）；
//! DC、区域（ADR 0277）用完放回，空出来的项下次再用时 Unique 的高字节（第几代）加 1，旧句柄就认不得了。

use std::collections::BTreeMap;

use base_nt::gdi::{self, Object};

use crate::wine;

/// 要写进程序内存的一项：在哪、24 个字节。只能在拿着这张表的锁时写：放了锁再写，别的线程正好把同一格删了、又建了新的，
/// 会互相盖掉（`Race/*`，tools/nt-answers/gdirace.c）
pub type Write = (u64, [u8; 24]);

/// 空出来、还没给别人用的一格：第几项、上次用到第几代（[`Table::remove`]、[`Table::reuse`]）
#[derive(Debug, PartialEq, Eq)]
#[must_use = "收拾完要还给表（Table::reuse）"]
pub struct Vacated(u32, u8);

pub struct Table {
    /// 表在程序内存里的地址
    at: u64,
    /// 用着的项：第几项 → Unique、对象
    objects: BTreeMap<u32, (u16, Object)>,
    /// GetGuiResources、GDI Objects：只数进程分配的对象。库存和系统颜色对象走 put，不归程序释放。
    live: u32,
    peak: u32,
    /// 下一个空着的项（库存对象后面接着放）
    next: u32,
    /// 系统颜色画刷、画笔：(是不是画笔, 第几号) → 句柄（第一次要时放进表，之后一直是这个）
    sys_brushes: BTreeMap<(bool, i32), u32>,
    /// 放回来的项：第几项、上次用到第几代
    free: Vec<(u32, u8)>,
}

impl Table {
    /// 无头题逐轮对账，LR_SHARED 的位图核对类型和代数，同一张算一次。
    #[cfg(feature = "ui-audit")]
    pub fn live_objects(&self, images: &[u32]) -> (usize, usize) {
        let shared: std::collections::HashSet<_> = images
            .iter()
            .filter_map(|&h| {
                let (Object::Bitmap { .. }, full) = self.find_full(h)? else { return None };
                Some(full)
            })
            .collect();
        (self.objects.len(), shared.len())
    }

    /// 表在 `at`（全是 0，就是全空着）：放好库存对象，答要写的那些项。另放一份两倍大的系统字体
    /// （[`wine::SCALED_STOCK_FONTS`]），不放的话认两倍屏的程序从 gdi32 拿到的是空项，读它就出错。
    /// 倍数只有一和二，一倍时没有人去拿它，所以不问主屏几倍：每个进程一开就走这里，问显示器要装 CoreGraphics
    pub fn new(at: u64) -> (Table, Vec<Write>) {
        let mut table = Table {
            at,
            live: 0,
            peak: 0,
            objects: BTreeMap::new(),
            next: 0,
            sys_brushes: BTreeMap::new(),
            free: Vec::new(),
        };
        let stock = (0..wine::DEFAULT_BITMAP_STOCK)
            .filter_map(|n| Some((n, gdi::stock(n)?)))
            .chain([(wine::DEFAULT_BITMAP_STOCK, gdi::DEFAULT_BITMAP)]);
        let scaled = wine::SCALED_STOCK_FONTS.iter().filter_map(|&(n, slot)| {
            let font = base_nt::font::stock_font(n)?;
            Some((slot, Object::Font(base_nt::font::LogFont { height: font.height * 2, ..font })))
        });
        let writes: Vec<Write> =
            stock.chain(scaled).filter_map(|(n, object)| table.put(wine::FIRST_GDI_HANDLE + n, object, true)).collect();
        table.next = table.objects.keys().next_back().map_or(0, |last| last + 1);
        (table, writes)
    }

    fn put(&mut self, slot: u32, object: Object, stock: bool) -> Option<Write> {
        let unique = wine::gdi_unique(object.kind(), stock)?;
        self.objects.insert(slot, (unique, object));
        Some((self.at + u64::from(slot) * wine::GDI_ENTRY_SIZE, wine::gdi_entry(unique)))
    }

    pub fn count(&self, peak: bool) -> u32 {
        if peak {
            self.peak
        } else {
            self.live
        }
    }

    /// 放进一个新对象（不是库存的），`user_pointer` 写进这一项给 gdi32（DC 的是 DC_ATTR 的地址）：答句柄和要写的那一项；
    /// 表满了、认不得的类型答 None
    pub fn add(&mut self, object: Object, user_pointer: u64) -> Option<(u32, Write)> {
        let (slot, generation) = match self.free.pop() {
            Some((slot, last)) => (slot, last.wrapping_add(1).max(1)),
            None if u64::from(self.next) < wine::GDI_HANDLE_COUNT => {
                self.next += 1;
                (self.next - 1, 1)
            }
            None => return None,
        };
        let unique = wine::gdi_unique(object.kind(), false)? & 0xff | u16::from(generation) << 8;
        self.objects.insert(slot, (unique, object));
        self.live += 1;
        self.peak = self.peak.max(self.live);
        let mut entry = wine::gdi_entry(unique);
        entry[wine::GDI_ENTRY_USER_POINTER..].copy_from_slice(&user_pointer.to_le_bytes());
        Some((wine::gdi_handle(slot, unique), (self.at + u64::from(slot) * wine::GDI_ENTRY_SIZE, entry)))
    }

    /// 拿掉 `handle`（[`Table::add`] 放进来的）：答它、空出来的那一格和要写的那一项（Type 为 0，空着）；认不得的、库存的、
    /// 系统颜色画刷答 None。那一格要等 [`Table::reuse`] 才给别人用：底座别处照格子记着的（位图的像素、区域的形状）先收拾好
    pub fn remove(&mut self, handle: u32) -> Option<(Object, Vacated, Write)> {
        let slot = handle & 0xffff;
        let (_, full) = self.find_full(handle)?;
        let unique = (full >> 16) as u16;
        if unique & 0x80 != 0 || self.sys_brushes.values().any(|&h| h & 0xffff == slot) {
            return None;
        }
        let (_, object) = self.objects.remove(&slot)?;
        // 句柄此时就已经无效。清完位图或区域后 reuse 只交回空格，不再扣一次。
        self.live -= 1;
        // 真机 dcmem 的 ordinary_deleted、after，Window 的 screen_dc。只给内存 DC 和位图
        // 留下这一代的 Unique 供 GetObjectType 查（补丁 0596）。Type 和 UserPointer 清零，
        // 句柄查找、选入、再次删除都认不得；下一代写整格时连这两个字节也覆盖。
        let mut empty = [0; 24];
        if matches!(object, Object::MemoryDc | Object::Bitmap { .. }) {
            empty[12..14].copy_from_slice(&unique.to_le_bytes());
        }
        let write = (self.at + u64::from(slot) * wine::GDI_ENTRY_SIZE, empty);
        Some((object, Vacated(slot, (unique >> 8) as u8), write))
    }

    /// [`Table::remove`] 空出来的那一格收拾好了，可以给新的对象用
    pub fn reuse(&mut self, Vacated(slot, generation): Vacated) {
        self.free.push((slot, generation));
    }

    /// 改一个对象（区域换了矩形）；认不得的答 false
    pub fn replace(&mut self, handle: u32, object: Object) -> bool {
        if self.find(handle).is_none() {
            return false;
        }
        match self.objects.get_mut(&(handle & 0xffff)) {
            Some((_, kept)) if kept.kind() == object.kind() => {
                *kept = object;
                true
            }
            _ => false,
        }
    }

    /// 句柄的完整写法（高 16 位是这一项的 Unique）；认不得的答 None
    pub fn full(&self, handle: u32) -> Option<u32> {
        self.find_full(handle).map(|(_, full)| full)
    }

    /// 句柄是哪个对象：照 gdi32 的认法（Wine 的 handle_entry），高 16 位是 0 或者和这一项的 Unique 一样
    pub fn find(&self, handle: u32) -> Option<Object> {
        self.find_full(handle).map(|(object, _)| object)
    }

    /// 同 [`Table::find`]，完整的句柄（[`Table::full`]）一起答
    pub fn find_full(&self, handle: u32) -> Option<(Object, u32)> {
        let slot = handle & 0xffff;
        let (unique, object) = self.objects.get(&slot)?;
        let high = (handle >> 16) as u16;
        (high == 0 || high == *unique).then(|| (*object, wine::gdi_handle(slot, *unique)))
    }

    /// 第 `index` 号系统颜色的画刷：答句柄和要写的那一项（第一次要时才有）；超范围的、表满了的答 None
    pub fn sys_color_brush(&mut self, index: i32) -> Option<(u32, Option<Write>)> {
        self.sys_color_object(false, index)
    }

    /// 第 `index` 号系统颜色的画笔（GetSysColorPen，ADR 0289），同 [`Table::sys_color_brush`]
    pub fn sys_color_pen(&mut self, index: i32) -> Option<(u32, Option<Write>)> {
        self.sys_color_object(true, index)
    }

    /// DefWindowProc 给滚动条的画刷（WM_CTLCOLORSCROLLBAR，ADR 0290）：真 Windows 答的不是哪个系统颜色的画刷
    /// （`Window/enable_ctlcolor_137`），是 3D 面色和 3D 高光交错的棋盘格。底座还没有图案画刷，先用这两个颜色每个分量的平均
    /// 做一个纯色的，只建一次（和系统颜色画刷一样记在表里）
    pub fn scroll_bar_brush(&mut self) -> Option<(u32, Option<Write>)> {
        let (face, light) = (base_nt::metrics::system_color(15), base_nt::metrics::system_color(20));
        let average =
            (0..3).fold(0u32, |c, i| c | (((face >> (i * 8) & 0xff) + (light >> (i * 8) & 0xff)) / 2) << (i * 8));
        self.cached_object(false, -1, Object::Brush { style: gdi::BS_SOLID, color: average })
    }

    /// 系统颜色换过了（SetSysColors）：建过的画刷、画笔句柄不变，颜色跟着变（`Window/as_colors` 的 brush）
    pub fn recolor_system(&mut self) {
        let made: Vec<_> = self.sys_brushes.iter().map(|(&key, &handle)| (key, handle)).collect();
        for ((pen, index), handle) in made {
            if let Some(object) = if pen { gdi::sys_color_pen(index) } else { gdi::sys_color_brush(index) } {
                self.replace(handle, object);
            }
        }
    }

    fn sys_color_object(&mut self, pen: bool, index: i32) -> Option<(u32, Option<Write>)> {
        if let Some(&handle) = self.sys_brushes.get(&(pen, index)) {
            return Some((handle, None));
        }
        let object = if pen { gdi::sys_color_pen(index)? } else { gdi::sys_color_brush(index)? };
        self.cached_object(pen, index, object)
    }

    /// 只建一次的对象（系统颜色的画刷、画笔，滚动条的画刷）：记在 `(pen, index)` 下，再要答同一个句柄
    fn cached_object(&mut self, pen: bool, index: i32, object: Object) -> Option<(u32, Option<Write>)> {
        if let Some(&handle) = self.sys_brushes.get(&(pen, index)) {
            return Some((handle, None));
        }
        let slot = self.next;
        if u64::from(slot) >= wine::GDI_HANDLE_COUNT {
            return None;
        }
        let write = self.put(slot, object, false)?;
        self.next += 1;
        let handle = wine::gdi_handle(slot, self.objects[&slot].0);
        self.sys_brushes.insert((pen, index), handle);
        Some((handle, Some(write)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GetGuiResources、GetStockObject、GetSysColorBrush：系统对象不占程序配额。
    #[test]
    fn counts_stop_at_removal_and_ignore_cached_objects() -> Result<(), &'static str> {
        let (mut table, _) = Table::new(0x1_0000);
        table.sys_color_brush(1).ok_or("系统画刷")?;
        table.sys_color_pen(1).ok_or("系统画笔")?;
        assert_eq!((table.count(false), table.count(true)), (0, 0));
        let (a, _) = table.add(Object::Dc, 0).ok_or("建 DC")?;
        let (b, _) = table.add(gdi::DEFAULT_BITMAP, 0).ok_or("建位图")?;
        let (_, slot, _) = table.remove(a).ok_or("删 DC")?;
        assert_eq!(table.count(false), 1);
        assert!(table.remove(a).is_none());
        table.reuse(slot);
        let (c, _) = table.add(Object::Dc, 0).ok_or("重用 DC")?;
        assert!(table.remove(a).is_none());
        for h in [b, c] {
            let (_, slot, _) = table.remove(h).ok_or("回收")?;
            table.reuse(slot);
        }
        assert_eq!((table.count(false), table.count(true)), (0, 2));
        Ok(())
    }

    // stressui 349：共享图仍引用的位图要能查到，复用格子的普通位图不能算共享。
    #[cfg(feature = "ui-audit")]
    #[test]
    fn shared_images_follow_the_generation() -> Result<(), &'static str> {
        use base_nt::cursor::{Data, Frame, Icons, Resource, LR_SHARED};
        let icons = Icons::new();
        let (mut table, _) = Table::new(0x1_0000);
        let (image, _) = table.add(gdi::DEFAULT_BITMAP, 0).ok_or("建位图")?;
        let cursor = icons.create(false).ok_or("建光标")?;
        let frame = Frame { mask: image.into(), color: image.into(), ..Frame::default() };
        let data = Data { flags: LR_SHARED, frames: vec![frame], ..Data::default() };
        icons.set_data(cursor.into(), vec![], Resource::None, data).ok_or("交位图")?;
        let menu = icons.create_menu(true).ok_or("建菜单")?;
        let (owned, images) = icons.audit();
        assert_eq!(owned, 1);
        assert!(icons.destroy_menu(menu.into()));
        assert_eq!(icons.audit().0, 0);
        assert_eq!(table.live_objects(&images).1, 1);
        let (_, slot, _) = table.remove(image).ok_or("收位图")?;
        table.reuse(slot);
        let (other, _) = table.add(gdi::DEFAULT_BITMAP, 0).ok_or("重用格子")?;
        assert_eq!(other & 0xffff, image & 0xffff);
        assert_eq!(table.live_objects(&images).1, 0);
        Ok(())
    }

    #[test]
    fn handles_are_found_with_or_without_the_high_word() {
        let (table, writes) = Table::new(0x1_0000);
        assert_eq!(writes.len(), 24, "0～19 去掉 9，加默认位图，加四份两倍大的字体");
        let white = wine::gdi_handle(wine::FIRST_GDI_HANDLE, wine::gdi_unique(gdi::OBJ_BRUSH, true).unwrap());
        assert_eq!(table.find(white), gdi::stock(0));
        assert_eq!(table.find(white & 0xffff), gdi::stock(0));
        assert_eq!(table.find(white ^ 0x0100_0000), None, "别的一代");
        assert_eq!(writes[0].0, 0x1_0000 + 32 * 24);
    }

    /// 两倍屏上 gdi32 另外要的四格：放大过的系统字体，后面新建的对象不占它们
    #[test]
    fn a_two_times_screen_has_its_own_system_fonts() {
        let (mut table, writes) = Table::new(0x1_0000);
        assert_eq!(writes.len(), 24);
        let height = |table: &Table, slot| match table.find(wine::FIRST_GDI_HANDLE + slot) {
            Some(Object::Font(font)) => font.height,
            other => panic!("{slot}：{other:?}"),
        };
        for (n, slot) in wine::SCALED_STOCK_FONTS {
            assert_eq!(height(&table, slot), height(&table, n) * 2, "{n}");
        }
        assert_eq!(table.find(wine::FIRST_GDI_HANDLE + 20), Some(gdi::DEFAULT_BITMAP));
        let (dc, _) = table.add(Object::Dc, 0).unwrap();
        assert_eq!(dc & 0xffff, wine::FIRST_GDI_HANDLE + 24);
    }

    /// 图元文件的三类：句柄里是借来的 gdi32 认的那几个数（NTGDI_OBJ_METAFILE 0x26、ENHMETAFILE 0x46、METADC 0x66）
    #[test]
    fn metafiles_take_a_handle_of_their_own_kind() {
        let (mut table, _) = Table::new(0x1_0000);
        for (kind, ext) in [(gdi::OBJ_METAFILE, 0x26), (gdi::OBJ_ENHMETAFILE, 0x46), (gdi::OBJ_METADC, 0x66)] {
            let (handle, (_, entry)) = table.add(Object::Metafile(kind), 0).unwrap();
            assert_eq!(handle >> 16 & 0xff, ext);
            assert_ne!(entry[14], 0, "Type 是 0 的算空着");
            assert_eq!(
                table.find(handle).map(|object| (object.kind(), object.size(), object.bytes())),
                Some((kind, 0, None))
            );
            let (_, spot, _) = table.remove(handle).unwrap();
            assert!(table.find(handle).is_none());
            table.reuse(spot);
        }
    }

    /// dcmem 的 after 和 ordinary_deleted。类型还能问，旧指针和句柄都不能再用。
    #[test]
    fn deleted_memory_dc_and_bitmap_keep_only_the_last_unique() -> Result<(), &'static str> {
        let (mut table, _) = Table::new(0x1_0000);
        for object in [Object::MemoryDc, gdi::DEFAULT_BITMAP] {
            let (handle, _) = table.add(object, 0x7777_0000).ok_or("建对象")?;
            let (_, slot, (_, empty)) = table.remove(handle).ok_or("删对象")?;
            let mut expected = [0; 24];
            expected[12..14].copy_from_slice(&handle.to_le_bytes()[2..]);
            assert_eq!(empty, expected);
            assert_eq!(table.find(handle), None);
            assert_eq!(table.full(handle & 0xffff), None);
            assert!(table.remove(handle).is_none());
            table.reuse(slot);
            let (next, (_, live)) = table.add(object, 0).ok_or("再用")?;
            assert_eq!(next & 0xffff, handle & 0xffff);
            assert_ne!(&live[12..14], &empty[12..14]);
            assert_eq!(table.find(handle), None);
            assert_eq!(table.find(next), Some(object));
        }
        Ok(())
    }

    #[test]
    fn added_objects_come_back_with_a_new_generation() {
        let (mut table, _) = Table::new(0x1_0000);
        let (dc, (at, entry)) = table.add(Object::Dc, 0x7777_0000).unwrap();
        assert_eq!(dc & 0xffff, wine::FIRST_GDI_HANDLE + 24, "库存的和两倍大的字体后面");
        assert_eq!(dc >> 16, 0x0101, "DC 的 ExtType 1，第一代");
        assert_eq!(at, 0x1_0000 + u64::from(dc & 0xffff) * 24);
        assert_eq!(entry[14], 1, "Type");
        assert_eq!(&entry[16..24], &0x7777_0000u64.to_le_bytes());
        assert_eq!(table.find(dc), Some(Object::Dc));
        assert_eq!(table.full(dc & 0xffff), Some(dc));
        let (gone, spot, (_, blank)) = table.remove(dc).unwrap();
        assert_eq!((gone, blank), (Object::Dc, [0; 24]));
        assert_eq!(table.find(dc), None);
        assert_eq!(table.remove(dc), None, "删两次");
        let (other, _) = table.add(Object::Dc, 0).unwrap();
        assert_ne!(other & 0xffff, dc & 0xffff, "还没收拾好的一格不给别人");
        table.reuse(spot);
        let (again, _) = table.add(Object::Dc, 0).unwrap();
        assert_eq!(again & 0xffff, dc & 0xffff, "空出来的项再用");
        assert_eq!(again >> 16, 0x0201, "第二代");
        assert_eq!(table.find(dc), None, "旧句柄认不得");
        let white = wine::gdi_handle(wine::FIRST_GDI_HANDLE, wine::gdi_unique(gdi::OBJ_BRUSH, true).unwrap());
        assert_eq!(table.remove(white), None, "库存的删不掉");
        let (brush, _) = table.sys_color_brush(5).unwrap();
        assert_eq!(table.remove(brush), None, "系统颜色画刷删不掉");
    }
}
