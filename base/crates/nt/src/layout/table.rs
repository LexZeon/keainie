// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0338。微软「Keyboard Input Overview」「Virtual-Key Codes」分键位和键意，
//! 苹果 UCKeyTranslate 给 UTF-16 串和下一个死键状态。只在建表时问宿主，不把系统指针带进队列。
use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Default, Debug)]
struct Entry {
    start: u32,
    len: u8,
    dead: bool,
    next: u16,
}

/// UCKeyTranslate 的三位修饰键按 Shift、Caps Lock、Option 排，Ctrl 单独走控制字符表。
#[derive(Debug)]
pub struct Table {
    pub id: u16,
    physical: [u8; 256],
    iso: bool,
    logical: [u8; 256],
    rows: Vec<Vec<Entry>>,
    text: Vec<u16>,
    reverse: HashMap<u16, u16>,
}

/// 同一条线程的 ToUnicodeEx 和 TranslateMessage 共用。换表清掉旧状态。
#[derive(Debug, Default, Clone, Copy)]
pub struct Dead(u16);

/// 无修饰和 Shift 两档都试，法语数字在第二档。挪键时对调，不能让两个按键抢一个虚拟键。
fn letter(text: &[u16]) -> Option<u8> {
    let &[unit] = text else { return None };
    let byte = u8::try_from(unit).ok()?;
    byte.is_ascii_alphanumeric().then(|| byte.to_ascii_uppercase())
}

impl Table {
    pub fn us() -> Self {
        Self::build(0x409, [], |_, _, _| None)
    }

    /// 传入（Mac 键码、美式位置），翻译结果是（字、下一个状态）。None 表示这个位置沿用 ADR 0293。
    pub fn build(
        id: u16,
        positions: impl IntoIterator<Item = (u16, u8)>,
        mut read: impl FnMut(u16, u8, u32) -> Option<(Vec<u16>, u32)>,
    ) -> Self {
        let mut table = Self {
            id,
            physical: std::array::from_fn(|n| n as u8),
            iso: false,
            logical: std::array::from_fn(|n| n as u8),
            rows: Vec::new(),
            text: Vec::new(),
            reverse: HashMap::new(),
        };
        let mut keys = Vec::new();
        for (code, position) in positions {
            let levels: [_; 8] = std::array::from_fn(|m| read(code, m as u8, 0));
            keys.push((code, position, levels));
        }
        // 真 Windows layouts.c 的 56 是 OEM_102。UCKeyTranslate 在德、法、西表上
        // 把 < > 放在 0x32，和 0x0a 对换。实际事件同样换，SendInput 仍用 Windows 位置。
        table.iso = matches!(id, 0x407 | 0x40a | 0x40c)
            && keys.iter().any(|(_, pos, levels)| *pos == 0xc0 && levels[0].as_ref().is_some_and(|(s, _)| s == &[60]));
        for (_, pos, _) in &mut keys {
            *pos = table.mac_position(*pos);
        }
        // 微软「Keyboard Identifiers and Input Method Editors」所列标准键盘的键位图。
        // 先安排 OEM，再让实际字母覆盖位置（例如法语 M 在美式分号上）。
        for &(from, to) in oem(id) {
            table.swap(from, to);
        }
        let mut assigned = [false; 256];
        let mut taken = [false; 256];
        for m in [0, 1] {
            for (_, pos, levels) in &keys {
                if assigned[*pos as usize] || (0x60..=0x6f).contains(pos) {
                    continue;
                }
                let Some(vk) = levels[m].as_ref().and_then(|(s, _)| letter(s)) else { continue };
                if !taken[vk as usize] {
                    table.swap(*pos, vk);
                    assigned[*pos as usize] = true;
                    taken[vk as usize] = true;
                }
            }
        }
        // UCKeyTranslate 的状态是布局私有的整数。逐行展开可到达的状态，限制自定义布局的内存。
        let mut states = vec![0];
        while let Some(&state) = states.get(table.rows.len()) {
            let mut row = vec![Entry::default(); 256 * 10];
            // layouts.c dead：接普通功能字符时先出重音，Ctrl+字母仍只出控制码。
            let accent = if state == 0 {
                Vec::new()
            } else {
                read(0x31, 0, state).map(|x| x.0).filter(|s| s != &[32]).unwrap_or_default()
            };
            for vk in 1..255u8 {
                for shift in [false, true] {
                    if let Some(c) = control(id, vk, shift) {
                        let mut text = if vk.is_ascii_uppercase() { Vec::new() } else { accent.clone() };
                        if c != 32 || text.is_empty() {
                            text.push(c);
                        }
                        row[2048 + vk as usize * 2 + shift as usize] = table.store(&text, 0, false);
                    }
                }
            }
            for m in 0..4 {
                let mut held = [0; 256];
                held[VK_SHIFT as usize] = (m & 1) << 7;
                held[VK_CAPITAL] = m >> 1;
                for vk in 1..255 {
                    // 该虚拟键原来的位置已给别的键。不能再让 VkKeyScanEx 找到一个没有扫描码的美式键。
                    if table.physical[vk as usize] != vk as u8 {
                        continue;
                    }
                    if let Some(c) = if vk == 3 { Some(3) } else { character(vk, &held) } {
                        let mut text = accent.clone();
                        if c != 32 || text.is_empty() {
                            text.push(c);
                        }
                        row[vk as usize * 8 + m as usize] = table.store(&text, 0, false);
                    }
                }
            }
            for (code, pos, levels) in &keys {
                let vk = table.logical[*pos as usize];
                for (m, first) in levels.iter().enumerate() {
                    // layouts.c key/6a～6f：小键盘运算键不随 AltGr 出字。
                    if m >= 4 && (0x60..=0x6f).contains(&vk) {
                        continue;
                    }
                    // 真机 dead/dd.0/dd、dead/dd.0/dc：两次死键给两个占位字符，返回正数。
                    if !accent.is_empty() {
                        if let Some((s, d)) = first {
                            if s.is_empty() && *d != 0 {
                                if let Some((spacing, _)) = read(0x31, 0, *d) {
                                    let mut both = accent.clone();
                                    both.extend(spacing);
                                    row[usize::from(vk) * 8 + m] = table.store(&both, 0, false);
                                    continue;
                                }
                            }
                        }
                    }
                    // UCKeyTranslate 出字后仍可能有状态。该状态缺这一格时沿用本布局，
                    // 否则连续按重音键会漏掉下一次组字，甚至冒出美式标点。
                    let next =
                        if state == 0 { first.clone() } else { read(*code, m as u8, state).or_else(|| first.clone()) };
                    let Some((mut text, dead)) = next else { continue };
                    let index = if dead == 0 {
                        0
                    } else if let Some(at) = states.iter().position(|&d| d == dead) {
                        at
                    } else if states.len() < 128 {
                        states.push(dead);
                        states.len() - 1
                    } else {
                        0
                    };
                    // ToUnicodeEx：死键写占位形式。苹果的死键接空格给出这个形式。
                    // UCKeyTranslate 返回的状态是下次调用的输入。实测美式 Option+E、E
                    // 已出了 é 仍有状态，不能再把这一格当成死键（docs/research/layouts.md）。
                    let pending = dead != 0 && text.is_empty();
                    if pending {
                        if let Some((spacing, _)) = read(0x31, 0, dead) {
                            text = spacing;
                        }
                    }
                    row[usize::from(vk) * 8 + m] = table.store(&text, index as u16, pending);
                }
            }
            table.rows.push(row);
        }
        // VkKeyScanExW：小键盘不参加，AltGr 用 Ctrl+Alt（6）。优先次序沿用 w_keyboard.h。
        for mask in [0u16, 1, 2, 3, 6, 7] {
            let mut held = [0; 256];
            for (bit, key) in [(1, VK_SHIFT), (2, VK_CONTROL), (4, VK_MENU)] {
                if mask & bit != 0 {
                    held[key as usize] = 128;
                }
            }
            for vk in (1..255).filter(|v| !(0x60..=0x6f).contains(v)) {
                if let ([unit], _) = table.type_key(vk, &held, &mut Dead::default()) {
                    // layouts.c 0411/scan/00：显式控制码还带 8，Ctrl+字母没有。
                    let flags = if id == 0x411 && mask & 6 == 2 && !vk.is_ascii_uppercase() { mask | 8 } else { mask };
                    table.reverse.entry(*unit).or_insert(flags << 8 | u16::from(vk));
                }
            }
        }
        // layouts.c scan/00：西语 Ctrl+OEM_102 和 Ctrl+OEM_2 都出 1C，反查取前者。
        // 其余三格只在反查中出现，key/40、5f、5d 没有对应的正向控制字符。
        match id {
            0x40a => {
                table.reverse.insert(0x1c, 0x02e2);
                table.reverse.entry(0).or_insert(0x0240);
                table.reverse.entry(0x1f).or_insert(0x025f);
            }
            0x419 => {
                table.reverse.entry(0x1d).or_insert(0x025d);
            }
            _ => {}
        }
        // layouts.c 0411/scan/ff：半角片假名从 U+FF61 起，8 是假名档，9 再按 Shift。
        if id == 0x411 {
            const KANA: &[u16] = &[
                0x09be, 0x09db, 0x09dd, 0x09bc, 0x09bf, 0x0930, 0x0933, 0x0945, 0x0934, 0x0935, 0x0936, 0x0937, 0x0938,
                0x0939, 0x095a, 0x09bd, 0x0833, 0x0845, 0x0834, 0x0835, 0x0836, 0x0854, 0x0847, 0x0848, 0x08de, 0x0842,
                0x0858, 0x0844, 0x0852, 0x0850, 0x0843, 0x0851, 0x0841, 0x085a, 0x0857, 0x0853, 0x0855, 0x0849, 0x0831,
                0x08bc, 0x084b, 0x0846, 0x0856, 0x0832, 0x08bb, 0x08bd, 0x084a, 0x084e, 0x08dc, 0x08bf, 0x084d, 0x0837,
                0x0838, 0x0839, 0x084f, 0x084c, 0x08be, 0x08ba, 0x08c0, 0x0830, 0x0859, 0x08db, 0x08dd,
            ];
            for (n, &key) in KANA.iter().enumerate() {
                table.reverse.insert(0xff61 + n as u16, key);
            }
        }
        // layouts.c scan/f0，私用区的反查，只在没有 Mac 键帽占用时补。
        let private: &[u16] = match id {
            0x409 => &[0x0232],
            0x407 => &[0x06ba, 0x00dc],
            0x40a => &[0x0034, 0x0634],
            0x40c => &[0x0032, 0x00dd],
            0x411 => &[0x0a32],
            0x419 => &[0x0631],
            _ => &[],
        };
        for (n, &key) in private.iter().enumerate() {
            table.reverse.entry(0xf000 + n as u16).or_insert(key);
        }
        table
    }

    fn store(&mut self, text: &[u16], next: u16, dead: bool) -> Entry {
        let text = &text[..text.len().min(255)];
        let entry = Entry { start: self.text.len() as u32, len: text.len() as u8, dead, next };
        self.text.extend_from_slice(text);
        entry
    }
    fn swap(&mut self, pos: u8, vk: u8) {
        let other = self.physical[vk as usize];
        self.physical.swap(self.logical[pos as usize] as usize, vk as usize);
        self.logical.swap(pos as usize, other as usize);
    }
    pub fn handle(&self) -> u64 {
        u64::from(self.id) * 0x10001
    }
    pub fn mac_position(&self, pos: u8) -> u8 {
        if self.iso {
            match pos {
                0xc0 => 0xe2,
                0xe2 => 0xc0,
                _ => pos,
            }
        } else {
            pos
        }
    }
    pub fn virtual_key(&self, position: u8) -> u8 {
        self.logical[position as usize]
    }

    /// MapVirtualKeyExW：第 2 种字母键给大写拉丁字母，死键在最高位置 1。第 5 种照 Window/kb_map_bad_type 答 0。
    pub fn map(&self, code: u32, kind: u32) -> u32 {
        // layouts.c 的 0411：这台机器字母区同美式，另有 ImeOn、ImeOff 和 7F。
        if self.id == 0x411 {
            match (kind, code) {
                (0 | 4, 0x16 | 0x1a) => {
                    return (if code == 0x16 { 0xf2 } else { 0xf1 }) | if kind == 4 { 0xe000 } else { 0 }
                }
                (0 | 4, 0xec) => return 0x7f,
                (1 | 3, 0xe0f1) => return 0x1a,
                (1 | 3, 0xe0f2) => return 0x16,
                (1 | 3, 0x7f) => return 0xec,
                _ => {}
            }
        }
        match kind {
            0 | 4 if code < 256 => map_virtual_key(self.physical[code as usize].into(), kind),
            1 | 3 => self.virtual_key(map_virtual_key(code, kind) as u8).into(),
            // layouts.c 德、法 key/ff 在 MAPVK_VK_TO_CHAR 给 ^，并不出字。
            2 if code == 0xff && matches!(self.id, 0x407 | 0x40c) => 0x5e,
            2 if matches!(code, 3 | 0x41..=0x5a) => code,
            2 if code < 256 => {
                let (s, dead) = self.type_key(code as u8, &[0; 256], &mut Dead::default());
                s.first().map_or(0, |&c| u32::from(c) | (u32::from(dead) << 31))
            }
            _ => 0,
        }
    }
    pub fn scan(&self, c: u16) -> u16 {
        self.reverse.get(&c).copied().unwrap_or(0xffff)
    }

    /// GetKeyNameTextW：有专名的功能键沿用 w_keyboard.h，字母键看虚拟键，符号看键面。
    pub fn name(&self, param: u32, size: usize) -> (i32, Vec<u16>) {
        if size == 0 {
            return (0, Vec::new());
        }
        let mut scan = ((param >> 16) & 511) as u16;
        if param & (1 << 25) != 0 {
            scan = match scan {
                0x36 => 0x2a,
                0x11d | 0x138 => scan & 255,
                _ => scan,
            };
        }
        match names::localized(self.id, scan) {
            Some("") => {}
            Some(name) => {
                let mut text: Vec<_> = name.encode_utf16().take(size - 1).collect();
                let n = text.len();
                text.push(0);
                return (n as i32, text);
            }
            None if matches!(key_name(param), Some(KeyName::Named(_))) => return key_name_text(param, size),
            None => {}
        }
        let c = self.map(self.map(param >> 16 & 255, 1), 2) as u16;
        if c == 0 {
            (0, Vec::new())
        } else if size == 1 {
            (1, vec![c])
        } else {
            (1, vec![c, 0])
        }
    }

    #[inline]
    pub fn type_key(&self, vk: u8, keys: &[u8; 256], dead: &mut Dead) -> (&[u16], bool) {
        let shift = keys[VK_SHIFT as usize] >> 7;
        let control = keys[VK_CONTROL as usize] >> 7;
        let alt = keys[VK_MENU as usize] >> 7;
        // layouts.c key/60～69 和 dead/dd.0/65：Shift、Alt 下无数字，连重音也不出。
        // ToUnicodeEx 和 TranslateMessage 都在这里看，不能只挡住前者。
        if (0x60..=0x69).contains(&vk) && (shift | alt) != 0 {
            return (&[], false);
        }
        let index = if control != 0 && alt == 0 {
            2048 + vk as usize * 2 + shift as usize
        } else {
            let m = shift | (keys[VK_CAPITAL] & 1) << 1 | (alt & control) << 2;
            vk as usize * 8 + m as usize
        };
        let row = self.rows.get(dead.0 as usize).unwrap_or(&self.rows[0]);
        let e = row[index];
        if e.len != 0 || e.next != 0 {
            dead.0 = e.next;
        }
        (&self.text[e.start as usize..][..e.len as usize], e.dead)
    }

    /// ToUnicodeEx 的第 2 位只预览。计数按 UTF-16 格，layouts.c 的单格死键均答 -1，多格仍等答案。
    #[allow(clippy::too_many_arguments)]
    pub fn unicode(
        &self,
        vk: u32,
        scan: u32,
        state: &[u8; 256],
        size: usize,
        flags: u32,
        dead: &mut Dead,
    ) -> (i32, Vec<u16>) {
        if vk == 0 || vk >= 255 || scan & 0x8000 != 0 || size == 0 {
            return (0, vec![0]);
        }
        // layouts.c key/e7、dead/dd.0/e7：VK_PACKET 不推进死键，扫描码 0 换成一个零字。
        // 扫描码不是 0 的换不出字（packet.c 的 tounicode、tounicode_a），和自己造的 VK_PACKET 消息一样
        if vk == 0xe7 {
            return match (scan, size) {
                (0, 1) => (1, vec![0]),
                (0, _) => (1, vec![0, 0]),
                _ => (0, vec![0]),
            };
        }
        let mut next = *dead;
        let (units, pending) = self.type_key(vk as u8, state, &mut next);
        if flags & 4 == 0 {
            *dead = next;
        }
        let n = units.len().min(size);
        let mut out = units[..n].to_vec();
        if n < size {
            out.push(0);
        }
        (if pending { -(n.max(1) as i32) } else { n as i32 }, out)
    }
}

// 真 Windows 2025 layouts.c key 的修饰 2、3。控制码按虚拟键，和 Option 字符分开。
fn control(id: u16, vk: u8, shift: bool) -> Option<u16> {
    if !shift && matches!(vk, 3 | 27) {
        return Some(vk.into());
    }
    if vk.is_ascii_uppercase() || matches!(vk, 8 | 13 | 32) {
        return control_character(vk.into(), shift);
    }
    Some(match (id, vk, shift) {
        (0x40c, 0x30, false) => 0,
        (0x40c, 0x35, true) | (0x40c, 0xdd, false) => 27,
        (0x40c, 0x36, true) => 31,
        (0x40c, 0x38, true) | (0x40c, 0xdc | 0xe2, false) => 28,
        (0x40c, 0x39, true) => 30,
        (0x40c, 0xba, false) => 29,
        (0x40c, _, _) => return None,
        (0x407 | 0x40a, 0xba, false) => 27,
        (0x407 | 0x40a, 0xbb, false) => 29,
        (0x407 | 0x40a, 0xbf, false) | (0x40a, 0xe2, false) => 28,
        (0x407 | 0x40a, 0x36, true) => 30,
        (0x407, 0x32, true) => 0,
        (0x407, 0xbd, true) => 31,
        (0x407 | 0x40a, _, _) | (0x419, 0xdb | 0xdd, false) => return None,
        (_, 0xe2, false) => 28,
        _ => return control_character(vk.into(), shift),
    })
}

// 键位以美式虚拟键表示。微软 Windows Keyboard Layouts 的 German、French (Legacy, AZERTY)、
// Spanish、Japanese 键面和 Virtual-Key Codes；OEM 号码另用 layouts.c 逐格核对。
fn oem(id: u16) -> &'static [(u8, u8)] {
    match id {
        0x407 | 0x40a => &[
            (0xbd, 0xdb),
            (0xbb, 0xdd),
            (0xdb, 0xba),
            (0xdd, 0xbb),
            (0xba, 0xc0),
            (0xde, 0xde),
            (0xc0, 0xdc),
            (0xdc, 0xbf),
            (0xbf, 0xbd),
        ],
        0x40c => &[
            (0xbd, 0xdb),
            (0xbb, 0xbb),
            (0xdb, 0xdd),
            (0xdd, 0xba),
            (0xba, b'M'),
            (0xde, 0xc0),
            (0xc0, 0xde),
            (0xdc, 0xdc),
            (b'M', 0xbc),
            (0xbc, 0xbe),
            (0xbe, 0xbf),
            (0xbf, 0xdf),
        ],

        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::{WM_CHAR, WM_KEYDOWN};
    use crate::queue::{Filter, Message, Queue, Window};
    use std::sync::Arc;

    // layouts.c 的 key/e7（扫描码 0）和 packet.c 的 tounicode、tounicode_a
    #[test]
    fn a_packet_with_a_scan_code_gives_no_text() {
        let (t, state, mut dead) = (fixture(), [0; 256], Dead::default());
        assert_eq!(t.unicode(0xe7, 0, &state, 8, 0, &mut dead), (1, vec![0, 0]));
        for scan in [0x41, 0x4e2d] {
            assert_eq!(t.unicode(0xe7, scan, &state, 8, 0, &mut dead), (0, vec![0]));
        }
    }

    // 人造布局，每个字和状态都是题设，不当成某个国家键盘的真机答案。
    fn fixture() -> Table {
        Table::build(
            0x409,
            [(0, b'A'), (1, b'E'), (2, b'X'), (3, b'Y'), (4, b'Z'), (5, 0xde), (0x31, 32)],
            |code, m, dead| {
                let (text, next) = match (code, m, dead) {
                    (5, _, 0) => ("", 1),
                    (0x31, _, 1) => ("´", 0),
                    (1, _, 1) => ("é", 65536),
                    (2, _, 1) => ("´x", 0),
                    (0, 4, _) => ("€", 0),
                    (0, 1 | 2, _) => ("A", 0),
                    (0, _, _) => ("a", 0),
                    (1, _, _) => ("e", 0),
                    (2, 0, _) => ("🐈!", 0),
                    (2, 1, _) => ("", 2),
                    (0x31, _, 2) => ("🐈", 0),
                    (3, _, _) => ("z", 0),
                    (4, _, _) => ("y", 0),
                    _ => return None,
                };
                Some((text.encode_utf16().collect(), next))
            },
        )
    }

    #[test]
    fn position_and_letters() {
        let t = fixture();
        assert_eq!(t.map(0x15, 1), 90);
        assert_eq!(t.map(0x2c, 3), 89);
        assert_eq!(t.map(90, 0), 0x15);
        assert_eq!(t.map(89, 4), 0x2c);
        assert_eq!(t.name(0x15 << 16, 2), (1, vec![90, 0]));
        assert_eq!(t.map(0xde, 2), 0x800000b4);
        assert_eq!(t.scan('€' as u16), 0x641);
        let mut state = [0; 256];
        state[0x11] = 128;
        state[0x12] = 128;
        assert_eq!(t.type_key(65, &state, &mut Dead::default()), (&[0x20ac][..], false));
        for (shift, caps, c) in [(0, 0, 97), (128, 0, 65), (0, 1, 65), (128, 1, 97)] {
            state = [0; 256];
            state[0x10] = shift;
            state[0x14] = caps;
            assert_eq!(t.type_key(65, &state, &mut Dead::default()).0, [c]);
        }
    }

    #[test]
    fn dead_preview_and_counts() {
        let t = fixture();
        let mut dead = Dead::default();
        let mut key = |vk, flags| t.unicode(vk, 0, &[0; 256], 4, flags, &mut dead);
        assert_eq!(key(0xde, 4), (-1, vec![180, 0]));
        assert_eq!(key(69, 0), (1, vec![101, 0]));
        assert_eq!(key(0xde, 0), (-1, vec![180, 0]));
        assert_eq!(key(88, 4), (2, vec![180, 120, 0]));
        assert_eq!(key(69, 0), (1, vec![233, 0]));
        assert_eq!(key(88, 0), (3, vec![0xd83d, 0xdc08, 33, 0]));
        let mut shift = [0; 256];
        shift[0x10] = 128;
        assert_eq!(t.unicode(88, 0, &shift, 2, 0, &mut dead), (-2, vec![0xd83d, 0xdc08]));
    }

    // layouts.c dead/dd.0/dd，微软「ImmGetVirtualKey」。输入法占的键不能吃掉重音。
    #[test]
    fn process_key_between_dead_keys() {
        let mut q = Queue::default();
        q.layout = Some(Arc::new(fixture()));
        let filter = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        for (vk, posted) in [(0xde, true), (0xe5, false), (69, true), (0xde, true), (0xde, true), (69, true)] {
            let m = Message { message: WM_KEYDOWN, hwnd: 1, wparam: vk, lparam: 1, time: 0, pt: (0, 0) };
            assert_eq!(q.translate(&m), (true, posted));
        }
        let actual: Vec<_> = std::iter::from_fn(|| q.take(filter, true)).map(|m| (m.message, m.wparam)).collect();
        assert_eq!(
            actual,
            [(0x103, 180), (WM_CHAR, 233), (0x103, 180), (WM_CHAR, 180), (WM_CHAR, 180), (WM_CHAR, 101)]
        );
    }

    #[test]
    fn messages_keep_order_and_physical_scan() {
        let mut q = Queue::default();
        q.layout = Some(Arc::new(fixture()));
        let filter = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        for vk in [0xde, 88, 88] {
            let m = Message { message: WM_KEYDOWN, hwnd: 1, wparam: vk, lparam: 0x2d0001, time: 7, pt: (0, 0) };
            assert_eq!(q.translate(&m), (true, true));
        }
        for (kind, unit) in
            [(0x103, 180), (WM_CHAR, 180), (WM_CHAR, 120), (WM_CHAR, 0xd83d), (WM_CHAR, 0xdc08), (WM_CHAR, 33)]
        {
            assert_eq!(q.take(filter, true).map(|m| (m.message, m.wparam, m.lparam)), Some((kind, unit, 0x2d0001)));
        }
        assert!(q.take(filter, true).is_none());
    }

    #[test]
    fn french_position_does_not_leave_a_phantom_minus() {
        let t = Table::build(0x40c, [(0, b'Q'), (1, b'A'), (2, b'1'), (3, 0xbb)], |code, m, _| {
            Some((
                vec![match code {
                    0 => 97,
                    1 => 113,
                    2 if m & 1 == 0 => 38,
                    2 => 49,
                    _ => 45,
                }],
                0,
            ))
        });
        assert_eq!(t.map(65, 0), 0x10);
        assert_eq!(t.map(49, 2), 38);
        assert_eq!(t.scan(49), 0x131);
        assert_eq!(t.map(0xbd, 2), 0);
    }

    // layouts.c key/65 的 16 档，w_keyboard.h 的 numlock_numpad5：
    // NumLock 不改变已经指定的虚拟键。Shift 和 Alt 不能把数字送进字符队列。
    #[test]
    fn keypad_modifiers() {
        let t = Table::us();
        for lock in [0, 1] {
            for m in 0..16 {
                let mut keys = [0u8; 256];
                keys[0x90] = lock;
                keys[VK_CAPITAL] = m >> 3;
                for bit in 0..3 {
                    keys[0x10 + bit] = (m >> bit & 1) << 7;
                }
                let want = if m & 7 == 0 { &[53u16][..] } else { &[] };
                assert_eq!(t.type_key(0x65, &keys, &mut Dead::default()).0, want, "{m}");
                assert_eq!(character(0x65, &keys), want.first().copied());
            }
        }
    }

    // Window/input_repeat、input_ctrl_alt_a 和微软 WM_CHAR：每次投字保留那次按下的 lParam。
    #[test]
    fn altgr_repeat_in_queue() -> Result<(), &'static str> {
        use crate::input::{scan_code, Key, Keyboard};
        let mut keyboard = Keyboard::default();
        let mut q = Queue::default();
        q.layout = Some(Arc::new(Table::standard(0x407).ok_or("缺德语")?));
        let filter = Filter { window: Window::Any, first: 0, last: 0, kinds: 0 };
        for (vk, up) in [
            (VK_LCONTROL, false),
            (VK_RMENU, false),
            (b'E', false),
            (b'E', false),
            (b'E', true),
            (VK_RMENU, true),
            (VK_LCONTROL, true),
        ] {
            let (scan, extended) = scan_code(vk);
            let (message, wparam, lparam) = keyboard.key(Key { vk, scan, extended, up, packet: None });
            q.post_input(Message { message, wparam, lparam, hwnd: 1, time: 0, pt: (0, 0) }, vk);
        }
        let mut chars = Vec::new();
        while let Some(msg) = q.take(filter, true) {
            if msg.message == WM_CHAR {
                chars.push((msg.wparam, msg.lparam));
            } else {
                if msg.message == WM_KEYDOWN && msg.wparam == 69 {
                    assert!(q.keys().down(VK_RMENU) && !q.keys().down(VK_LMENU));
                    assert!(q.keys().down(VK_LCONTROL) && !q.keys().down(VK_RCONTROL));
                }
                q.translate(&msg);
            }
        }
        assert_eq!(chars, [(0x20ac, 0x20120001), (0x20ac, 0x60120001)]);
        assert!(!q.keys().down(VK_MENU) && !q.keys().down(VK_CONTROL));
        Ok(())
    }

    // layouts.c 的反查不总是正向换字的逆。死键预览后再次读取的应是同一个重音。
    #[test]
    fn standard_key_faces() -> Result<(), &'static str> {
        let es = Table::standard(0x40a).ok_or("缺西语")?;
        assert_eq!([0, 28, 31].map(|c| es.scan(c)), [0x0240, 0x02e2, 0x025f]);
        let mut state = [0; 256];
        state[VK_CAPITAL] = 1;
        assert_eq!(es.type_key(0xdc, &state, &mut Dead::default()).0, [0xba]);
        let ru = Table::standard(0x419).ok_or("缺俄语")?;
        assert_eq!(ru.scan(29), 0x025d);
        assert_eq!(ru.map(0x41, 2), 0x41);
        assert_eq!(ru.scan('ф' as u16), 0x41);
        let fr = Table::standard(0x40c).ok_or("缺法语")?;
        let mut dead = Dead::default();
        assert_eq!(fr.unicode(0xdd, 0x1a, &[0; 256], 4, 0, &mut dead), (-1, vec![94, 0]));
        state[VK_SHIFT as usize] = 128;
        assert_eq!(fr.unicode(0x65, 0x4c, &state, 4, 4, &mut dead), (0, vec![0]));
        assert_eq!(fr.unicode(69, 18, &[0; 256], 4, 0, &mut dead), (1, vec![234, 0]));
        let jp = Table::standard(0x411).ok_or("缺日语")?;
        assert_eq!(jp.map(0x16, 4), 0xe0f2);
        assert_eq!(jp.map(0xe0f1, 3), 0x1a);
        assert_eq!(jp.scan(0xff71), 0x833);
        Ok(())
    }
}
