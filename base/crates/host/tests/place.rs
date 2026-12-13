// SPDX-License-Identifier: LGPL-2.1-or-later
//! 底座自己放 exe、dll 也走内存表（ADR 0139）：和程序自己调用 NtCreateSection(SEC_IMAGE)、NtMapViewOfSection 一样，
//! 程序查得到、查到的和真 Windows 一样；接导入的函数时那一页先改成能写，写完改回原来的保护。不执行，所以 arm64 上也能测。
#![cfg(target_os = "macos")]

use base_host::calls::Calls;
use base_host::files::MacFile;
use base_host::load::{self, Placed};
use base_host::pages::MacPages;
use base_nt::process::{self, ThisProcess};
use base_nt::space::{
    Kind, MEM_COMMIT, MEM_FREE, PAGE_EXECUTE_READ, PAGE_EXECUTE_WRITECOPY, PAGE_READONLY, PAGE_READWRITE,
};
use base_nt::{Host, Status};
use base_pe::{Image, Imported};
use std::path::{Path, PathBuf};
use std::process::Command;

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
struct Alone;
impl ThisProcess for Alone {
    fn end_other_threads(&self, _: u32) {}
    fn exit(&self, _: u32) -> ! {
        panic!("这里不该结束进程")
    }
}

fn pages() -> MacPages {
    #[cfg(target_arch = "x86_64")]
    return MacPages::new().unwrap();
    #[cfg(not(target_arch = "x86_64"))]
    MacPages::without_low()
}

/// 用 mingw-w64 编；没装时返回 None 并说明，CI 里设了 KEAINIE_BASE_REQUIRE_MINGW，缺了就失败。
fn compile(compiler: &str, name: &str, source: &str, options: &[&str]) -> Option<PathBuf> {
    // 几个测试同时跑：每个测试、每种编译器各用一个文件夹，不然一个还没写完，另一个就读到半个文件
    let test = std::thread::current().name().unwrap_or("main").replace("::", "-");
    let dir =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("place-{}-{test}-{compiler}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (c, out) = (dir.join(format!("{name}.c")), dir.join(name));
    std::fs::write(&c, source).unwrap();
    match Command::new(compiler)
        .args(["-O2", "-Wl,--no-insert-timestamp", "-o"])
        .arg(&out)
        .arg(&c)
        .args(options)
        .status()
    {
        Ok(status) => {
            assert!(status.success(), "编译 {name} 失败");
            Some(out)
        }
        Err(e) if std::env::var_os("KEAINIE_BASE_REQUIRE_MINGW").is_none() => {
            eprintln!("跳过：没有 {compiler}（brew install mingw-w64）：{e}");
            None
        }
        Err(e) => panic!("没有 {compiler}：{e}"),
    }
}

/// 一个假的 ntdll.dll：只导出 hello.c 要的两个函数，不执行
const FAKE_NTDLL: &str = "__declspec(dllexport) long NtWriteFile(void) { return 1; }\n\
                          __declspec(dllexport) long NtTerminateProcess(void) { return 2; }\n\
                          int entry(void) { return 1; }\n";
const DLL: &[&str] = &["-shared", "-nostdlib", "-Wl,-e,entry"];

fn fake_ntdll(compiler: &str) -> Option<PathBuf> {
    compile(compiler, "ntdll.dll", FAKE_NTDLL, DLL)
}

fn hello() -> Option<PathBuf> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/nt-answers/hello.c");
    let options = ["-nostdlib", "-Wl,-e,start", "-Wl,--subsystem,console", "-lntdll"];
    compile("x86_64-w64-mingw32-gcc", "hello.exe", &std::fs::read_to_string(source).unwrap(), &options)
}

fn memory(placed: &Placed) -> &[u8] {
    // 安全：映像各节都能读（测试用的文件自己编的），这个测试里没有别的线程改它
    unsafe { std::slice::from_raw_parts(placed.base() as *const u8, placed.size() as usize) }
}

#[test]
fn exe_and_ntdll_are_placed_like_any_image() {
    let (Some(ntdll_path), Some(hello_path)) = (fake_ntdll("x86_64-w64-mingw32-gcc"), hello()) else { return };
    let calls = Calls::<TestHost, Alone>::new(Alone, pages());
    let ntdll = load::place(&calls, &ntdll_path, |_| panic!("ntdll.dll 没有导入")).unwrap();
    let exe = load::place(&calls, &hello_path, |import| {
        assert!(import.dll.eq_ignore_ascii_case("ntdll.dll"), "{import:?}");
        let Imported::Name(name) = &import.what else { panic!("{import:?}") };
        Ok(ntdll.export(name)?.unwrap_or_else(|| panic!("没有 {name}")))
    })
    .unwrap();
    assert_ne!(ntdll.base(), exe.base());

    // 查得到：是映像，申请时的保护是 PAGE_EXECUTE_WRITECOPY，文件头只读，代码节能执行
    let file = std::fs::read(&hello_path).unwrap();
    let image = Image::parse(&file).unwrap();
    for placed in [&ntdll, &exe] {
        let info = calls.space.query(placed.base()).unwrap();
        let seen = (info.kind, info.allocation_base, info.allocation_protect, info.protect, info.state);
        assert_eq!(seen, (Kind::Image as u32, placed.base(), PAGE_EXECUTE_WRITECOPY, PAGE_READONLY, MEM_COMMIT));
    }
    let text = image.sections.iter().find(|s| s.executable()).unwrap();
    assert_eq!(calls.space.query(exe.base() + u64::from(text.rva)).unwrap().protect, PAGE_EXECUTE_READ);
    assert_eq!(exe.entry(), Some(exe.base() + u64::from(image.entry_rva)));

    // 导入的函数接好了。能写的节就像程序自己写了一样：写时复制的页复制出来，变成 PAGE_READWRITE（image_written）
    let imports = image.imports(memory(&exe)).unwrap();
    assert_eq!(imports.len(), 2);
    for import in imports {
        let Imported::Name(name) = &import.what else { unreachable!() };
        let at = exe.base() + u64::from(import.slot);
        // 安全：在刚放好的映像里，能读
        let got = unsafe { (at as *const u64).read_unaligned() };
        assert_eq!(Some(got), ntdll.export(name).unwrap(), "{name}");
        let section =
            image.sections.iter().find(|s| (s.rva..s.rva + s.pages_in_memory()).contains(&import.slot)).unwrap();
        let want = if section.writable() { PAGE_READWRITE } else { PAGE_READONLY };
        assert_eq!(calls.space.query(at).unwrap().protect, want, "{name} 所在的那一页");
    }

    // 只读的页：先改成能写，写完改回只读（Windows 的加载程序接导入表也是这样）
    calls.patch(exe.base() + 0x40, b"base").unwrap();
    assert_eq!(&memory(&exe)[0x40..0x44], b"base");
    assert_eq!(calls.space.query(exe.base()).unwrap().protect, PAGE_READONLY);
    assert!(calls.patch(exe.base() + exe.size(), b"x").is_err(), "映像后面不是它的");
    // 跨两页：两页都写到，各自的保护照旧
    let edge = exe.base() + 0x1000 - 2;
    let before = [calls.space.query(edge).unwrap().protect, calls.space.query(edge + 2).unwrap().protect];
    calls.patch(edge, b"edge").unwrap();
    assert_eq!(&memory(&exe)[0x1000 - 2..0x1000 + 2], b"edge");
    assert_eq!([calls.space.query(edge).unwrap().protect, calls.space.query(edge + 2).unwrap().protect], before);

    // 内存归程序：程序自己能取消，取消以后查到的是空的
    calls.space.unmap_view(exe.base()).unwrap();
    assert_eq!(calls.space.query(exe.base()).unwrap().state, MEM_FREE);
}

#[test]
fn what_cannot_be_placed_says_why() {
    let Some(ntdll32) = fake_ntdll("i686-w64-mingw32-gcc") else { return };
    let calls = Calls::<TestHost, Alone>::new(Alone, pages());
    let error = load::place(&calls, &ntdll32, |_| unreachable!()).err().unwrap().to_string();
    assert!(error.contains("别的处理器"), "{error}");
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-such.dll");
    let error = load::place(&calls, &missing, |_| unreachable!()).err().unwrap().to_string();
    assert!(error.contains("no-such.dll"), "{error}");
    // 找不到要导入的东西：放好的那一份不留在程序的内存里。留着的话，再放一次就是第二份视图，放不回自己的地址
    let (Some(ntdll), Some(hello)) = (fake_ntdll("x86_64-w64-mingw32-gcc"), hello()) else { return };
    let ntdll = load::place(&calls, &ntdll, |_| unreachable!()).unwrap();
    let error = load::place(&calls, &hello, |import| Err(load::Error::Missing(format!("{import:?}")))).err().unwrap();
    assert!(error.to_string().contains("没有程序要用的") && error.to_string().contains("ntdll.dll"), "{error}");
    let find = |import: &base_pe::Import| {
        let Imported::Name(name) = &import.what else { unreachable!() };
        Ok(ntdll.export(name)?.unwrap())
    };
    let first = load::place(&calls, &hello, find).unwrap();
    // 同一个文件第二份：真 Windows 返回 40000003、不改重定位，要加载程序自己改，底座的近路还没做
    let error = load::place(&calls, &hello, find).err().unwrap().to_string();
    assert!(error.contains("40000003"), "{error}");
    assert_eq!(calls.space.query(first.base()).unwrap().allocation_base, first.base());
}

/// 三种近路接不了的导入：先拒绝并说明，别把地址接错（顾问 19:00）。
#[test]
fn imports_the_shortcut_cannot_bind_are_refused() {
    let (Some(hello), Some(ntdll)) = (hello(), fake_ntdll("x86_64-w64-mingw32-gcc")) else { return };
    let calls = Calls::<TestHost, Alone>::new(Alone, pages());

    // 转发的导出：地址落在导出目录里，指的是「别的dll.函数名」这串字，不是代码
    let dir = hello.parent().unwrap();
    let def = dir.join("forward.def");
    std::fs::write(&def, "LIBRARY ntdll.dll\nEXPORTS\nNtWriteFile = other.NtWriteFile\nNtTerminateProcess\n").unwrap();
    let source = "__declspec(dllexport) long NtTerminateProcess(void) { return 2; }\nint entry(void) { return 1; }\n";
    let Some(forwarding) =
        compile("x86_64-w64-mingw32-gcc", "forwarding.dll", source, &[DLL, &[def.to_str().unwrap()]].concat())
    else {
        return;
    };
    let forwarding = load::place(&calls, &forwarding, |_| unreachable!()).unwrap();
    let error = forwarding.export("NtWriteFile").err().unwrap().to_string();
    assert!(error.contains("转给别的 dll"), "{error}");
    let error = load::place(&calls, &hello, |import| load::from_ntdll(&forwarding, import)).err().unwrap().to_string();
    assert!(error.contains("转给别的 dll"), "{error}");

    // 按序号导入、从别的 dll 导入
    let ntdll = load::place(&calls, &ntdll, |_| unreachable!()).unwrap();
    let import = |dll: &str, what| base_pe::Import { dll: dll.into(), what, slot: 0 };
    let error = load::from_ntdll(&ntdll, &import("ntdll.dll", Imported::Ordinal(1))).err().unwrap().to_string();
    assert!(error.contains("按序号导入"), "{error}");
    // 名字一样也不行：近路只认 ntdll.dll 自己的
    let error = load::from_ntdll(&ntdll, &import("KERNEL32.dll", Imported::Name("NtWriteFile".into())));
    let error = error.err().unwrap().to_string();
    assert!(error.contains("KERNEL32.dll"), "{error}");
    let error =
        load::from_ntdll(&ntdll, &import("NTDLL.DLL", Imported::Name("NtNothing".into()))).err().unwrap().to_string();
    assert!(error.contains("NtNothing"), "{error}");
    assert_eq!(
        load::from_ntdll(&ntdll, &import("NTDLL.DLL", Imported::Name("NtWriteFile".into()))).unwrap(),
        ntdll.export("NtWriteFile").unwrap().unwrap()
    );

    // 延迟导入表（文档「PE Format」的 Delay-Load Import Tables，目录第 13 项）：近路不接，放之前就拒绝
    let mut file = std::fs::read(&hello).unwrap();
    let pe = u32::from_le_bytes(file[0x3c..0x40].try_into().unwrap()) as usize;
    let delay = pe + 24 + 112 + 13 * 8;
    file[delay..delay + 8].copy_from_slice(&[0x00, 0x10, 0, 0, 0x20, 0, 0, 0]);
    let delayed = dir.join("delayed.exe");
    std::fs::write(&delayed, file).unwrap();
    let error = load::place(&calls, &delayed, |import| load::from_ntdll(&ntdll, import)).err().unwrap().to_string();
    assert!(error.contains("延迟导入"), "{error}");
}
