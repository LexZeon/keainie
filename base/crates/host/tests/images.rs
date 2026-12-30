// SPDX-License-Identifier: LGPL-2.1-or-later
//! 映像放在哪：真的映射进这个 Mac 进程。地方由 macOS 挑，同一个进程里别的线程要内存（别的测试、测试框架给测试开的线程的栈）
//! 会把「刚放开的地方」拿走，所以单独一个测试文件，里面只有一个测试（[`images_are_placed_like_real_windows`]），几种情况按顺序做。

use base_host::files::{self, MacFile};
use base_host::pages::{MacPages, MacSource};
use base_nt::handles::Handles;
use base_nt::image::Images;
use base_nt::section::{self, Create, Section};
use base_nt::space::{MapView, Space};
use base_nt::{process, Host, Object, Status};
use std::sync::Arc;
use std::time::Instant;

struct TestHost;
impl Host for TestHost {
    type File = MacFile;
    type Process = NoOther;
    type Pages = MacPages;
}
enum NoOther {}
impl process::Process for NoOther {
    fn is_this_process(&self) -> bool {
        match *self {}
    }
    fn end(&self, _: u32) -> Result<(), Status> {
        match *self {}
    }
}

/// 这个文件里唯一的测试（量时间的除外）。
#[test]
fn images_are_placed_like_real_windows() {
    a_movable_image_is_not_placed_at_its_own_address();
    the_place_told_stays_taken_until_the_image_is_mapped_there();
    an_image_put_elsewhere_says_where_it_is(false);
    #[cfg(target_arch = "x86_64")]
    an_image_put_elsewhere_says_where_it_is(true);
    the_last_image_is_kept_until_another_comes();
    image_sections_prevent_deletion();
    #[cfg(target_arch = "x86_64")]
    a_movable_32_bit_image_is_not_placed_at_its_own_low_address();
    #[cfg(target_arch = "aarch64")]
    a_32_bit_image_that_cannot_go_low_keeps_its_own_address();
}

/// 打开一个映像文件，建好 section。
fn image_section(images: &Images<MacSource>, path: &std::path::Path) -> Arc<Section<MacSource>> {
    try_image_section(images, path).unwrap()
}

fn try_image_section(images: &Images<MacSource>, path: &std::path::Path) -> Result<Arc<Section<MacSource>>, Status> {
    let handles = Handles::<Object<TestHost>>::default();
    let file = std::fs::File::open(path).unwrap();
    let file = handles.insert(Object::File(Arc::new(files::wrap(file.into(), true).unwrap())), 0x0012_00a9);
    let call = Create { access: section::SECTION_ALL_ACCESS, size: None, protect: 0x20, attributes: 0x100_0000, file };
    section::find(&handles, section::create(&handles, images, call)?, 0)
}

/// 真机 deleting.c 的「映像只有 section」「映射着的映像」都删不掉。再验两个 section 共用映像时，
/// 最后一个视图撤掉才放开原文件。缓存留着的那一份不用原文件，不能跟着占住。
fn image_sections_prevent_deletion() {
    use base_nt::file::{Dispose, Storage};

    let path = std::env::temp_dir().join(format!("keainie-image-delete-{}.dll", std::process::id()));
    let bytes = small_64_bit_dll(0x1_8000_0000);
    std::fs::write(&path, &bytes).unwrap();
    let images = Images::default();
    let space = Space::new(MacPages::without_low());
    let delete = |posix| {
        let file = files::wrap(std::fs::File::open(&path).unwrap().into(), true).unwrap();
        let result = file.storage().dispose(Dispose { delete: true, posix, ignore_read_only: false });
        if result.is_err() {
            assert!(!file.storage().standard().unwrap().delete_pending);
        }
        result
    };
    let held = || {
        assert_eq!(delete(true), Err(Status::CANNOT_DELETE));
        assert_eq!(delete(false), Err(Status::CANNOT_DELETE));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    };
    let first = image_section(&images, &path);
    held();
    // 同一个文件还映射成数据（/dispose2_posix_sec），不让它掩盖或延长映像的占用。
    let data = {
        use base_nt::section::Source;
        let file = files::wrap(std::fs::File::open(&path).unwrap().into(), true).unwrap();
        MacSource::file(file.storage()).unwrap()
    };
    let second = image_section(&images, &path);
    let cached = Arc::downgrade(second.image().unwrap());
    assert!(Arc::ptr_eq(first.image().unwrap(), second.image().unwrap()));
    drop(first);
    held();
    let view = MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 2 };
    let (range, _) = space.map_view(&second, view).unwrap();
    held();
    drop(second);
    held();
    space.unmap_view(range.start).unwrap();
    assert!(cached.upgrade().is_some());
    assert_eq!(delete(false), Err(Status::CANNOT_DELETE));
    assert_eq!(delete(true), Ok(()));
    assert!(!path.exists());
    drop(data);

    // NtCreateSection/image_*：映像没建成，原文件也不能留下占用。
    std::fs::write(&path, [0; 512]).unwrap();
    assert_eq!(try_image_section(&images, &path).err(), Some(Status::INVALID_IMAGE_NOT_MZ));
    assert_eq!(delete(true), Ok(()));
    assert!(!path.exists());
}

/// 程序常把同一个 dll 装了又放、放了又装：最近一份没人用了也留着，下一次不用重摆。别的来了就扔；
/// 文件改过的、太大的、有共用的节的都不留
fn the_last_image_is_kept_until_another_comes() {
    let folder = std::env::temp_dir().join(format!("keainie-last-image-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let write = |name: &str, bytes: &[u8]| {
        let path = folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let small = small_64_bit_dll(0x1_8000_0000);
    let images = Images::default();
    // 用一下就放掉，只看那一份还在不在
    let used = |path: &std::path::Path| Arc::downgrade(image_section(&images, path).image().unwrap());
    let (a, b) = (write("a.dll", &small), write("b.dll", &small));

    let first = used(&a);
    assert!(first.upgrade().is_some(), "放掉以后还留着");
    assert!(std::ptr::eq(first.as_ptr(), used(&a).as_ptr()), "再要，还是那一份");
    let other = used(&b);
    assert!(first.upgrade().is_none() && other.upgrade().is_some(), "只留最近一份");

    // 改过内容：重摆，看到的是新的
    let mut changed = small.clone();
    changed[0x208] = 0x5a;
    write("b.dll", &changed);
    let again = image_section(&images, &b);
    use base_nt::section::Source;
    let mut byte = [0];
    again.image().unwrap().source().read(0x1008, &mut byte).unwrap();
    assert_eq!(byte, [0x5a], "文件改过，不能拿旧的那份");
    drop(again);

    // SizeOfImage 在可选头的 56，第二节的标志在节表第二项的 36
    let (opt, table) = (0x98, 0x98 + 0xf0);
    let mut large = small.clone();
    large[opt + 56..opt + 60].copy_from_slice(&0x0050_0000u32.to_le_bytes());
    large[table + 40 + 8..table + 40 + 12].copy_from_slice(&0x004f_e000u32.to_le_bytes());
    assert!(used(&write("large.dll", &large)).upgrade().is_none(), "太大的不留");
    let mut shared = small;
    shared[table + 40 + 36..table + 40 + 40].copy_from_slice(&0xd000_0040u32.to_le_bytes());
    assert!(used(&write("shared.dll", &shared)).upgrade().is_none(), "有共用的节的不留");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// 一个 32 位的小 dll，放在 `base`：一节代码，开头放着指向自己的地址，有一项重定位改它。照文档「PE Format」拼。
fn small_32_bit_dll(base: u32) -> Vec<u8> {
    let mut pe = vec![0u8; 0x600];
    let mut put = |at: usize, value: &[u8]| pe[at..at + value.len()].copy_from_slice(value);
    put(0, b"MZ");
    put(0x3c, &0x80u32.to_le_bytes());
    put(0x80, b"PE\0\0");
    let (coff, opt) = (0x84, 0x98);
    put(coff, &0x14cu16.to_le_bytes()); // i386
    put(coff + 2, &2u16.to_le_bytes());
    put(coff + 16, &0xe0u16.to_le_bytes());
    put(coff + 18, &0x2102u16.to_le_bytes()); // 可执行、32 位、dll
    put(opt, &0x10bu16.to_le_bytes());
    put(opt + 28, &base.to_le_bytes());
    for (at, value) in [(32, 0x1000u32), (36, 0x200), (56, 0x3000), (60, 0x200), (92, 16)] {
        put(opt + at, &value.to_le_bytes());
    }
    put(opt + 68, &3u16.to_le_bytes());
    put(opt + 70, &0x40u16.to_le_bytes()); // DYNAMICBASE
    put(opt + 96 + 5 * 8, &[0x00, 0x20, 0, 0, 12, 0, 0, 0]); // 重定位表在 0x2000，12 个字节
    let table = opt + 0xe0;
    for (i, (rva, file, flags)) in
        [(0x1000u32, 0x200u32, 0x6000_0020u32), (0x2000, 0x400, 0x4200_0040)].iter().enumerate()
    {
        let at = table + i * 40;
        put(at, b".s");
        for (field, value) in [(8, 0x10u32), (12, *rva), (16, 0x200), (20, *file), (36, *flags)] {
            put(at + field, &value.to_le_bytes());
        }
    }
    put(0x200, &(base + 0x1000).to_le_bytes());
    put(0x400, &[0x00, 0x10, 0, 0, 12, 0, 0, 0, 0x00, 0x30, 0x00, 0x00]);
    pe
}

/// 一个 64 位的小 dll，放在 `base`：一节代码，开头放着指向自己的地址，有一项重定位（DIR64）改它，带 DYNAMICBASE，能挪。照文档「PE Format」拼。
fn small_64_bit_dll(base: u64) -> Vec<u8> {
    let mut pe = vec![0u8; 0x600];
    let mut put = |at: usize, value: &[u8]| pe[at..at + value.len()].copy_from_slice(value);
    put(0, b"MZ");
    put(0x3c, &0x80u32.to_le_bytes());
    put(0x80, b"PE\0\0");
    let (coff, opt) = (0x84, 0x98);
    put(coff, &0x8664u16.to_le_bytes()); // AMD64
    put(coff + 2, &2u16.to_le_bytes());
    put(coff + 16, &0xf0u16.to_le_bytes());
    put(coff + 18, &0x2022u16.to_le_bytes()); // 可执行、能用大地址、dll
    put(opt, &0x20bu16.to_le_bytes());
    put(opt + 24, &base.to_le_bytes());
    for (at, value) in [(32, 0x1000u32), (36, 0x200), (56, 0x3000), (60, 0x200), (108, 16)] {
        put(opt + at, &value.to_le_bytes());
    }
    put(opt + 68, &3u16.to_le_bytes());
    put(opt + 70, &0x40u16.to_le_bytes()); // DYNAMICBASE
    put(opt + 112 + 5 * 8, &[0x00, 0x20, 0, 0, 12, 0, 0, 0]); // 重定位表在 0x2000，12 个字节
    let table = opt + 0xf0;
    for (i, (rva, file, flags)) in
        [(0x1000u32, 0x200u32, 0x6000_0020u32), (0x2000, 0x400, 0x4200_0040)].iter().enumerate()
    {
        let at = table + i * 40;
        put(at, b".s");
        for (field, value) in [(8, 0x10u32), (12, *rva), (16, 0x200), (20, *file), (36, *flags)] {
            put(at + field, &value.to_le_bytes());
        }
    }
    put(0x200, &(base + 0x1000).to_le_bytes());
    put(0x400, &[0x00, 0x10, 0, 0, 12, 0, 0, 0, 0x00, 0xa0, 0x00, 0x00]);
    pe
}

/// 能挪的映像第一次放，不放在文件里写的地址上，那里空着也不放：真 Windows 随机放
/// （NtMapViewOfSection/image_dynamicbase_base_is_free，ADR 0161）。挑完那里放开，别人还能用。
/// 两条路都要躲：映射时由系统挑（`map_view`），还没映射就先问放在哪（`home_of`，NtQuerySection 这样问）。
fn a_movable_image_is_not_placed_at_its_own_address() {
    use base_nt::space::{MEM_RELEASE, MEM_RESERVE, PAGE_NOACCESS};
    // 第一遍热身：x86_64 的测试经 Rosetta 跑，第一次执行到的代码 Rosetta 现翻译，翻好的放在它向 macOS 要的内存里，
    // 常常正好是刚放开的那块。第二遍代码都翻好了，才查「那里放开了」
    for (round, ask_first) in [(0, false), (0, true), (1, false), (1, true)] {
        let (space, images) = (Space::new(MacPages::without_low()), Images::default());
        // 占一块再还回去：探针（free_place）就是这样挑的，Mac 下次挑地方多半还挑这里
        let free = space.allocate(0, 0, 0x10_0000, MEM_RESERVE, PAGE_NOACCESS).unwrap().start;
        space.free(free, 0, MEM_RELEASE).unwrap();
        let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("movable-{}-{ask_first}.dll", std::process::id()));
        std::fs::write(&path, small_64_bit_dll(free)).unwrap();
        let section = image_section(&images, &path);
        std::fs::remove_file(&path).unwrap();
        let home = if ask_first {
            space.home_of(section.image().unwrap()).unwrap()
        } else {
            let call =
                MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 2 };
            let (range, status) = space.map_view(&section, call).unwrap();
            // 随机放到的地方就算它自己的，真 Windows 也说成功（map=00000000）
            assert_eq!(status, Status::SUCCESS);
            // 按模块分账（ADR 0299）：映射着的映像列得出来，带着从哪个文件来的。分账只用文件名：CI 上底座记下的路径和
            // 这里拼的写法不一样（范围一样），所以只比起点和文件名
            let views = space.image_views();
            let found = |(r, from): &(std::ops::Range<u64>, Option<std::path::PathBuf>)| {
                r.start == range.start
                    && r.end > r.start
                    && from.as_ref().and_then(|f| f.file_name()) == path.file_name()
            };
            assert!(views.iter().any(found), "映射的是 {range:x?}，列出来的 {views:x?}");
            range.start
        };
        assert_ne!(home, free, "ask_first={ask_first}");
        // 每个进程都一样的那一处（tools/nt-answers/chromium/samebase.c），那里 macOS 得真的肯给：落到别处不会报错，只是每个进程不一样
        assert_eq!(section.image().unwrap().usual(), Some(home), "ask_first={ask_first}");
        if round == 1 {
            let again = space.allocate(free, 0, 0x1_0000, MEM_RESERVE, PAGE_NOACCESS);
            assert_eq!(again.map(|r| r.start), Ok(free), "躲开的地方要放开");
        }
    }
}

/// 先问「放在哪」（NtQuerySection）、再映射：问出来的地方一直占着，同一个进程里别人向 macOS 要内存也拿不走，
/// 第一次映射就放在那里（NtQuerySection/image_info_entry；真 Windows 挑好的随机地址由系统留着，ADR 0161）。
/// 程序自己要用那里，照样给它，映像以后放到别处；映像没了，那里也放开。
fn the_place_told_stays_taken_until_the_image_is_mapped_there() {
    use base_nt::space::{Pages, MEM_RELEASE, MEM_RESERVE, PAGE_NOACCESS};
    let mac = MacPages::without_low();
    let call = MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 2 };
    // 第二遍才查「放开了」：第一遍 Rosetta 现翻译代码，翻好的放在它向 macOS 要的内存里，常常正好是刚放开的那块
    for round in 0..2 {
        let (space, images) = (Space::new(MacPages::without_low()), Images::default());
        let section = |name: &str| {
            let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
                .join(format!("told-{name}-{}-{round}.dll", std::process::id()));
            std::fs::write(&path, small_64_bit_dll(0x7_0000_0000)).unwrap();
            let section = image_section(&images, &path);
            std::fs::remove_file(&path).unwrap();
            section
        };

        // 别人拿不走，映射就在那里
        let first = section("first");
        let home = space.home_of(first.image().unwrap()).unwrap();
        let size = first.image().unwrap().size().next_multiple_of(mac.page_size());
        let taken = mac.reserve(Some(home), size);
        if let Some(at) = taken {
            mac.release(at, size);
        }
        assert_eq!(taken, None, "问出来的地方 {home:#x} 被别人拿走了");
        assert_eq!(
            space.map_view(&first, call).map(|(range, status)| (range.start, status)),
            Ok((home, Status::SUCCESS))
        );

        // 程序自己要用：给它，映像放到别处，说「不在自己的地址上」
        let second = section("second");
        let home = space.home_of(second.image().unwrap()).unwrap();
        assert_eq!(space.allocate(home, 0, size, MEM_RESERVE, PAGE_NOACCESS).map(|r| r.start), Ok(home));
        let (range, status) = space.map_view(&second, call).unwrap();
        assert_eq!((range.start == home, status), (false, Status::IMAGE_NOT_AT_BASE));
        space.free(home, 0, MEM_RELEASE).unwrap();

        // 映像没了：下一次映射时放开。放回底座留着的地方（ADR 0219），不还给 Mac：程序要得到它就是放开了
        let third = section("third");
        let home = space.home_of(third.image().unwrap()).unwrap();
        drop(third);
        let (fourth, _) = space.map_view(&section("fourth"), call).unwrap();
        // 下一个不指定地址的先从留着的地方挑：放到那里也说明放开了
        if round == 1 && fourth.start != home {
            let again = space.allocate(home, 0, size, MEM_RESERVE, PAGE_NOACCESS).map(|r| r.start);
            assert_eq!(again, Ok(home), "映像没了，{home:#x} 要放开");
            space.free(home, 0, MEM_RELEASE).unwrap();
        }
    }
}

/// 常放的那处（[`base_nt::image::Image::usual`]）有人占着，映射到了别处：视图里的地址要是改到新地方的。
/// 几个进程共用摆好的那份（`prepared.rs`）以后漏过：视图先映上大家的那份，再另抄一份改，映着的还是没改的，
/// 偶尔有个进程的 ntdll 放到别处，它的表就指着别人的 dll，开门就没。`narrow` 的是 32 位的，都在低处
fn an_image_put_elsewhere_says_where_it_is(narrow: bool) {
    use base_nt::space::{Pages, MEM_RESERVE, PAGE_NOACCESS};
    #[cfg(target_arch = "x86_64")]
    let pages = || if narrow { MacPages::new().unwrap() } else { MacPages::without_low() };
    #[cfg(not(target_arch = "x86_64"))]
    let pages = MacPages::without_low;
    let mac = MacPages::without_low();
    // 0x1000 处写着自己的地址，在重定位表里
    let says = |view: u64| {
        // 安全：刚映射好的视图，这一节可以读
        let told = unsafe { ((view + 0x1000) as *const u64).read() };
        (if narrow { told & 0xffff_ffff } else { told }) - 0x1000
    };
    for (round, (taken, given)) in [(false, false), (true, false), (false, true), (true, true)].into_iter().enumerate()
    {
        let what = format!("32 位 {narrow}，常放的那处占着 {taken}，指定地址 {given}");
        let (space, images) = (Space::new(pages()), Images::default());
        // 每回一个新文件：放开的地方底座自己留着，同一处占不到第二回
        let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("elsewhere-{}-{narrow}-{round}.dll", std::process::id()));
        let dll = if narrow { small_32_bit_dll(0x1000_0000) } else { small_64_bit_dll(0x7_0000_0000) };
        std::fs::write(&path, dll).unwrap();
        let section = image_section(&images, &path);
        std::fs::remove_file(&path).unwrap();
        let image = Arc::clone(section.image().unwrap());
        let (usual, size) = (image.usual().unwrap(), image.size().next_multiple_of(mac.page_size()));
        assert_eq!((0x5000_0000..0x7000_0000).contains(&usual), narrow, "{usual:#x}");
        // 低处整段是底座自己的，向程序的表里占；别处的向 Mac 占
        if taken && narrow {
            assert!(space.allocate(usual, 0, size, MEM_RESERVE, PAGE_NOACCESS).is_ok(), "{what}");
        } else if taken {
            assert_eq!(mac.reserve(Some(usual), size), Some(usual), "{what}");
        }
        let base = match (given, narrow) {
            (false, _) => 0,
            (true, false) => usual + 0x1000_0000,
            (true, true) => 0x3000_0000,
        };
        let call = MapView { base, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 2 };
        let (range, status) = space.map_view(&section, call).unwrap();
        let home = image.home().unwrap();
        assert_eq!((home == usual, range.start == home), (!taken, !given), "{what}");
        let expected = match (narrow, given) {
            (true, _) => Status::IMAGE_MACHINE_TYPE_MISMATCH,
            (false, true) => Status::IMAGE_NOT_AT_BASE,
            (false, false) => Status::SUCCESS,
        };
        assert_eq!(status, expected, "{what}");
        assert_eq!(says(range.start), home, "{what}");
        // 再映射一个视图，看到的是同一份
        let (again, _) = space.map_view(&section, MapView { base: 0, ..call }).unwrap();
        assert_eq!(says(again.start), home, "{what}");
        for view in [range.start, again.start] {
            space.unmap_view(view).unwrap();
        }
        if taken && !narrow {
            mac.release(usual, size);
        }
    }
}

/// 32 位能挪的映像只能放在自己那段低地址里，常放的那处有人占着时看表挑：也要躲开文件里写的地址，挑完从表里去掉（ADR 0161）。
#[cfg(target_arch = "x86_64")]
fn a_movable_32_bit_image_is_not_placed_at_its_own_low_address() {
    use base_nt::space::{MEM_RELEASE, MEM_RESERVE, PAGE_NOACCESS};
    for ask_first in [false, true] {
        let (space, images) = (Space::new(MacPages::new().unwrap()), Images::default());
        // 低地址里最下面空着的一处（zero_bits 1：2 GB 以下）：看表挑的话，下一次就挑这里
        let free = space.allocate(0, 1, 0x10_0000, MEM_RESERVE, PAGE_NOACCESS).unwrap().start;
        space.free(free, 0, MEM_RELEASE).unwrap();
        let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("movable32-{}-{ask_first}.dll", std::process::id()));
        std::fs::write(&path, small_32_bit_dll(u32::try_from(free).unwrap())).unwrap();
        let section = image_section(&images, &path);
        std::fs::remove_file(&path).unwrap();
        let image = section.image().unwrap();
        let (usual, size) = (image.usual().unwrap(), image.size());
        assert_eq!(space.allocate(usual, 0, size, MEM_RESERVE, PAGE_NOACCESS).map(|r| r.start), Ok(usual));
        let home = if ask_first {
            space.home_of(section.image().unwrap()).unwrap()
        } else {
            let call =
                MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 2 };
            let (range, status) = space.map_view(&section, call).unwrap();
            assert_eq!(status, Status(0x4000_000E), "给别的处理器的");
            range.start
        };
        assert!(home != free && home != usual && home < u64::from(u32::MAX), "{home:#x} ask_first={ask_first}");
        let again = space.allocate(free, 0, 0x1_0000, MEM_RESERVE, PAGE_NOACCESS);
        assert_eq!(again.map(|r| r.start), Ok(free), "躲开的地方要放开");
    }
}

/// 32 位的映像只能放在 4 GB 以内。放不进去（这里没有低地址）也照样映射，但不能说挪过了：内容和地址都还是文件里的。
/// 只在 arm64 上跑：只有 arm64 的进程真的没有低地址。x86_64 的测试程序链接时把低处留了出来，系统随手就挑到低地址（0xc0000），
/// 「没有低地址」造不出来；真正的底座在 x86_64 上先把低处整块占给 Windows（ADR 0132），32 位映像放进低处、改重定位由题目那边测
/// （Rosetta 恢复后第一次在 x86_64 上跑才发现，2026-12-12）。
#[cfg(target_arch = "aarch64")]
fn a_32_bit_image_that_cannot_go_low_keeps_its_own_address() {
    use base_host::memory::ProgramMemory;
    use base_nt::Memory;
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("small32-{}.dll", std::process::id()));
    std::fs::write(&path, small_32_bit_dll(0x1000_0000)).unwrap();
    // 只读不写，不用接管第一次写（接管是全局的，别的测试正用着）
    let (space, images) = (Space::new(MacPages::without_low()), Images::default());
    let section = image_section(&images, &path);
    std::fs::remove_file(&path).unwrap();
    let call = MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 2 };
    let (range, status) = space.map_view(&section, call).unwrap();
    assert!(range.start > u32::MAX.into());
    assert_eq!(status, Status(0x4000_000E), "给别的处理器的");
    let image = section.image().unwrap();
    assert_eq!(space.home_of(image), Ok(0x1000_0000));
    let memory = ProgramMemory::new();
    assert_eq!(memory.read_i64(range.start + 0x1000).map(|v| v as u32), Some(0x1000_1000), "重定位没改");
    assert_eq!(memory.read_i64(range.start + 0x98 + 28).map(|v| v as u32), Some(0x1000_0000), "ImageBase 没改");
}

/// 映射一个程序启动时常用的一组 dll 要多久，和直接映射文件比（Wine 对页对齐的 dll 就是这样做的）。
/// `KEAINIE_IMAGES` 指着放 dll 的文件夹，比如 k7 的 lib/wine/x86_64-windows。
#[test]
#[ignore = "量时间用：KEAINIE_IMAGES=… cargo test --release … -- --ignored --nocapture how_long_images"]
fn how_long_images_take() {
    let Some(dir) = std::env::var_os("KEAINIE_IMAGES") else { return eprintln!("没给 KEAINIE_IMAGES") };
    let names = [
        "ntdll",
        "kernelbase",
        "kernel32",
        "msvcrt",
        "ucrtbase",
        "user32",
        "gdi32",
        "win32u",
        "advapi32",
        "sechost",
        "rpcrt4",
        "comctl32",
        "shell32",
        "shlwapi",
        "ole32",
        "combase",
        "imm32",
        "uxtheme",
        "version",
        "comdlg32",
    ];
    let paths: Vec<_> = names.iter().map(|n| std::path::Path::new(&dir).join(format!("{n}.dll"))).collect();
    let bytes: u64 = paths.iter().map(|p| std::fs::metadata(p).unwrap().len()).sum();
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
    // 每一页读一个字节：程序真用到的介于「什么都不碰」和这个之间
    let touch = |at: u64, size: u64| {
        (0..size).step_by(page).map(|o| unsafe { ((at + o) as *const u8).read_volatile() } as u64).sum::<u64>()
    };
    let call = MapView { base: 0, zero_bits: 0, commit_size: 0, offset: 0, size: 0, top_down: false, protect: 2 };
    for round in 0..3 {
        let space = Space::new(MacPages::without_low());
        let (images, start) = (Images::default(), Instant::now());
        let sections: Vec<_> = paths.iter().map(|p| image_section(&images, p)).collect();
        let made = start.elapsed();
        let views: Vec<_> = sections.iter().map(|s| space.map_view(s, call).unwrap().0).collect();
        let mapped = start.elapsed();
        let sum: u64 = views.iter().map(|v| touch(v.start, v.end - v.start)).sum();
        let ours = (made, mapped, start.elapsed());
        let again = Instant::now();
        let more: Vec<_> = paths.iter().map(|p| image_section(&images, p)).collect();
        let reused = again.elapsed();
        drop((more, views));

        let start = Instant::now();
        let files: Vec<_> = paths
            .iter()
            .map(|p| unsafe {
                use std::os::fd::AsRawFd;
                let file = std::fs::File::open(p).unwrap();
                let size = file.metadata().unwrap().len() as usize;
                let at =
                    libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ, libc::MAP_PRIVATE, file.as_raw_fd(), 0);
                assert_ne!(at, libc::MAP_FAILED);
                (at as u64, size as u64)
            })
            .collect();
        let mapped_files = start.elapsed();
        let sum2: u64 = files.iter().map(|(at, size)| touch(*at, *size)).sum();
        let theirs = (mapped_files, start.elapsed());
        for (at, size) in files {
            unsafe { libc::munmap(at as *mut _, size as usize) };
        }
        println!(
            "第 {round} 轮，{} 个 dll 共 {} MB：底座 建 {:.2} 毫秒、映射完 {:.2}、每页碰一下 {:.2}；同一组再建一次 {:.3}；直接映射文件 {:.2}、每页碰一下 {:.2}（{sum} {sum2}）",
            names.len(),
            bytes >> 20,
            ours.0.as_secs_f64() * 1e3,
            ours.1.as_secs_f64() * 1e3,
            ours.2.as_secs_f64() * 1e3,
            reused.as_secs_f64() * 1e3,
            theirs.0.as_secs_f64() * 1e3,
            theirs.1.as_secs_f64() * 1e3,
        );
    }
}
