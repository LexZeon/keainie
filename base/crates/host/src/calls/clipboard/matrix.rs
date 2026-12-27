// SPDX-License-Identifier: LGPL-2.1-or-later
//! Apple NSPasteboard，微软「Standard Clipboard Formats」「HTML Clipboard Format」「DROPFILES」。
//! 按两个方向分别给输入。只读对方的公开格式，不让底座原样保留的那一份掩盖换错的内容。
use super::super::objects::tests::{Alone, TestHost};
use super::*;
use pasteboard::{HTML, PNG, RTF, TEXT, TIFF};

type Test = Calls<TestHost, Alone>;
type Check = Result<(), String>;

fn offer(kind: &str, bytes: &[u8]) -> Offer {
    Offer { kind: kind.into(), data: Some(bytes.into()) }
}

fn from_mac(calls: &Test, offers: Vec<Offer>, files: Vec<PathBuf>, want: Format) -> Result<Vec<u8>, String> {
    let before = pasteboard::change_count().ok_or("命名板没有 changeCount")?;
    let count = pasteboard::write(offers, files, |_| {}).ok_or("命名板写不了")?;
    if count <= before {
        return Err(format!("命名板写前 {before} 写后 {count}，没换内容"));
    }
    let (_, types) = pasteboard::contents().ok_or("读不到类型")?;
    let (_, source) = formats_of(&types)
        .0
        .into_iter()
        .find(|(f, _)| f == &want)
        .ok_or_else(|| format!("{types:?} 里没有 {want:?}"))?;
    let direct = calls.read_mac(&source).ok_or_else(|| format!("读不到 {source:?}"))?;
    paste::remember();
    let saved = paste::at(count).ok_or("粘贴时没留下本次内容")?;
    assert!(paste::at(before).is_none());
    assert!(saved.windows(&source, &calls.drives).as_ref() == Some(&direct));
    Ok(direct)
}

fn from_windows(calls: &Test, format: Format, bytes: Vec<u8>) -> Check {
    let format = calls.format_number(format).ok_or("登记格式失败")?;
    {
        let mut board = calls.clipboard.board();
        let err = |code: u32| format!("剪贴板错误 {code}");
        board.rules.open(0, 1).map_err(err)?;
        board.rules.empty(1).map_err(err)?;
        board.rules.set(format, Some(bytes.into()), 0, |_| true).map_err(err)?;
        board.rules.close(1, 0x409).map_err(err)?;
    }
    let before = pasteboard::change_count().ok_or("发布前没有 changeCount")?;
    calls.publish();
    if pasteboard::change_count().is_none_or(|n| n <= before) {
        return Err("发布后板没变".into());
    }
    Ok(())
}

// W3C PNG，一行两点，不透明红、半透明绿。和下面的 TIFF 各自独立。
const SAMPLE: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 6, 0, 0, 0, 244, 34, 127,
    138, 0, 0, 0, 15, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 8, 27, 0, 16, 121, 3, 126, 125, 99, 206,
    215, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn picture() -> convert::Picture {
    convert::Picture { width: 2, height: 1, pixels: vec![0xffff0000, 0x8000ff00], alpha: true }
}

#[test]
fn pixels_survive_image_io_and_dib() {
    let image = picture();
    for bytes in [SAMPLE, &convert::to_tiff(&image)] {
        assert_eq!(pasteboard::picture(bytes), Some(image.clone()));
    }
    assert_eq!(convert::from_dib(&convert::to_dib_v5(&image)), Some(image.clone()));
    assert_eq!(convert::from_dib(&convert::to_dib(&image)).map(|p| p.pixels), Some(vec![0xff0000, 0x7fff7f]));
}

#[test]
#[ignore = "需要 Mac 剪贴板服务，单独运行，用本次测试自己的命名板"]
fn named_board_both_ways() -> Check {
    let pasteboard::Board::Named(name) = pasteboard::board() else { return Err("拒绝碰通用剪贴板".into()) };
    println!("板 {name}");
    let calls = Test::new(Alone, crate::pages::MacPages::without_low());
    for text in ["中文\n第二行", "😀🦀", &"多行😀\n".repeat(131072)] {
        let windows = convert::windows_text(text);
        let format = Format::Number(CF_UNICODETEXT);
        let bytes = from_mac(&calls, vec![offer(TEXT, text.as_bytes())], vec![], format.clone())?;
        assert_eq!(bytes.len(), windows.len());
        assert!(bytes == windows);
        from_windows(&calls, format, windows)?;
        assert!(pasteboard::text().as_deref() == Some(text));
        println!("双向 纯文字 {} 字节", text.len());
    }
    let html = "<b>字😀</b>";
    let rtf = br"{\rtf1\ansi test}";
    for (kind, format, mac, win) in [
        (HTML, HTML_FORMAT, html.as_bytes(), convert::windows_html(html)),
        (RTF, RTF_FORMAT, rtf.as_slice(), rtf.to_vec()),
        (PNG, PNG_FORMAT, SAMPLE, SAMPLE.to_vec()),
    ] {
        let f = Format::name(format);
        assert_eq!(from_mac(&calls, vec![offer(kind, mac)], vec![], f.clone())?, win);
        let expected = if kind == HTML { convert::mac_html(&win).into_bytes() } else { mac.to_vec() };
        from_windows(&calls, f, win)?;
        assert_eq!(pasteboard::data(kind), Some(expected));
        println!("双向 {kind}");
    }
    let image = picture();
    let tiff = convert::to_tiff(&image);
    for (label, items) in [
        ("PNG", vec![offer(PNG, SAMPLE)]),
        ("TIFF", vec![offer(TIFF, &tiff)]),
        ("模拟截图", vec![offer(PNG, SAMPLE), offer(TIFF, &tiff)]),
    ] {
        for format in [CF_DIBV5, CF_DIB] {
            let data = from_mac(&calls, items.clone(), vec![], Format::Number(format))?;
            assert_eq!(data, if format == CF_DIBV5 { convert::to_dib_v5(&image) } else { convert::to_dib(&image) });
            from_windows(&calls, Format::Number(format), data.clone())?;
            let actual = pasteboard::data(TIFF).and_then(|b| pasteboard::picture(&b)).ok_or("TIFF 读不了")?;
            let mut expected = convert::from_dib(&data).ok_or("DIB 读不了")?;
            if !expected.alpha {
                for p in &mut expected.pixels {
                    *p |= 0xff000000;
                }
            }
            assert_eq!(actual, expected);
            println!("双向 {label} 格式 {format}");
        }
    }
    check_files(&calls, true)
}

/// 只核对交界处的字节。和上面的实板测试分开，没用 NSPasteboard。
#[test]
fn public_formats_both_ways() -> Check {
    use paste::Paste;
    let calls = Test::new(Alone, crate::pages::MacPages::without_low());
    let mut samples = vec![];
    for s in ["中文\n换行", "😃", &"很长😀\n".repeat(131072)] {
        let windows: Vec<u8> = s.replace('\n', "\r\n").encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        samples.push((TEXT, s.as_bytes().to_vec(), Format::Number(CF_UNICODETEXT), windows));
    }
    let html = "<p>你好🦀</p>";
    samples.push((HTML, html.as_bytes().to_vec(), Format::name(HTML_FORMAT), convert::windows_html(html)));
    let rtf = br"{\rtf1\ansi test}";
    samples.push((RTF, rtf.to_vec(), Format::name(RTF_FORMAT), rtf.to_vec()));
    samples.push((PNG, SAMPLE.to_vec(), Format::name(PNG_FORMAT), SAMPLE.to_vec()));
    let img = picture();
    samples.push((TIFF, convert::to_tiff(&img), Format::Number(CF_DIBV5), convert::to_dib_v5(&img)));
    for (kind, bytes, format, win) in samples {
        let types = [kind.to_string()];
        let source = formats_of(&types).0.into_iter().find(|(f, _)| *f == format).ok_or("缺格式")?.1;
        let id = calls.format_number(format).ok_or("登记格式失败")?;
        let mut p = Paste::default();
        if kind == TEXT {
            p.text = Some(String::from_utf8_lossy(&bytes).into_owned());
        } else {
            p.data.push((kind.into(), bytes.clone()));
        }
        let data = p.windows(&source, &calls.drives).ok_or("转到 Windows 失败")?;
        assert!(data == win, "{kind} 到 Windows");
        let entries = [Entry { format: id, source: Source::Program, data: Some(win.into()), handle: 0, serial: 1 }];
        let src = calls.source_of(kind, &entries).ok_or("反向缺格式")?;
        let mac =
            calls.for_mac(kind, src.format, src.data.as_deref().ok_or("没有数据")?, &entries).ok_or("到 Mac 失败")?;
        if kind == HTML {
            assert!(String::from_utf8_lossy(&mac).contains(html));
        } else {
            assert!(mac == bytes, "{kind} 到 Mac");
        }
        println!("{kind} 双向 {} 字节", bytes.len());
    }
    let snap =
        Paste { data: vec![(PNG.into(), SAMPLE.to_vec()), (TIFF.into(), convert::to_tiff(&img))], ..Paste::default() };
    for (f, how) in formats_of(&[PNG.into(), TIFF.into()]).0 {
        let bytes = snap.windows(&how, &calls.drives).ok_or("截图转换失败")?;
        match f {
            Format::Number(CF_DIBV5) => assert_eq!(bytes, convert::to_dib_v5(&img)),
            Format::Number(CF_DIB) => assert_eq!(bytes, convert::to_dib(&img)),
            _ => assert_eq!(bytes, SAMPLE),
        }
    }
    Ok(())
}

#[test]
fn file_lists_both_ways() -> Check {
    let calls = Test::new(Alone, crate::pages::MacPages::without_low());
    check_files(&calls, false)
}

fn check_files(calls: &Test, board: bool) -> Check {
    let root = std::env::temp_dir().join(format!("macfeel-files-{}", std::process::id()));
    let io = |e: std::io::Error| e.to_string();
    std::fs::create_dir(&root).map_err(io)?;
    let root = root.canonicalize().map_err(io)?;
    for file in ["一 1%.txt", "二.txt"] {
        std::fs::write(root.join(file), b"x").map_err(io)?;
    }
    std::fs::create_dir(root.join("目录")).map_err(io)?;
    calls.drives.set(b'W', root.clone());
    for list in [vec!["一 1%.txt"], vec!["一 1%.txt", "二.txt"], vec!["目录"]] {
        let files: Vec<_> = list.iter().map(|s| root.join(s)).collect();
        let win = convert::to_drop(&list.iter().map(|s| format!(r"W:\{s}")).collect::<Vec<_>>());
        if board {
            assert_eq!(from_mac(calls, vec![], files.clone(), Format::Number(CF_HDROP))?, win);
            from_windows(calls, Format::Number(CF_HDROP), win.clone())?;
            assert_eq!(pasteboard::files(), files);
        }
        let p = paste::Paste { files: files.clone(), ..paste::Paste::default() };
        assert_eq!(p.windows(&ReadAs::Files, &calls.drives), Some(win.clone()));
        assert_eq!(calls.mac_paths(&win), files);
        println!("CF_HDROP 双向 {list:?}");
    }
    let mixed = paste::Paste { files: vec![root.join("二.txt"), root.join("bad?.txt")], ..paste::Paste::default() };
    assert_eq!(mixed.windows(&ReadAs::Files, &calls.drives), None);
    let missing = convert::to_drop(&[r"W:\二.txt".into(), r"W:\没有.txt".into()]);
    assert!(calls.mac_paths(&missing).is_empty());
    if board {
        pasteboard::write(Vec::new(), Vec::new(), |_| {});
    }
    std::fs::remove_dir_all(root).map_err(io)?;
    Ok(())
}
