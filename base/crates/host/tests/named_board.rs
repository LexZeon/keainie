// SPDX-License-Identifier: LGPL-2.1-or-later
//! NSPasteboardItemDataProvider 的同步兑现要在 Mac 主线程上。libtest 的单线程也是后台线程。
mod waits;
use base_host::cocoa::pasteboard::{self, *};
use base_host::main_thread::{hand_off, is_main};
use base_nt::clipboard::convert;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

fn main() -> Result<(), String> {
    if !is_main() || !matches!(board(), Board::Named(_)) {
        return Err("只测主线程的命名板".into());
    }
    let Err(result) = hand_off(|| Err(run()));
    result
}

fn run() -> Result<(), String> {
    let calls = waits::TestCalls::new(waits::Alone, base_host::pages::MacPages::without_low());
    base_host::calls::named_board_both_ways(&calls)?;
    what_is_written_is_read_back()?;
    println!("named_board：双向和延迟兑现全过");
    Ok(())
}
/// 几条测试用同一块板，一条测试里挨个来
fn what_is_written_is_read_back() -> Result<(), String> {
    let Some(before) = change_count() else { return Err("命名板没有 changeCount".into()) };
    let raw = convert::RawName::Name("My Format".encode_utf16().collect()).to_type();
    let offer = |kind: &str, data: &[u8]| Offer { kind: kind.into(), data: Some(data.into()) };
    set_provide(Box::new(|kind: &str| match kind {
        RTF => Some(b"{\\rtf1 later}".to_vec()),
        // 主人答的时候又复制了一次
        HTML => {
            write(vec![Offer { kind: TEXT.into(), data: Some(b"again"[..].into()) }], Vec::new(), |_| ());
            Some(b"too late".to_vec())
        }
        _ => None,
    }));
    let told = Arc::new(AtomicI64::new(0));
    let tell = Arc::clone(&told);
    let root = std::env::temp_dir();
    let files = vec![root.join("图 1%.txt"), root.join("b#?.txt")];
    let offers = vec![
        offer(&raw, &[1, 0, 2]),
        offer(TEXT, "中文\n😀".as_bytes()),
        offer(HTML, b"<b>x</b>"),
        Offer { kind: RTF.into(), data: None },
    ];
    let count =
        write(offers, files.clone(), move |count| tell.store(count, Ordering::Release)).ok_or("命名板写不了")?;
    assert!(count > before);
    assert_eq!(told.load(Ordering::Acquire), count);
    let (now, kinds) = contents().ok_or("命名板没有答复")?;
    assert_eq!(now, count, "看不算改");
    let at = |kind: &str| kinds.iter().position(|k| k == kind).ok_or_else(|| format!("没有 {kind}：{kinds:?}"));
    assert!(at(&raw)? < at(TEXT)? && at(TEXT)? < at(HTML)? && at(HTML)? < at(RTF)?, "次序照放的：{kinds:?}");
    assert_eq!(data(&raw).ok_or("命名板没有答复")?, [1, 0, 2]);
    assert_eq!(text().ok_or("命名板没有答复")?, "中文\n😀");
    assert_eq!(data(RTF).ok_or("命名板没有答复")?, b"{\\rtf1 later}");
    assert_eq!(pasteboard::files(), files);
    assert_eq!(data("org.keainie.nothing"), None);
    // 要的时候又换了一份：正在要的那一件没了，不能崩，板上是新的
    write(vec![Offer { kind: HTML.into(), data: None }], Vec::new(), |_| ());
    assert_eq!(data(HTML), None);
    assert_eq!(text().as_deref(), Some("again"));
    // 起名的格式叫什么都放得上去
    let longest = "中".repeat(255);
    for name in ["中文格式", "_x", "$x", "{0000010B}", " ", "-", "1a", &longest] {
        let kind = convert::RawName::Name(name.encode_utf16().collect()).to_type();
        write(vec![offer(&kind, b"x")], Vec::new(), |_| ());
        assert_eq!(contents().ok_or("命名板没有答复")?.1, std::slice::from_ref(&kind), "{name}");
        assert_eq!(data(&kind).as_deref(), Some(&b"x"[..]), "{name}");
    }
    // 清空
    let count = change_count().ok_or("命名板没有答复")?;
    let cleared = write(Vec::new(), Vec::new(), |_| ()).ok_or("命名板没有答复")?;
    assert!(cleared > count);
    assert_eq!(contents().ok_or("命名板没有答复")?, (cleared, Vec::new()));
    assert_eq!(text(), None);
    assert!(pasteboard::files().is_empty());
    Ok(())
}
