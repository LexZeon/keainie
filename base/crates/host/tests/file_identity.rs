// SPDX-License-Identifier: LGPL-2.1-or-later
//! 按句柄查文件号、stat、打开方式和卷的名字（ADR 0294，`tools/nt-answers/q_stat.h`）。真游戏乙在底座上停在这里：
//! GetFileInformationByHandle 先查第 68 类，再查卷的第 1 类，两样都没做，程序以为数据文件不存在。
//! 真 Windows（Server 2022、2025，64、32 位）：内部号、文件号、打开方式只准同步的句柄也能查，stat 要读属性的权限（C0000022）；
//! stat 的文件号、时间、分配量、文件尾和第 6、4、5 类一样，权限答 0x1F01FF；第 59 类的卷序列号低 32 位和卷的第 1 类一样、
//! 高 32 位不是 0，文件号高 8 个字节是 0；卷的第 1 类至少 24 个字节，第 5 类至少 16 个，名字放不下答 80000005。
#![cfg(target_os = "macos")]

mod waits;

use base_host::calls::Arguments;
use base_nt::handles::Handle;
use base_nt::{Object, Status};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::Arc;
use waits::*;

const QUERY_FILE: u32 = 0x11;
const SET_FILE: u32 = 0x27;
const QUERY_VOLUME: u32 = 0x49;
const FILE_READ_ATTRIBUTES: u32 = 0x80;

/// 问一次：状态、IO_STATUS_BLOCK 的两项、放答案的 128 个字节（先填 0xa5）
fn ask(calls: &Arc<TestCalls>, number: u32, handle: Handle, class: u32, length: u32) -> (Status, [u64; 2], [u8; 128]) {
    let answer = calls.clone().by_number(
        [
            (QUERY_FILE, "NtQueryInformationFile".to_string()),
            (SET_FILE, "NtSetInformationFile".to_string()),
            (QUERY_VOLUME, "NtQueryVolumeInformationFile".to_string()),
        ]
        .into(),
    );
    let mut buffer = [0xa5u8; 128];
    let mut iosb = [0x5a5a_5a5a_5a5a_5a5au64; 2];
    let arguments =
        [handle as u64, &raw mut iosb as u64, buffer.as_mut_ptr() as u64, length.into(), class.into(), 0, 0, 0];
    // 安全：参数在这次调用里一直在
    let status = Status(answer(number, unsafe { Arguments::new(arguments.as_ptr()) }));
    (status, iosb, buffer)
}

fn u64_at(buffer: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(buffer[at..at + 8].try_into().unwrap())
}

fn u32_at(buffer: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(buffer[at..at + 4].try_into().unwrap())
}

#[test]
fn file_numbers_stat_and_volume_follow_windows() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("file_identity");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("stat.dat");
    std::fs::write(&path, b"01234567").unwrap();
    let calls = calls();
    let open = |path: &std::path::Path, access, mode| {
        let file = base_host::files::wrap(std::fs::File::open(path).unwrap().into(), true).unwrap().with_mode(mode);
        calls.handles.insert(Object::File(Arc::new(file)), access)
    };
    let file = open(&path, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 0x20);
    let sync_only = open(&path, SYNCHRONIZE, 0x24);
    let folder = open(&dir, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 0x20);
    let mac = std::fs::metadata(&path).unwrap();

    // 第 6 类：Mac 的 inode，只准同步的句柄也能查（/internal_sync_only）
    let (status, iosb, buffer) = ask(&calls, QUERY_FILE, sync_only, 6, 8);
    assert_eq!((status, iosb, u64_at(&buffer, 0)), (Status::SUCCESS, [0, 8], mac.ino()));
    assert_eq!(buffer[8], 0xa5, "只写 8 个字节");
    assert_eq!(ask(&calls, QUERY_FILE, file, 6, 7).0, Status::INFO_LENGTH_MISMATCH);

    // 第 16 类：打开时给的那几位（/mode_values）；第 8 类：句柄的权限
    assert_eq!(u32_at(&ask(&calls, QUERY_FILE, sync_only, 16, 4).2, 0), 0x24);
    assert_eq!(u32_at(&ask(&calls, QUERY_FILE, sync_only, 8, 4).2, 0), SYNCHRONIZE);

    // 第 68 类：要读属性的权限；文件号、文件尾、链接数、权限
    let (status, iosb, buffer) = ask(&calls, QUERY_FILE, sync_only, 68, 72);
    assert_eq!((status, iosb[0], buffer[0]), (Status::ACCESS_DENIED, 0x5a5a_5a5a_5a5a_5a5a, 0xa5));
    let (status, iosb, stat) = ask(&calls, QUERY_FILE, file, 68, 80);
    assert_eq!((status, iosb), (Status::SUCCESS, [0, 72]));
    assert_eq!(stat[72], 0xa5, "长了也只写 72 个字节");
    let (_, _, basic) = ask(&calls, QUERY_FILE, file, 4, 40);
    let (_, _, standard) = ask(&calls, QUERY_FILE, file, 5, 24);
    assert_eq!(u64_at(&stat, 0), mac.ino());
    assert_eq!(stat[8..40], basic[..32], "时间和第 4 类一样");
    assert_eq!(stat[40..56], standard[..16], "分配量、文件尾和第 5 类一样");
    assert_eq!(u64_at(&stat, 48), 8);
    assert_eq!(u32_at(&stat, 56), u32_at(&basic, 32), "属性");
    assert_eq!((u32_at(&stat, 60), u32_at(&stat, 64), u32_at(&stat, 68)), (0, 1, 0x1F_01FF), "标签、链接数、权限");

    // 第 59 类和卷的第 1 类：序列号对得上，高 32 位不是 0；文件号的低 8 个字节是 inode、高 8 个是 0
    let (status, _, id) = ask(&calls, QUERY_FILE, sync_only, 59, 24);
    assert_eq!(status, Status::SUCCESS);
    assert_eq!((u64_at(&id, 8), u64_at(&id, 16)), (mac.ino(), 0));
    let serial = u64_at(&id, 0);
    assert_ne!(serial >> 32, 0);
    let (status, iosb, volume) = ask(&calls, QUERY_VOLUME, sync_only, 1, 24);
    assert_eq!((status, iosb), (Status::SUCCESS, [0, 18]), "卷名是空的，18 个字节放得下");
    assert_eq!(u32_at(&volume, 8), serial as u32);
    assert_ne!(u64_at(&volume, 0), 0, "建卷的时间");
    assert_eq!((u32_at(&volume, 12), volume[16]), (0, 1), "卷名长度、支持对象号");
    assert_eq!(ask(&calls, QUERY_VOLUME, sync_only, 1, 23).0, Status::INFO_LENGTH_MISMATCH);
    // 文件夹在同一个卷上，序列号一样
    assert_eq!(u64_at(&ask(&calls, QUERY_FILE, folder, 59, 24).2, 0), serial);

    // 卷的第 5 类：放不下名字时只写放得下的、名字长度是写了多少（/attribute_16）
    let (status, iosb, fs) = ask(&calls, QUERY_VOLUME, sync_only, 5, 16);
    assert_eq!((status, iosb), (Status::BUFFER_OVERFLOW, [0x8000_0005, 16]));
    assert_eq!((u32_at(&fs, 4), u32_at(&fs, 8), &fs[12..16]), (255, 4, &b"N\0T\0"[..]));
    let (status, iosb, fs) = ask(&calls, QUERY_VOLUME, sync_only, 5, 64);
    assert_eq!((status, iosb, u32_at(&fs, 8), &fs[12..20]), (Status::SUCCESS, [0, 20], 8, &b"N\0T\0F\0S\0"[..]));
    assert_eq!(ask(&calls, QUERY_VOLUME, sync_only, 5, 15).0, Status::INFO_LENGTH_MISMATCH);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// fclasses.c 的 query、bad_handle、set：不许查的类先于长度，长度先于句柄。拒绝时两块内存都不写。
#[test]
fn files_edges_class_and_size_precede_the_handle() {
    let calls = calls();
    for (number, class, len, want) in [
        (QUERY_FILE, 10, 0, Status::INVALID_INFO_CLASS),
        (QUERY_FILE, 21, 7, Status::INFO_LENGTH_MISMATCH),
        (QUERY_FILE, 21, 8, Status::INVALID_HANDLE),
        (QUERY_FILE, 22, 31, Status::INFO_LENGTH_MISMATCH),
        (QUERY_FILE, 70, 95, Status::INFO_LENGTH_MISMATCH),
        (SET_FILE, 5, 24, Status::INVALID_INFO_CLASS),
        (SET_FILE, 40, 7, Status::INFO_LENGTH_MISMATCH),
    ] {
        assert_eq!(ask(&calls, number, 0x7770, class, len), (want, [0x5a5a_5a5a_5a5a_5a5a; 2], [0xa5; 128]));
    }
}

/// fclasses.c 的 query_22 和 [MS-FSCC] FileStreamInformation：默认流整条放不下就不能算一条。
#[test]
fn files_edges_default_data_stream() {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("stream.dat");
    std::fs::write(&path, b"data").unwrap();
    let calls = calls();
    let file = base_host::files::wrap(std::fs::File::open(&path).unwrap().into(), true).unwrap();
    let handle = calls.handles.insert(Object::File(Arc::new(file)), base_nt::file::FILE_ALL_ACCESS);
    let standard = ask(&calls, QUERY_FILE, handle, 5, 24).2;
    for length in [32, 37] {
        let (status, io, _) = ask(&calls, QUERY_FILE, handle, 22, length);
        assert_eq!((status, io), (Status::BUFFER_OVERFLOW, [0x8000_0005, 0]));
    }
    for length in [38, 128] {
        let (status, io, out) = ask(&calls, QUERY_FILE, handle, 22, length);
        assert_eq!((status, io), (Status::SUCCESS, [0, 38]));
        assert_eq!((u32_at(&out, 0), u32_at(&out, 4)), (0, 14));
        assert_eq!((u64_at(&out, 8), u64_at(&out, 16)), (4, u64_at(&standard, 0)));
        assert_eq!(&out[24..38], b":\0:\0$\0D\0A\0T\0A\0");
        assert_eq!(out[38], 0xa5);
    }
    std::fs::remove_file(path).unwrap();
}

/// q_stat.h 的 all_fields：第 18 类里的文件号、权限和名字都要与单查同一个文件相符。
/// 在本机反复收回再发同一个号码。只核对答成功的内容，不规定哪一轮谁先拿到号码。
#[test]
fn all_fields_follow_one_open_during_handle_reuse() -> std::io::Result<()> {
    let dir = std::env::temp_dir().join(format!("keainie-all-fields-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let calls = calls();
    calls.drives.set(b'D', dir.clone());
    let open = |name: &str| -> std::io::Result<_> {
        let path = dir.join(name);
        std::fs::write(&path, name)?;
        let file = base_host::files::wrap(std::fs::File::open(path)?.into(), true)?;
        Ok(Object::File(Arc::new(file)))
    };
    let files = [(open("a")?, FILE_READ_ATTRIBUTES), (open("two")?, FILE_READ_ATTRIBUTES | SYNCHRONIZE)];
    let handles = &calls.handles;
    let insert = |i: usize| handles.insert(files[i].0.clone(), files[i].1);
    let fields = |out: &[u8]| {
        let (units, tail) = out[100..100 + u32_at(out, 96) as usize].as_chunks::<2>();
        assert!(tail.is_empty());
        let name = units.iter().copied().map(u16::from_le_bytes);
        (u64_at(out, 48), u64_at(out, 64), u32_at(out, 76), String::from_utf16_lossy(&name.collect::<Vec<_>>()))
    };
    let expected = [
        (1, dir.join("a").metadata()?.ino(), files[0].1, r"\a".to_owned()),
        (3, dir.join("two").metadata()?.ino(), files[1].1, r"\two".to_owned()),
    ];
    let handle = insert(0);
    let start = std::sync::Barrier::new(2);
    let mut mixed = 0;
    let mut first = None;
    let mut answered = 0;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            for i in 1..=4096 {
                assert_eq!(handles.close(handle), Status::SUCCESS);
                assert_eq!(insert(i % 2), handle);
                std::thread::yield_now();
            }
        });
        start.wait();
        for _ in 0..512 {
            let (status, _, out) = ask(&calls, QUERY_FILE, handle, 18, 128);
            if status == Status::INVALID_HANDLE {
                continue;
            }
            assert_eq!(status, Status::SUCCESS);
            answered += 1;
            let got = fields(&out);
            if !expected.contains(&got) {
                mixed += 1;
                first.get_or_insert(got);
            }
        }
    });
    let (status, _, out) = ask(&calls, QUERY_FILE, handle, 18, 128);
    assert_eq!(handles.close(handle), Status::SUCCESS);
    std::fs::remove_dir_all(dir)?;
    assert_eq!(status, Status::SUCCESS);
    assert_eq!(fields(&out), expected[0]);
    eprintln!("复用期间答了 {answered}/512 次，混用 {mixed} 次");
    assert_eq!(mixed, 0, "答了 {answered} 次，第一份混用 {first:?}，应为 {expected:?} 之一");
    Ok(())
}

/// q_stat.h 的 all_100、all_104、all_one_short、all_exact、all_sync_only 和 access_duplicated。
/// 同一文件先后拿同一号码，检查短缓冲的边界，换成只有同步权后不能沿用上一回的读属性权。
#[test]
fn all_fields_stop_at_the_buffer_and_follow_the_current_access() -> std::io::Result<()> {
    let dir = std::env::temp_dir().join(format!("keainie-all-room-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let path = dir.join("note");
    std::fs::write(&path, b"draft")?;
    let calls = calls();
    calls.drives.set(b'D', dir.clone());
    let file = Object::File(Arc::new(base_host::files::wrap(std::fs::File::open(&path)?.into(), true)?));
    let handle = calls.handles.insert(file.clone(), FILE_READ_ATTRIBUTES);
    let untouched = ([0x5a5a_5a5a_5a5a_5a5a; 2], [0xa5; 128]);
    let name = ask(&calls, QUERY_FILE, handle, 9, 128).2;
    assert_eq!(u32_at(&name, 0), 10);
    for room in [100, 104, 108, 110, 128] {
        let (status, io, out) = ask(&calls, QUERY_FILE, handle, 18, room);
        if room < 104 {
            assert_eq!(status, Status::INFO_LENGTH_MISMATCH);
            assert_eq!((io, out), untouched);
            continue;
        }
        let written = room.min(110) as usize;
        assert_eq!(status, if room < 110 { Status::BUFFER_OVERFLOW } else { Status::SUCCESS });
        assert_eq!(io, [u64::from(status.0), written as u64]);
        assert_eq!(u32_at(&out, 76), FILE_READ_ATTRIBUTES);
        assert_eq!(out[96..written], name[..written - 96]);
        assert!(out[written..].iter().all(|&b| b == 0xa5));
    }
    // 真机 basic_ra_only、rename_without_delete、dispose_no_delete_access、alloc_read_only、
    // eof_read_only、PM/disk：没有对应的写属性、删除或写数据权限，内容都不该改。
    for (class, size) in [(4, 40), (10, 24), (13, 1), (19, 8), (20, 8), (23, 8)] {
        let (status, io, _) = ask(&calls, SET_FILE, handle, class, size);
        assert_eq!((status, io), (Status::ACCESS_DENIED, untouched.0), "第 {class} 类");
    }
    assert_eq!(calls.handles.close(handle), Status::SUCCESS);
    assert_eq!(calls.handles.insert(file, SYNCHRONIZE), handle);
    let (status, io, out) = ask(&calls, QUERY_FILE, handle, 18, 128);
    assert_eq!(status, Status::ACCESS_DENIED);
    assert_eq!((io, out), untouched);
    assert_eq!(calls.handles.close(handle), Status::SUCCESS);
    assert_eq!(std::fs::read(path)?, b"draft");
    std::fs::remove_dir_all(dir)
}

/// ADR 0332、q_stat.h 的 volume_folder、fclasses 的 volume_1。7 个 UTF-16 单元时正好 32 字节。
#[test]
fn shared_volume_by_handle() -> std::io::Result<()> {
    use std::fs;
    use std::os::unix::fs::symlink;
    let root = std::env::temp_dir().join(format!("shared-volume-{}", std::process::id()));
    let links = root.join("base/dosdevices");
    let label = "项目资料📁夹";
    for dir in ["base/dosdevices", "base/drive_c", ".keainie-shares", label] {
        fs::create_dir_all(root.join(dir))?;
    }
    let folder = root.join(label).canonicalize()?;
    let child = folder.join("sub");
    let path = child.join("f");
    fs::create_dir(&child)?;
    fs::write(&path, b"abc")?;
    symlink(&folder, root.join(".keainie-shares/S"))?;
    symlink("../../.keainie-shares/S", links.join("s:"))?;
    let calls = calls();
    calls.drives.give(root.join("base/drive_c"), links);
    let wide: Vec<_> = label.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut first = None;
    for at in [&folder, &child, &path] {
        let file = base_host::files::wrap(fs::File::open(at)?.into(), true)?;
        let h = calls.handles.insert(Object::File(Arc::new(file)), SYNCHRONIZE);
        let (status, io, full) = ask(&calls, QUERY_VOLUME, h, 1, 128);
        assert_eq!((status, io), (Status::SUCCESS, [0, 32]));
        assert_eq!(u32_at(&full, 12), 14);
        assert_eq!(&full[18..32], &wide);
        assert_eq!(first.get_or_insert(full), &full);
        for room in 0..=80 {
            let (status, io, out) = ask(&calls, QUERY_VOLUME, h, 1, room);
            if room < 24 {
                assert_eq!((status, io, out), (Status::INFO_LENGTH_MISMATCH, [0x5a5a_5a5a_5a5a_5a5a; 2], [0xa5; 128]));
                continue;
            }
            let want = if room < 32 { Status::BUFFER_OVERFLOW } else { Status::SUCCESS };
            let used = room.min(32) as usize;
            assert_eq!((status, io), (want, [u64::from(want.0), used as u64]));
            assert_eq!(out[..used], full[..used]);
            assert!(out[used..].iter().all(|&b| b == 0xa5));
        }
        assert_eq!(calls.handles.close(h), Status::SUCCESS);
    }
    fs::remove_dir_all(root)
}

/// 两份 fclasses 的 volume_5 和 q_stat.h 的 attribute_16、attribute_20。
/// 名字长度算实际写进去的字节，和第 1 类的卷名不同。
#[test]
fn volume_attribute_bytes() -> std::io::Result<()> {
    let calls = calls();
    let dir = std::fs::File::open(env!("CARGO_TARGET_TMPDIR"))?;
    let folder = base_host::files::wrap(dir.into(), true)?;
    let h = calls.handles.insert(Object::File(Arc::new(folder)), base_nt::file::FILE_GENERIC_READ);
    for room in 0..=80 {
        let (status, io, bytes) = ask(&calls, QUERY_VOLUME, h, 5, room);
        if room < 16 {
            assert_eq!((status, io, bytes), (Status::INFO_LENGTH_MISMATCH, [0x5a5a_5a5a_5a5a_5a5a; 2], [0xa5; 128]));
            continue;
        }
        let want = if room < 20 { Status::BUFFER_OVERFLOW } else { Status::SUCCESS };
        let used = room.min(20) as usize;
        assert_eq!((status, io), (want, [u64::from(want.0), used as u64]), "给 {room} 字节");
        assert_eq!(u32_at(&bytes, 0), base_nt::file::FILE_SYSTEM_FLAGS);
        assert_eq!(u32_at(&bytes, 4), 255);
        assert_eq!(u32_at(&bytes, 8), (used - 12) as u32);
        assert_eq!(bytes[12..used], b"N\0T\0F\0S\0"[..used - 12]);
        assert!(bytes[used..].iter().all(|&b| b == 0xa5));
    }
    Ok(())
}

/// fclasses.c 的 volume 用只读目录句柄，set_volume 用普通文件句柄，输入全零。
/// 两份卷子的等号都表示 Information 没动。另查状态字和整个缓冲区，参数高半放垃圾。
fn volume_refusals(calls: Arc<TestCalls>, name: &'static str, h: Handle) -> impl Fn(u32, u32, Status) {
    let answer = calls.by_number([(QUERY_VOLUME, name.to_string())].into());
    move |class, len, want| {
        let mut io = [0x5555u64; 2];
        let mut buffer = [0u64; 16];
        let args = [
            h as u64,
            &raw mut io as u64,
            &raw mut buffer as u64,
            JUNK | u64::from(len),
            JUNK | u64::from(class),
            0,
            0,
            0,
        ];
        // 安全：调用只用这次的参数、状态块和缓冲区，长度至多 128 字节。
        let got = Status(answer(QUERY_VOLUME, unsafe { Arguments::new(args.as_ptr()) }));
        assert_eq!(got, want, "{name} 第 {class} 类给 {len} 字节");
        assert_eq!(io, [0x5555; 2]);
        assert_eq!(buffer, [0; 16]);
    }
}

#[test]
fn volume_query_rejections() -> std::io::Result<()> {
    let calls = calls();
    let dir = std::fs::File::open(env!("CARGO_TARGET_TMPDIR"))?;
    let folder = base_host::files::wrap(dir.into(), true)?;
    let h = calls.handles.insert(Object::File(Arc::new(folder)), base_nt::file::FILE_GENERIC_READ);
    let check = volume_refusals(calls.clone(), "NtQueryVolumeInformationFile", h);
    for class in [0, 2, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16] {
        // 这几类够长就成，写几个字节照 volume_6、8、11、12（第 14 类的长短见 filefacts.c）
        let size = match class {
            6 => 48,
            8 => 64,
            11 => 28,
            12 => 4,
            14 => 96,
            _ => u32::MAX,
        };
        for len in (0..=80).chain([96, 128]) {
            if len >= size {
                let (status, io, bytes) = ask(&calls, QUERY_VOLUME, h, class, len);
                assert_eq!((status, io), (Status::SUCCESS, [0, u64::from(size)]), "第 {class} 类给 {len} 字节");
                assert!(bytes[size as usize..].iter().all(|&b| b == 0xa5), "第 {class} 类只写自己那几个字节");
                continue;
            }
            let want = match class {
                0 | 2 | 16 => Status::INVALID_INFO_CLASS,
                9 if len >= 12 => Status::OBJECT_NAME_INVALID,
                10 if len >= 4 => Status::INVALID_PARAMETER,
                13 | 15 if len >= 16 => Status::INVALID_PARAMETER,
                _ => Status::INFO_LENGTH_MISMATCH,
            };
            check(class, len, want);
        }
    }
    // 非空驱动名（用 ask 的 0xa5 填充）没有答案，不能也当空名拒绝。
    let (status, io, bytes) = ask(&calls, QUERY_VOLUME, h, 9, 12);
    assert_eq!((status, io, bytes), (Status::NOT_IMPLEMENTED, [0x5a5a_5a5a_5a5a_5a5a; 2], [0xa5; 128]));
    Ok(())
}

#[test]
fn volume_set_rejections() -> std::io::Result<()> {
    let calls = calls();
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("volume-set.dat");
    std::fs::write(&path, b"original")?;
    let file = std::fs::OpenOptions::new().read(true).write(true).open(&path)?;
    let file = base_host::files::wrap(file.into(), true)?;
    let h = calls.handles.insert(Object::File(Arc::new(file)), base_nt::file::FILE_ALL_ACCESS);
    let check = volume_refusals(calls, "NtSetVolumeInformationFile", h);
    for class in 0..=16 {
        for len in 0..=40 {
            let want = match class {
                2 if len >= 8 => Status::ACCESS_DENIED,
                10 if len >= 4 => Status::ACCESS_DENIED,
                2 | 6 | 8 | 10 => Status::INFO_LENGTH_MISMATCH,
                _ => Status::INVALID_INFO_CLASS,
            };
            check(class, len, want);
        }
    }
    // 超出原题范围的长输入不能误报成功，也不能转给 Mac。
    for class in [6, 8] {
        check(class, 128, Status::NOT_IMPLEMENTED);
    }
    assert_eq!(std::fs::read(&path)?, b"original");
    std::fs::remove_file(path)
}
