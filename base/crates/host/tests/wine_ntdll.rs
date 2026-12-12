// SPDX-License-Identifier: LGPL-2.1-or-later
//! 把借来当脚手架的 ntdll.dll（Keainie Wine 的）映射进来，执行里面几个不靠系统调用、不看线程数据块的函数。
//! 进程里没有 Wine 的 unix 侧代码，也没有 wineserver。由 scripts/check-base.sh 核对 sha256 后用 KEAINIE_BASE_NTDLL 传进来。
#![cfg(target_arch = "x86_64")]

use base_host::Module;
use std::ffi::c_void;

unsafe extern "win64" fn descending(a: *const c_void, b: *const c_void) -> i32 {
    let (a, b) = unsafe { (*a.cast::<i32>(), *b.cast::<i32>()) };
    b.cmp(&a) as i32
}

#[test]
#[ignore = "要本机装了钉死的运行时，scripts/check-base.sh 会带上"]
fn plain_ntdll_functions_run() {
    let file = std::fs::read(std::env::var_os("KEAINIE_BASE_NTDLL").expect("KEAINIE_BASE_NTDLL")).unwrap();
    let module = Module::map(&file).unwrap();
    let find = |name: &str| module.export(name).unwrap().unwrap_or_else(|| panic!("没有导出 {name}"));

    // 原型见微软公开文档：C 运行时的 strlen、qsort，wdm 的 RtlCompareMemory（返回从头开始相同的字节数）
    type Strlen = unsafe extern "win64" fn(*const u8) -> usize;
    type CompareMemory = unsafe extern "win64" fn(*const u8, *const u8, usize) -> usize;
    type Compare = unsafe extern "win64" fn(*const c_void, *const c_void) -> i32;
    type Qsort = unsafe extern "win64" fn(*mut c_void, usize, usize, Compare);
    unsafe {
        let strlen: Strlen = std::mem::transmute(find("strlen"));
        assert_eq!((strlen(c"".as_ptr().cast()), strlen(c"keainie".as_ptr().cast())), (0, 7));

        let compare: CompareMemory = std::mem::transmute(find("RtlCompareMemory"));
        assert_eq!(compare(b"abcdef".as_ptr(), b"abcxef".as_ptr(), 6), 3);

        // ntdll 的代码反过来调用底座的比较函数
        let qsort: Qsort = std::mem::transmute(find("qsort"));
        let mut numbers: Vec<i32> = (0..10_000).map(|i| (i * 7919) % 10_007).collect();
        let mut want = numbers.clone();
        want.sort_by(|a, b| b.cmp(a));
        qsort(numbers.as_mut_ptr().cast(), numbers.len(), 4, descending);
        assert!(numbers == want);
    }
}
