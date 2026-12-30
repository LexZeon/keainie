// SPDX-License-Identifier: LGPL-2.1-or-later
//! 稀疏文件：清零只动说的那几个字节，问哪几段有数据不漏、不挪当前位置（`tools/nt-answers/filefacts.c` 的 zero_*、ranges_*）。
//! 另有盖写以后的属性（replace_*）和太长的名字（long_*）。
use super::*;
use crate::winmeta::Overwrite;
use base_nt::control::disk;
use std::fs;

const KIB: usize = 1 << 10;

fn opened(path: &std::path::Path) -> io::Result<File<MacFile>> {
    wrap(fs::File::options().read(true).write(true).open(path)?.into(), true)
}

/// 首尾不齐一块的、不到一块的、正好整块的、越过文件尾的：和在内存里清的一样，文件不变长，映射看到的也一样
#[test]
fn zeroing_touches_only_the_range() -> io::Result<()> {
    let root = empty_folder("zero-range");
    let path = root.join("doc");
    let whole: Vec<u8> = (0..300 * KIB).map(|i| (i % 251) as u8 + 1).collect();
    let ranges =
        [(0, 1), (5, 4096), (4095, 4097), (4096, 8192), (100, 200_001), (65_536, 300 * KIB), (299 * KIB, 1 << 30)];
    for sparse in [false, true] {
        for (from, to) in ranges {
            fs::write(&path, &whole)?;
            let file = opened(&path)?;
            if sparse {
                assert_eq!(file.storage().set_sparse(true), Ok(()));
            }
            file.storage().set_position(7);
            assert_eq!(file.storage().zero(from as u64, to as u64), Ok(()));
            let mut expected = whole.clone();
            expected[from..to.min(whole.len())].fill(0);
            assert!(fs::read(&path)? == expected, "{sparse} {from} {to}");
            assert_eq!(file.storage().position(), 7);
        }
    }
    fs::remove_dir_all(root)
}

/// 有数据的每个字节都落在答的段里；普通文件整段都算；位置不动
#[test]
fn ranges_cover_all_data() -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    let root = empty_folder("sparse-ranges");
    let path = root.join("doc");
    fs::write(&path, b"")?;
    let file = opened(&path)?;
    let disk = file.storage();
    let direct = fs::File::options().write(true).open(&path)?;
    let size = 64u64 << 20;
    direct.set_len(size)?;
    disk.set_position(9);
    assert_eq!(disk.allocated(0, u64::MAX, 9), Ok(vec![(0, size)]), "普通文件");
    assert_eq!(disk.compressed_size(), Ok(size));
    assert_eq!(disk.set_sparse(true), Ok(()));
    let written = [0u64, 70_000, 5 << 20, (40 << 20) + 13, size - 1];
    for at in written {
        direct.write_all_at(b"x", at)?;
    }
    let found = disk.allocated(0, size, 100).map_err(|e| io::Error::other(format!("{e:?}")))?;
    for at in written {
        assert!(found.iter().any(|(start, length)| (*start..start + length).contains(&at)), "{at} {found:?}");
    }
    assert!(found.windows(2).all(|two| two[0].0 + two[0].1 < two[1].0), "挨着的连起来 {found:?}");
    assert_eq!(disk.allocated(3, 10, 9), Ok(vec![(3, 7)]), "照问的裁");
    assert_eq!(disk.allocated(size, size + 9, 9), Ok(Vec::new()));
    assert_eq!(disk.position(), 9);
    fs::remove_dir_all(root)
}

/// 放得下几段给几段，还有的答 80000005；权限、参数不对的什么都不动
#[test]
fn commands_check_before_acting() -> io::Result<()> {
    use base_nt::file::{FILE_READ_DATA, FILE_WRITE_DATA};
    let root = empty_folder("sparse-commands");
    let path = root.join("doc");
    fs::write(&path, vec![b'x'; 5000])?;
    let file = opened(&path)?;
    let ask = |access, code, numbers: &[i64], room| {
        let input: Vec<u8> = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
        disk::control(&file, access, code, &input, room)
    };
    const ZERO: u32 = 0x980C8;
    const RANGES: u32 = 0x940CF;
    assert_eq!(ask(FILE_READ_DATA, ZERO, &[0, 100], 0), Err(Status::ACCESS_DENIED));
    for wrong in [&[100, 0][..], &[-1, 100], &[0]] {
        assert_eq!(ask(FILE_WRITE_DATA, ZERO, wrong, 0), Err(Status::INVALID_PARAMETER));
    }
    assert!(fs::read(&path)?.iter().all(|b| *b == b'x'));
    assert_eq!(ask(FILE_WRITE_DATA, RANGES, &[0, 5000], 16), Err(Status::ACCESS_DENIED));
    assert_eq!(ask(FILE_READ_DATA, RANGES, &[0, 5000], 15), Err(Status::BUFFER_TOO_SMALL));
    let one = [0i64.to_le_bytes(), 5000i64.to_le_bytes()].concat();
    assert_eq!(ask(FILE_READ_DATA, RANGES, &[0, 1 << 40], 16), Ok((Status::SUCCESS, one)));
    fs::remove_dir_all(root)
}

/// 旧属性、给的、是不是 FILE_SUPERSEDE、清空以后的属性（replace_*）
#[test]
fn overwriting_leaves_the_attributes_windows_does() -> io::Result<()> {
    const DENIED: u32 = 0;
    let cases = [
        (0x80, 0x80, false, 0x20),
        (0x20, 0x100, false, 0x120),
        (0x100, 0x80, false, 0x120),
        (0x100, 0x80, true, 0x120),
        (0x2000, 0x80, false, 0x2020),
        (0x2000, 0x80, true, 0x20),
        (0x2, 0x80, false, DENIED),
        (0x2, 0x2, false, 0x22),
        (0x6, 0x2, false, DENIED),
        (0x6, 0x6, true, 0x26),
        (0x4, 0x1, false, DENIED),
        (0x20, 0x1, false, 0x21),
    ];
    let root = empty_folder("overwrite-attributes");
    for (i, (old, given, supersede, after)) in cases.into_iter().enumerate() {
        let path = root.join(i.to_string());
        fs::write(&path, "old")?;
        let file = opened(&path)?;
        let set = base_nt::file::SetBasic { attributes: Some(old), ..Default::default() };
        assert_eq!(file.storage().set_basic(set), Ok(()));
        let over = Overwrite { given, supersede };
        let now = crate::winmeta::check_overwrite(file.storage().raw(), &file.storage().stat().unwrap(), over);
        if after == DENIED {
            assert_eq!(now, Err(Status::ACCESS_DENIED), "{i}");
            continue;
        }
        crate::winmeta::overwritten(file.storage().raw(), now.unwrap(), over);
        let basic = file.storage().basic().unwrap();
        assert_eq!(u32::from_le_bytes(basic[32..36].try_into().unwrap()), after, "{i}");
    }
    for i in 0..cases.len() {
        fs::set_permissions(root.join(i.to_string()), std::os::unix::fs::PermissionsExt::from_mode(0o644))?;
    }
    fs::remove_dir_all(root)
}

/// 一段 255 个字的能建，256 个的是写不得；中间一段太长的是没有这个文件夹
#[test]
fn a_name_part_has_a_limit() -> io::Result<()> {
    let root = empty_folder("long-part");
    let drives = Drives::default();
    drives.set(b'D', root.clone());
    let at = |parts: &[&str]| base_nt::dos::FilePath {
        drive: b'D',
        parts: parts.iter().map(|part| part.encode_utf16().collect()).collect(),
        must_be_folder: false,
    };
    let (fits, long) = ("长".repeat(255), "长".repeat(256));
    assert!(matches!(locate(&drives, &at(&[&fits])), Ok(Place::Missing { .. })));
    fs::write(root.join(&fits), "x")?;
    assert!(matches!(locate(&drives, &at(&[&fits])), Ok(Place::Found(_))));
    assert_eq!(locate(&drives, &at(&[&long])).err(), Some(Status::OBJECT_NAME_INVALID));
    assert_eq!(locate(&drives, &at(&[&long, "x"])).err(), Some(Status::OBJECT_PATH_NOT_FOUND));
    fs::remove_dir_all(root)
}

/// 一条线程在问哪几段有数据，另一条同时用同一个句柄挪位置、问位置：问数据段借用了当前位置，挪的不能给它放回去，
/// 不然接着读写就到了别的地方。真 Windows 上同步句柄的每件事排着队做（文档「Synchronous and Asynchronous I/O」）
#[cfg(target_arch = "x86_64")]
#[test]
fn asking_ranges_does_not_undo_a_seek() -> io::Result<()> {
    use base_nt::file::{FileInformation, FILE_POSITION_INFORMATION, FILE_READ_DATA};
    use base_nt::handles::Handles;
    use base_nt::Object;
    use std::os::unix::fs::FileExt;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let root = empty_folder("sparse-seek");
    let path = root.join("doc");
    fs::write(&path, b"")?;
    let direct = fs::File::options().write(true).open(&path)?;
    direct.set_len(64 << 20)?;
    for at in 0..256u64 {
        direct.write_all_at(b"x", at << 18)?;
    }
    let file = Arc::new(opened(&path)?);
    assert_eq!(file.storage().set_sparse(true), Ok(()));
    let handles = Handles::<Object<crate::run::Mac>>::default();
    let handle = handles.insert(Object::File(file.clone()), FILE_READ_DATA);
    let memory = crate::memory::ProgramMemory::new();
    let (done, wrong) = (AtomicBool::new(false), std::cell::Cell::new(0));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let input = [0u64.to_le_bytes(), (64u64 << 20).to_le_bytes()].concat();
            while !done.load(Relaxed) {
                assert!(disk::control(&file, FILE_READ_DATA, 0x940CF, &input, 16 * 300).is_ok());
            }
        });
        for at in 1..3000u64 {
            let mut io = [0u64; 2];
            let mut call = FileInformation {
                file: handle,
                io_status_block: io.as_mut_ptr() as u64,
                buffer: &raw const at as u64,
                length: 8,
                class: FILE_POSITION_INFORMATION,
            };
            assert_eq!(base_nt::file::set_position(&handles, &memory, call), Ok(()));
            let mut seen = 0u64;
            call.buffer = &raw mut seen as u64;
            let (_, bytes) = base_nt::file::query(&handles, &memory, call).unwrap();
            if bytes != at.to_le_bytes() {
                wrong.set(wrong.get() + 1);
            }
        }
        done.store(true, Relaxed);
    });
    assert_eq!(wrong.get(), 0, "挪了三千次，不对的");
    fs::remove_dir_all(root)
}
