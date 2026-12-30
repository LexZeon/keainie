// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0306 的目录筛选。用同一批盘上的文件，量读目录到拼好 FILE_NAMES_INFORMATION，核对名字和次序。
use base_nt::file::Storage;
use base_nt::listing::{Ask, Cursor, FILE_NAMES_INFORMATION};
use base_nt::Status;
use std::{fs, io, path::PathBuf, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(std::env::var("KEAINIE_HOME")?).join("listing-masks");
    let names: Vec<_> = (0..4096)
        .map(|i| {
            let ext = if i % 8 == 0 { "TxT" } else { "dat" };
            format!("项目-volume-{i:04}-snapshot.{ext}")
        })
        .collect();
    if std::env::args().nth(1).as_deref() == Some("prepare") {
        fs::create_dir(&dir)?;
        for name in names {
            fs::File::create_new(dir.join(name))?;
        }
        return Ok(());
    }
    let folder = base_host::files::wrap(fs::File::open(dir)?.into(), false)?;
    for mask in [
        "*",
        "项目-VOLUME-0000-snapshot.txt",
        "*.txt",
        "*snapshot*",
        "*目*00*shot*.txt",
        "*volume*shot*txt*",
        "*volume*shot*.dat",
        "项目-Volume-0*.dat",
        "<.txt",
        "*->>>>-snapshot.txt",
        "<.dat",
        "*->>>>-snapshot.dat",
        "*\"*",
    ] {
        let mut expected = Vec::new();
        if matches!(mask, "*" | "*\"*") {
            expected.extend([".", ".."]);
        }
        expected.extend(names.iter().enumerate().filter_map(|(i, name)| {
            let take = match mask {
                "*" | "*\"*" | "*snapshot*" => true,
                "*volume*shot*.dat" | "<.dat" | "*->>>>-snapshot.dat" => i % 8 != 0,
                "*目*00*shot*.txt" => i % 8 == 0 && format!("{i:04}").contains("00"),
                "项目-VOLUME-0000-snapshot.txt" => i == 0,
                "项目-Volume-0*.dat" => i < 1000 && i % 8 != 0,
                _ => i % 8 == 0,
            };
            take.then_some(name.as_str())
        }));
        let ask = Ask {
            class: FILE_NAMES_INFORMATION,
            length: 1024 * 1024,
            single: false,
            mask: Some(mask.encode_utf16().collect()),
            restart: false,
        };
        let mut times = Vec::new();
        for round in 0..6 {
            let mut cursor = Cursor::default();
            let start = Instant::now();
            let result =
                cursor.ask_filtered(&ask, |keep| folder.storage().entries(keep)).map_err(|s| format!("{s:?}"))?;
            let elapsed = start.elapsed().as_micros();
            if result.status != Status::SUCCESS || result.information != result.bytes.len() as u64 {
                return Err(format!("{mask} 返回状态或长度不符").into());
            }
            // q_listdir.h 的第 12 类。只跳过条目间的补齐，最后一条不补。
            let mut rest = result.bytes.as_slice();
            for (i, name) in expected.iter().enumerate() {
                let fixed = rest.first_chunk::<12>().ok_or_else(|| io::Error::other("缺目录项"))?;
                let step = u32::from_le_bytes([fixed[0], fixed[1], fixed[2], fixed[3]]) as usize;
                let length = u32::from_le_bytes([fixed[8], fixed[9], fixed[10], fixed[11]]) as usize;
                let bytes: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
                let last = i + 1 == expected.len();
                let want = if last { 0 } else { (12 + length).next_multiple_of(8) };
                if step != want || rest.get(12..12 + length) != Some(&bytes) || (last && rest.len() != 12 + length) {
                    return Err(format!("{mask} 第 {} 项应为 {name}", i + 1).into());
                }
                rest = rest.get(step..).ok_or_else(|| io::Error::other("目录项偏移越界"))?;
            }
            if round != 0 {
                times.push(elapsed);
            }
        }
        times.sort_unstable();
        println!("{mask}\t{}\t{}", expected.len(), times[2]);
    }
    paged(folder.storage(), &names)
}

/// q_listdir.h 的 c63_chain、end。按原名预先拼好第 12 类的每一页，查完逐字节核对。
fn paged(folder: &impl Storage, names: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let ask = Ask { class: FILE_NAMES_INFORMATION, length: 4096, single: false, mask: None, restart: false };
    let mut expected = Vec::new();
    let mut page = Vec::new();
    let mut previous = 0;
    for name in [".", ".."].into_iter().chain(names.iter().map(String::as_str)) {
        let bytes: Vec<_> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let next = page.len().next_multiple_of(8);
        if next + 12 + bytes.len() > ask.length as usize {
            expected.push(std::mem::take(&mut page));
        } else if !page.is_empty() {
            page[previous..previous + 4].copy_from_slice(&((next - previous) as u32).to_le_bytes());
            page.resize(next, 0);
        }
        previous = page.len();
        page.extend([0; 8]);
        page.extend((bytes.len() as u32).to_le_bytes());
        page.extend(bytes);
    }
    expected.push(page);
    let mut times = Vec::new();
    for round in 0..6 {
        let mut cursor = Cursor::default();
        let mut pages = Vec::with_capacity(expected.len());
        let start = Instant::now();
        for _ in &expected {
            pages.push(cursor.ask(&ask, |keep| folder.entries(keep)).map_err(|s| format!("{s:?}"))?);
        }
        let end = cursor.ask(&ask, |_| Err(Status::NO_SUCH_FILE)).map_err(|s| format!("{s:?}"))?;
        let elapsed = start.elapsed().as_micros();
        for (i, (got, want)) in pages.iter().zip(&expected).enumerate() {
            if got.status != Status::SUCCESS || got.information != want.len() as u64 || got.bytes != *want {
                return Err(format!("第 {} 页不符", i + 1).into());
            }
        }
        if end.status != Status::NO_MORE_FILES || end.information != 0 || !end.bytes.is_empty() {
            return Err("分页结束状态不符".into());
        }
        if round != 0 {
            times.push(elapsed);
        }
    }
    times.sort_unstable();
    println!("分页\t{}\t{}", expected.len(), times[2]);
    Ok(())
}
