// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真 Windows 2025 layouts.c 的 key 和 dead。没有宿主键帽可读时，
//! 用实测的键面代替 UCKeyTranslate，仍走同一套排键、死键和反查。
use super::{map_virtual_key, Table};

impl Table {
    /// 只收问过的标准布局。0411 这份答案的字母区是美式，不能据此推 106 键。
    pub fn standard(id: u16) -> Option<Self> {
        // 每档按扫描码排，依次为数字行、上排、中排（末尾加 29）、下排和 56。
        // 空白代表该档不出字。AltGr 单列，数字小键盘只换小数点。
        let (plain, shifted) = match id {
            0x409 | 0x411 => return Some(Self::build(id, [], |_, _, _| None)),
            0x407 => (
                "1234567890ß´qwertzuiopü+asdfghjklöä^#yxcvbnm,.-<",
                "!\"§$%&/()=?`QWERTZUIOPÜ*ASDFGHJKLÖÄ°'YXCVBNM;:_>",
            ),
            0x40c => (
                "&é\"'(-è_çà)=azertyuiop^$qsdfghjklmù²*wxcvbn,;:!<",
                "1234567890°+AZERTYUIOP¨£QSDFGHJKLM% µWXCVBN?./§>",
            ),
            0x40a => (
                "1234567890'¡qwertyuiop`+asdfghjklñ´ºçzxcvbnm,.-<",
                "!\"·$%&/()=?¿QWERTYUIOP^*ASDFGHJKLÑ¨ªÇZXCVBNM;:_>",
            ),
            0x419 => (
                "1234567890-=йцукенгшщзхъфывапролджэё\\ячсмитьбю.\\",
                "!\"№;%:?*()_+ЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЁ/ЯЧСМИТЬБЮ,/",
            ),
            _ => return None,
        };
        let scans = (2..=13).chain(16..=27).chain(30..=41).chain(43..=53).chain([86]);
        let mut faces = [(' ', ' '); 128];
        let mut positions = Vec::new();
        for (scan, pair) in scans.zip(plain.chars().zip(shifted.chars())) {
            faces[scan as usize] = pair;
            // 留出 Table::build 向宿主问空格的 0x31，避免跟扫描码 31 的 N 撞号。
            positions.push((0x100 | scan, map_virtual_key(scan.into(), 3) as u8));
        }
        positions.extend([(0x31, 0x20), (0x153, 0x6e)]);
        Some(Self::build(id, positions, |code, m, state| {
            let scan = code & 255;
            let shift = m & 1 != 0;
            let c = if m & 4 != 0 {
                altgr(id, scan, shift)?
            } else if code == 0x31 {
                ' '
            } else if scan == 0x53 {
                if matches!(id, 0x407 | 0x419) {
                    ','
                } else {
                    '.'
                }
            } else {
                let (a, b) = *faces.get(scan as usize)?;
                // key/30～39、标点在德、法布局也随 Caps Lock 换档。
                let caps = match id {
                    0x407 => !matches!(scan, 0x0d | 0x29 | 0x35 | 0x56),
                    0x40c => !matches!(scan, 0x29 | 0x56),
                    // 西语 key/dc 的 º 和 ª 虽有小写属性，却不受大写锁影响。
                    _ => a.is_lowercase() && b.is_uppercase(),
                };
                let ch = if shift ^ (caps && m & 2 != 0) { b } else { a };
                if ch == ' ' {
                    return Some((vec![], 0));
                }
                ch
            };
            if state != 0 {
                return Some((compose(char::from_u32(state)?, c), 0));
            }
            // 德语 AltGr 加号的 ~、法语 AltGr 加 9 的 ^ 是普通字符。
            let dead = match id {
                0x407 => matches!(c, '^' | '´' | '`'),
                0x40c => scan == 0x1a || matches!(c, '~' | '`'),
                0x40a => matches!(c, '~' | '`' | '^' | '´' | '¨'),
                _ => false,
            };
            Some(if dead { (vec![], c as u32) } else { (vec![c as u16], 0) })
        }))
    }
}

// key 第 6、7、14、15 档，Caps Lock 不换 AltGr。
fn altgr(id: u16, scan: u16, shift: bool) -> Option<char> {
    if shift {
        return (id == 0x407 && scan == 12).then_some('ẞ');
    }
    Some(match (id, scan) {
        (0x407, 3..=4) => "²³".chars().nth(usize::from(scan - 3))?,
        (0x407, 8..=12) => "{[]}\\".chars().nth(usize::from(scan - 8))?,
        (0x407, 0x10) => '@',
        (0x407, 0x1b) => '~',
        (0x407, 0x32) => 'µ',
        (0x407, 0x56) => '|',
        (0x407 | 0x40a | 0x40c, 0x12) => '€',
        (0x40c, 3..=13) => "~#{[|`\\^@]}".chars().nth(usize::from(scan - 3))?,
        (0x40c, 0x1b) => '¤',
        (0x40a, 2..=7) => "|@#~€¬".chars().nth(usize::from(scan - 2))?,
        (0x40a, 0x1a) => '[',
        (0x40a, 0x1b) => ']',
        (0x40a, 0x28) => '{',
        (0x40a, 0x29) => '\\',
        (0x40a, 0x2b) => '}',
        (0x419, 9) => '₽',
        _ => return None,
    })
}

// dead 的第二键。只合成答卷中见过的字，例如分音符接 y 能合，接 Y 不能。
fn compose(accent: char, c: char) -> Vec<u16> {
    if c == ' ' {
        return vec![accent as u16];
    }
    let (letters, joined) = match accent {
        '^' => ("aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        '´' => ("aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ"),
        '`' => ("aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        '¨' => ("aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
        '~' => ("anoANO", "ãñõÃÑÕ"),
        _ => ("", ""),
    };
    if let Some((_, ch)) = letters.chars().zip(joined.chars()).find(|&(a, _)| a == c) {
        vec![ch as u16]
    } else {
        vec![accent as u16, c as u16]
    }
}
