// SPDX-License-Identifier: LGPL-2.1-or-later
//! 拿程序自己的一块内存建一个画得了的 DC（文档「D3DKMTCreateDCFromMemory」「D3DKMTDestroyDCFromMemory」）。
//! Direct3D 9、DirectDraw 的 GetDC 靠它：表面锁住以后的内存交过来，程序拿 GDI 往上写字、画图。
//! 内存是调用方的，我们只记着地址和行距，删的时候不还。真 Windows 2025 的答案在 tools/nt-answers/dcmem

use super::*;
use base_nt::Status;

/// 文档「D3DKMT_CREATEDCFROMMEMORY」在 64 位程序里的大小和两个写回去的格子
const CREATE_SIZE: usize = 56;
const OUT_DC: u64 = 40;

impl<H: Host<File = crate::files::MacFile>, P: ThisProcess> Calls<H, P> {
    /// 这张位图是不是拿程序的内存建的
    pub(super) fn is_lent(&self, bitmap: u32) -> bool {
        matches!(self.object_of(bitmap), Some((GdiObject::Bitmap { pitch, .. }, _)) if pitch != 0)
    }

    /// `NtGdiDdDDICreateDCFromMemory(D3DKMT_CREATEDCFROMMEMORY *)`：像素照格式、行距从那块内存里读写，图从上往下。
    /// 格式不收、行距放不下一个像素、宽高是 0、没给或认不得设备 DC、内存没有对齐到 4 个字节、有一页写不了的都答坏参数，
    /// 两个出来的格子不动
    pub(crate) fn create_dc_from_memory(&self, a: &Arguments) -> Status {
        let mut b = [0u8; CREATE_SIZE];
        if a.get(0) == 0 || !self.memory.read(a.get(0), &mut b) {
            return Status::INVALID_PARAMETER;
        }
        let word = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let long = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        let (bits, device, table) = (long(0), long(24), long(32));
        let Some(lent) = base_nt::dib::lent(word(8), word(12), word(20)) else { return Status::INVALID_PARAMETER };
        let Some(height) = i32::try_from(word(16)).ok().filter(|&h| h > 0) else { return Status::INVALID_PARAMETER };
        let size = i64::from(lent.pitch) * i64::from(height);
        let writable = bits != 0
            && bits % 4 == 0
            && i64::from(lent.width) * i64::from(height) <= MOST_PIXELS
            && usize::try_from(size).is_ok_and(|size| self.memory.can_write(bits, size));
        if !writable || self.find_dc(device).is_none() {
            return Status::INVALID_PARAMETER;
        }
        // 8 位的颜色表是 256 个 PALETTEENTRY（红、绿、蓝、标志）；没给的全是黑
        let mut colors = [0u8; 1024];
        if lent.bpp == 8 && table != 0 && !self.memory.read(table, &mut colors) {
            return Status::INVALID_PARAMETER;
        }
        let made = self.add_object(GdiObject::Bitmap {
            width: lent.width,
            height,
            bpp: lent.bpp,
            bits,
            top_down: true,
            masks: lent.masks,
            pitch: lent.pitch,
        });
        let Some(bitmap) = made else { return Status::NO_MEMORY };
        self.bitmaps().insert(bitmap & 0xffff, Held { handle: bitmap, ..Held::default() });
        if lent.bpp == 8 {
            let table =
                colors.as_chunks::<4>().0.iter().map(|c| base_nt::dib::swap(u32::from_le_bytes(*c) & 0xff_ffff));
            self.keep_table(bitmap, std::sync::Arc::new(table.collect()));
        }
        let dc = self.new_memory_dc().and_then(|handle| self.find_dc(u64::from(handle)));
        let Some(dc) = dc else {
            self.delete_bitmap(bitmap);
            return Status::NO_MEMORY;
        };
        self.select_bitmap_into(&dc, bitmap);
        let out = [u64::from(dc.handle), u64::from(bitmap)].map(u64::to_le_bytes).concat();
        if !self.memory.write(a.get(0) + OUT_DC, &out) {
            self.forget_lent(Some(u64::from(dc.handle)), Some(bitmap));
            return Status::ACCESS_VIOLATION;
        }
        Status::SUCCESS
    }

    /// `NtGdiDdDDIDestroyDCFromMemory(D3DKMT_DESTROYDCFROMMEMORY *)`：DC、位图各一个 8 字节的句柄，都得是上面建的、还在的。
    /// 位图先被 DeleteObject 过的答坏参数，DC 照样没了（dcmem 的 delete_bitmap）；DC 先被 DeleteDC 的也答坏参数，
    /// 位图我们跟着放掉：内存是调用方的，留着只会画到别人那里去
    pub(crate) fn destroy_dc_from_memory(&self, a: &Arguments) -> Status {
        let mut b = [0u8; 16];
        if a.get(0) == 0 || !self.memory.read(a.get(0), &mut b) {
            return Status::INVALID_PARAMETER;
        }
        let long = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        // dcmem/delete_bitmap、DeleteDC：查到时就记整只句柄。两条线程都来收尾，
        // 后到的即使碰到同一格也不能撤掉新对象的选入记录。
        let dc = self.find_dc(long(0)).filter(|dc| dc.memory && self.is_lent(dc.bitmap)).map(|dc| dc.handle.into());
        let bitmap = self
            .object_of(long(8) as u32)
            .and_then(|(obj, full)| matches!(obj, GdiObject::Bitmap { pitch, .. } if pitch != 0).then_some(full));
        let doomed = bitmap.is_some_and(|b| held_in(&mut self.bitmaps(), b).is_some_and(|held| held.doomed));
        self.forget_lent(dc, bitmap);
        if dc.is_none() || bitmap.is_none() || doomed {
            return Status::INVALID_PARAMETER;
        }
        Status::SUCCESS
    }

    pub(super) fn forget_lent(&self, dc: Option<u64>, bitmap: Option<u32>) {
        if let Some(dc) = dc {
            self.free_dc(dc);
        }
        if let Some(bitmap) = bitmap {
            if let Some(held) = held_in(&mut self.bitmaps(), bitmap) {
                held.selected = None;
            }
            self.delete_bitmap(bitmap);
        }
    }
}
