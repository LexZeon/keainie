// SPDX-License-Identifier: LGPL-2.1-or-later
//! 用真的 ntdll.dll（Keainie Wine 的，第 ① 关借来当脚手架）核对。文件不进仓库，由 scripts/check-base.sh 核对 sha256 后用
//! KEAINIE_BASE_NTDLL 传进来；没有那个运行时的机器上跳过（所以标了 ignore）。

use base_pe::{Export, Image, MACHINE_AMD64};

/// 底座启动时要从 ntdll.dll 里取的函数和变量，名单见 docs/base-handbook.md 的知识地图。
const NEEDED: [&str; 12] = [
    "DbgUiRemoteBreakin",
    "KiRaiseUserExceptionDispatcher",
    "KiUserApcDispatcher",
    "KiUserCallbackDispatcher",
    "KiUserExceptionDispatcher",
    "LdrInitializeThunk",
    "LdrSystemDllInitBlock",
    "RtlUserThreadStart",
    "__wine_ctrl_routine",
    "__wine_syscall_dispatcher",
    "__wine_unix_call_dispatcher",
    "__wine_unixlib_handle",
];

#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn ntdll_lays_out_anywhere_and_has_what_we_need() {
    let file = std::fs::read(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL")).unwrap();
    let image = Image::parse(&file).unwrap();
    assert_eq!(image.machine, MACHINE_AMD64);

    let size = u64::from(image.size_of_image);
    let lay_out = |base: u64| {
        let mut out = vec![0; image.size_of_image as usize];
        image.lay_out_relocated(base, &mut out).unwrap();
        out
    };
    let (near, far) = (0x7ff8_0000_0000u64, 0x6fff_1234_0000u64);
    let (a, b) = (lay_out(near), lay_out(far));
    // 两个地址的结果里，不一样的地方只能是指针：一个指进自己的映像，另一个指到对应的位置
    let (mut at, mut pointers) = (0, 0);
    while let Some(next) = a[at..].iter().zip(&b[at..]).position(|(x, y)| x != y) {
        // 两个基址低 16 位都是 0，不同的字节从指针的第 2 个字节开始
        let start = at + next - 2;
        let read = |m: &[u8]| u64::from_le_bytes(m[start..start + 8].try_into().unwrap());
        let (x, y) = (read(&a), read(&b));
        assert!(
            x.wrapping_sub(near) <= size && x.wrapping_sub(near) == y.wrapping_sub(far),
            "{start:#x}：{x:#x} {y:#x}"
        );
        pointers += 1;
        at = start + 8;
    }
    // 文件钉死了 sha256，所以数目也是定的：objdump -p 列出 223 项 DIR64，再加文件头里的 ImageBase
    assert_eq!(pointers, 1 + 223);

    for name in NEEDED {
        let Some(Export::Rva(rva)) = image.export(&a, name).unwrap() else { panic!("ntdll.dll 没有 {name}") };
        let section = image.sections.iter().find(|s| rva >= s.rva && rva - s.rva < s.virtual_size).unwrap();
        let data =
            name.starts_with("__wine_unix") || name == "__wine_syscall_dispatcher" || name == "LdrSystemDllInitBlock";
        assert_eq!(section.executable(), !data, "{name} 在 {}", String::from_utf8_lossy(&section.name));
        println!("{rva:08x} {name}");
    }
}

/// 运行时 dll 里的注册脚本（WINE_REGISTRY 类资源，ADR 0262）：mmdevapi.dll 和 ntdll.dll 在同一个文件夹，里面有 MMDeviceEnumerator 的类
#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn runtime_dlls_carry_registration_scripts() {
    let ntdll = std::path::PathBuf::from(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL"));
    let file = std::fs::read(ntdll.with_file_name("mmdevapi.dll")).unwrap();
    let scripts = Image::parse(&file).unwrap().resources("WINE_REGISTRY").unwrap();
    assert!(!scripts.is_empty());
    let text = String::from_utf8_lossy(scripts[0]);
    assert!(text.contains("{BCDE0395-E52F-467C-8E3D-C4579291692E}"), "{text}");
    assert!(Image::parse(&file).unwrap().resources("NO_SUCH_KIND").unwrap().is_empty());
}
