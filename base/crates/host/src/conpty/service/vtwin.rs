// SPDX-License-Identifier: LGPL-2.1-or-later
//! tools/nt-answers/vtwin.c：同一扇窗口依次做完整卷，改过的宽度会影响后面的题。
use super::*;
use std::fmt::Write;

// 和 asks 同序，两遍共用。
const ASKS: &[(&str, &str)] = &[
    ("什么都不说", ""),
    ("回家", "\x1b[H"),
    ("回家写字", "\x1b[H#"),
    ("五行七列", "\x1b[5;7H#"),
    ("九十九行", "\x1b[99;5H#"),
    ("到第三行", "\x1b[3d\r#"),
    ("清屏", "\x1b[2J"),
    ("清屏写字", "\x1b[2J#"),
    ("清屏回家", "\x1b[2J\x1b[H#"),
    ("回家清屏", "\x1b[H\x1b[2J#"),
    ("清两回", "\x1b[2J\x1b[2J#"),
    ("清历史", "\x1b[3J"),
    ("清屏清历史", "\x1b[H\x1b[2J\x1b[3J#"),
    ("回家清到底", "\x1b[H\x1b[J#"),
    ("半当中清到底", "\x1b[10;1H\x1b[J#"),
    ("清到头", "\x1b[10;5H\x1b[1J"),
    ("上九十九", "\x1b[99A\r#"),
    ("下九十九", "\x1b[5;1H\x1b[99B\r#"),
    ("上三下一", "\x1b[3A\x1b[B\r#"),
    ("上几行头", "\x1b[99F#"),
    ("下几行头", "\x1b[H\x1b[99E#"),
    ("顶上再往上", "\x1b[H\x1bM#"),
    ("顶上再往上三回", "\x1b[H\x1bM\x1bM\x1bM#"),
    ("底下再往下", "\r\n#\r\n#\r\n#"),
    ("底下换行符", "\x1bD\r#"),
    ("滚上去两行", "\x1b[2S"),
    ("滚下来两行", "\x1b[2T"),
    ("插三行", "\x1b[5;1H\x1b[3L#"),
    ("删三行", "\x1b[5;1H\x1b[3M#"),
    ("边距", "\x1b[5;10r#"),
    ("边距里换行", "\x1b[5;10r\x1b[10;1H\n#\n\r#"),
    ("边距里往上", "\x1b[5;10r\x1b[5;1H\x1bM#"),
    ("边距从头", "\x1b[1;10r\x1b[10;1H\n#\n\r#"),
    ("边距到底", "\x1b[5;30r\x1b[30;1H\n#\n\r#"),
    ("边距外换行", "\x1b[5;10r\x1b[30;1H\n#\n\r#"),
    ("原点", "\x1b[5;10r\x1b[?6h\x1b[H#\x1b[99;1H#"),
    ("边距滚", "\x1b[5;10r\x1b[2S"),
    ("边距收回", "\x1b[5;10r\x1b[r#"),
    ("问光标", "\x1b[6n"),
    ("回家问光标", "\x1b[3;4H\x1b[6n"),
    ("底下问光标", "\x1b[999;999H\x1b[6n"),
    ("存取光标", "\x1b[5;5H\x1b7\r\n\x1b[H\x1b8#"),
    ("存了又滚", "\x1b7\r\n\r\n\r\n\x1b8\r#"),
    ("存取光标二", "\x1b[5;5H\x1b[s\x1b[H\x1b[u#"),
    ("另一屏", "\x1b[?1049h#"),
    ("另一屏回家", "\x1b[?1049h\x1b[H#\x1b[99;1H#"),
    ("另一屏滚", "\x1b[?1049h\x1b[30;1H#\r\n#\r\n#"),
    ("另一屏回来", "\x1b[?1049h\x1b[H###\r\n#\x1b[?1049l#"),
    ("另一屏清屏", "\x1b[?1049h\x1b[H#\x1b[2J#\x1b[?1049l"),
    ("四十七", "\x1b[?47h\x1b[H#\x1b[?47l"),
    ("软复位", "\x1b[5;10r\x1b[31m\x1b[!p#"),
    ("硬复位", "\x1b[31m\x1bc#"),
    ("改大小", "\x1b[8;40;100t"),
    ("填满", "\x1b#8"),
    ("长行", "\x1b[30;119Habc"),
    ("长行到底", "\x1b[30;119Habcdef\x1b[30;119Hxyz"),
    ("擦字插字", "\x1b[30;1H\x1b[2P\x1b[1@#"),
];

fn set(s: &mut Screen, words: &[u32]) -> Result<(), Status> {
    s.set(&words.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>())
}

// vtwin 的 fresh 和借来的 WCMD_clear_screen 都是先填字、填色，再把光标放回左上角。
fn clear(s: &mut Screen) -> Result<(), Status> {
    let count = s.grid.cells.len() as u32;
    for (kind, value) in [(0, 32), (1, 7 << 16)] {
        let b = [0, 0, kind, count, 0, value].map(u32::to_le_bytes);
        s.control(End::Output, console::FILL_OUTPUT, 4, b.as_flattened())?;
    }
    set(s, &[2, 0, 0])
}

fn put(s: &mut Screen, say: &str) -> Result<(), Status> {
    let input = say.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    s.control(End::Output, console::WRITE_CONSOLE, 0, &input)?;
    Ok(())
}

fn fresh(s: &mut Screen, lines: u8) -> Result<(), Status> {
    s.print("\x1b[?1049l\x1b[!p\x1b[r");
    clear(s)?;
    // 改成 100 列以后，探针仍然请求 120 列，忽略失败。
    let result = set(s, &[16, 0, 0, 0, 0, 0, 119 | 29 << 16]);
    if s.grid.w >= 120 {
        result?;
    } else {
        assert_eq!(result, Err(Status::INVALID_PARAMETER));
    }
    s.events.clear();
    for i in 0..lines {
        s.print(&format!("{}{i:03}{}", char::from(b'a' + i / 10), if i + 1 < lines { "\r\n" } else { "" }));
    }
    Ok(())
}

// 同 show：只看前 240 行的首字，连续相同的合在一起，再读回键盘队列里的答复。
fn show(s: &mut Screen, name: &str) -> Result<String, std::fmt::Error> {
    let g = &s.grid;
    let [l, t, r, d] = g.win;
    let mut line =
        format!("{name}\t缓冲{}×{} 窗口{l},{t}-{r},{d} 光标{},{} 色{:x} |", g.w, g.h, g.x.min(g.w - 1), g.y, g.attr);
    let mut start = 0;
    let end = g.h.min(240);
    while start < end {
        let c = g.cells[g.at(0, start)].scalar;
        let mut next = start + 1;
        while next < end && g.cells[g.at(0, next)].scalar == c {
            next += 1;
        }
        if c > 32 {
            write!(line, " {start}-{}{}", next - 1, char::from(c as u8))?;
        }
        start = next;
    }
    for e in s.events.drain(..) {
        if e[0] == 1 && e[4] != 0 && e[14] != 0 {
            if e[14] < 32 {
                write!(line, " <{:02x}>", e[14])?;
            } else {
                line.push(e[14].into());
            }
        }
    }
    Ok(line)
}

#[test]
fn windows_2025() -> Result<(), Status> {
    let mut s = Screen::new((120, 9001));
    s.hwnd = Some(1);
    let mut answers = include_str!("../../../../../../tools/nt-answers/vtwin/windows-2025.tsv").lines();
    // 首行是进程退出码。这里核对卷面格式，没启动子进程。
    assert_eq!(answers.next(), Some("退出\t0"));
    let mut check = |s: &mut Screen, name: &str| {
        let line = show(s, name);
        assert_eq!(line.as_deref().ok(), answers.next(), "{name}");
    };
    for lines in [100, 10] {
        for &(name, say) in ASKS {
            fresh(&mut s, lines)?;
            put(&mut s, say)?;
            check(&mut s, &format!("{lines}/{name}"));
        }
    }
    for group in ["翻回去", "放光标"] {
        for (i, say) in ["", "#", "\x1b[H#", "\x1b[2J#", "\x1b[6n", "\r\n#"].into_iter().enumerate() {
            fresh(&mut s, 100)?;
            if group == "翻回去" {
                assert_eq!(set(&mut s, &[16, 0, 0, 0, 0, 20 << 16, 119 | 49 << 16]), Err(Status::INVALID_PARAMETER));
            } else {
                set(&mut s, &[2, 0, 3 | 40 << 16])?;
            }
            put(&mut s, say)?;
            check(&mut s, &format!("{group}/{i}"));
        }
    }
    fresh(&mut s, 100)?;
    clear(&mut s)?;
    check(&mut s, "cls");
    fresh(&mut s, 10)?;
    set(&mut s, &[4, 0, 0, 120 | 60 << 16])?;
    for i in 0..90 {
        s.print(if i % 2 == 1 { "\r\nx" } else { "\r\ny" });
    }
    check(&mut s, "缓冲写满");
    s.print("\x1b[2J#");
    check(&mut s, "缓冲写满清屏");
    s.print("\x1b[H@");
    check(&mut s, "缓冲写满回家");
    assert_eq!(answers.next(), None);
    Ok(())
}

// vtwin 的「翻回去」在改宽以后没能设成 120 列。另用有效矩形检查屏外光标。
// 依据「SetConsoleCursorPosition」和「Console Virtual Terminal Sequences」。
#[test]
fn outside() -> Result<(), Status> {
    let mut s = Screen::new((120, 9001));
    s.hwnd = Some(1);
    fresh(&mut s, 100)?;
    set(&mut s, &[16, 0, 0, 0, 0, 20 << 16, 119 | 49 << 16])?;
    assert_eq!(s.grid.win[1], 20);
    s.print("\x1b[H#");
    assert_eq!(s.grid.y, 70);
    assert_eq!(s.grid.cells[s.grid.at(0, 70)].scalar, 35);
    Ok(())
}

// conkeys「plain/20、25」：关着转义时写出的四个字，也算最后一行有字。
#[test]
fn conkeys_clear() -> Result<(), Status> {
    let mut s = Screen::new((120, 9001));
    s.hwnd = Some(1);
    set(&mut s, &[16, 0, 0, 0, 0, 0, 119 | 29 << 16])?;
    set(&mut s, &[2, 0, 4 | 2 << 16])?;
    s.grid.mode = 3;
    s.print("\x1b[2J");
    assert_eq!((s.grid.x, s.grid.y), (8, 2));
    s.grid.mode = 7;
    s.print("\x1b[2J\x1b[H");
    assert_eq!((s.grid.x, s.grid.y, s.grid.win), (0, 3, [0, 3, 119, 32]));
    assert!(s.grid.cells.bytes() < 120 * 30 * size_of::<grid::Cell>());
    Ok(())
}
