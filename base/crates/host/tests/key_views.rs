// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0319、补丁 0016。照 wowmark.c 从同一把父键再打开子键，核对两种位数的真机路径。
#![cfg(target_os = "macos")]

mod waits;

use base_host::pages::MacPages;
use base_nt::handles::Handle;
use base_nt::registry::view::{KEY_WOW64_32KEY, KEY_WOW64_64KEY};
use base_nt::registry::{KEY_ALL_ACCESS, REG_CREATED_NEW_KEY};
use base_nt::Status;
use std::sync::Arc;
use waits::{call, Alone, TestCalls};

const VIEWS: [(&str, u32); 3] = [("none", 0), ("low", KEY_WOW64_32KEY), ("high", KEY_WOW64_64KEY)];

fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn open(calls: &Arc<TestCalls>, op: &str, root: Handle, name: &str, view: u32) -> Result<Handle, Status> {
    let text = wide(name);
    let len = (text.len() * 2) as u64;
    let string = [len | len << 16, text.as_ptr() as u64];
    let attrs = [48, root as u64, string.as_ptr() as u64, 0x40, 0, 0];
    let mut handle: Handle = 0;
    let mut made = 0u32;
    let args = [
        &raw mut handle as u64,
        u64::from(KEY_ALL_ACCESS | view),
        attrs.as_ptr() as u64,
        0,
        0,
        0,
        &raw mut made as u64,
    ];
    let status = call(calls, op, &args);
    if status != Status::SUCCESS {
        return Err(status);
    }
    if op == "NtCreateKey" {
        assert_eq!(made, REG_CREATED_NEW_KEY);
    }
    assert_eq!(calls.handles.get(handle)?.access, KEY_ALL_ACCESS);
    Ok(handle)
}

/// NtQueryKey/name，照 wowmark.c 把用户号换成 *。
fn path(calls: &Arc<TestCalls>, handle: Handle) -> String {
    let mut name = [0u16; 256];
    let mut size = 0u32;
    let args = [handle as u64, 3, name.as_mut_ptr() as u64, 512, &raw mut size as u64];
    assert_eq!(call(calls, "NtQueryKey", &args), Status::SUCCESS);
    assert_eq!(size, 4 + u32::from(name[0]));
    assert!(size <= 512 && size.is_multiple_of(2));
    String::from_utf16_lossy(&name[2..size as usize / 2]).replace("S-1-5-21-1_Classes", "*_Classes")
}

fn check(low: bool, answers: &str, differences: &mut Vec<String>) -> Result<(), Status> {
    let calls = Arc::new(TestCalls::new(Alone, MacPages::without_low()));
    // wowmark.c 先用程序的默认视图建用户 CLSID。另一边没有，不能退回有的那边。
    let user = if low { r"WOW6432Node\CLSID" } else { "CLSID" };
    for path in [
        r"MACHINE\SOFTWARE\Classes\CLSID",
        r"MACHINE\SOFTWARE\Classes\WOW6432Node\CLSID",
        r"MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion",
        r"MACHINE\SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion",
        &format!(r"USER\S-1-5-21-1_Classes\{user}"),
    ] {
        let mut parent = calls.registry.open(None, &wide(r"\REGISTRY"), 0)?;
        for part in path.split('\\') {
            parent = calls.registry.create(Some(&parent), &wide(part), &[], 0, 0)?.0;
        }
    }
    let mut checked = 0;
    let mut compare = |id: &str, got: String| {
        checked += 1;
        let prefix = format!("Mark/{id}\t");
        let wanted = answers.lines().find_map(|line| line.strip_prefix(&prefix));
        if wanted != Some(&got) {
            differences.push(format!("{} {id} 得 {got}，真机 {wanted:?}", if low { 32 } else { 64 }));
        }
    };
    for (case, parent, child) in [
        ("root", r"\REGISTRY\MACHINE", r"SOFTWARE\Microsoft"),
        ("classes", r"\REGISTRY\MACHINE\SOFTWARE\Classes", "CLSID"),
        ("own_classes", r"\REGISTRY\USER\S-1-5-21-1_Classes", "CLSID"),
        ("microsoft", r"\REGISTRY\MACHINE\SOFTWARE\Microsoft", r"Windows\CurrentVersion"),
    ] {
        // 三个句柄同时开着，交替用，不能把视图记到共享的键上。
        let mut parents = Vec::new();
        for (tag, view) in VIEWS {
            parents.push((tag, open(&calls, "NtOpenKeyEx", 0, parent, view)?));
        }
        for (tag, view) in VIEWS {
            for &(from, handle) in &parents {
                let id = format!("{case}_{from}_{tag}");
                match open(&calls, "NtOpenKey", handle, child, view) {
                    Ok(key) => {
                        compare(&id, format!("0 {}", path(&calls, key)));
                        if view == 0 {
                            let made = open(&calls, "NtCreateKey", key, "KeainieProbe", 0)?;
                            compare(&format!("made_{case}_{from}_next"), format!("0 how=1 {}", path(&calls, made)));
                            assert_eq!(call(&calls, "NtDeleteKey", &[made as u64]), Status::SUCCESS);
                        }
                    }
                    Err(Status::OBJECT_NAME_NOT_FOUND) => compare(&id, "2".into()),
                    Err(status) => return Err(status),
                }
            }
        }
    }
    if differences.is_empty() {
        assert_eq!(checked, 47); // 4 组 × 9 种开法，默认打开成功的 11 把各建一把子键
    }
    Ok(())
}

/// regshare.c 的 gone_create、back：删掉父键以后，旧句柄不能在同名新键下面建子键。
/// wowmark.c 的 classes_*：区分默认、显式选 32 位和继承。两边都放一把已有的键，
/// 还要查从旧句柄能不能把它打开，以及确实没有在任何一边写入。
fn deleted_parent() -> Result<(), Status> {
    let calls = Arc::new(TestCalls::new(Alone, MacPages::without_low()));
    let parent = r"\REGISTRY\MACHINE\SOFTWARE\Classes";
    let old = open(&calls, "NtCreateKey", 0, parent, KEY_WOW64_32KEY)?;
    let default = open(&calls, "NtOpenKey", 0, parent, 0)?;
    let high = open(&calls, "NtOpenKey", 0, parent, KEY_WOW64_64KEY)?;
    assert_eq!(call(&calls, "NtDeleteKey", &[old as u64]), Status::SUCCESS);
    let fresh = open(&calls, "NtCreateKey", 0, parent, KEY_WOW64_64KEY)?;
    let node = open(&calls, "NtCreateKey", fresh, "WOW6432Node", KEY_WOW64_64KEY)?;
    for handle in [fresh, node] {
        open(&calls, "NtCreateKey", handle, "Interface", KEY_WOW64_64KEY)?;
    }
    for (from, handle) in [("none", default), ("low", old), ("high", high)] {
        for (tag, view) in VIEWS {
            for (op, name) in [("NtOpenKey", "Interface"), ("NtOpenKeyEx", "Interface"), ("NtCreateKey", "CLSID")] {
                let got = open(&calls, op, handle, name, view);
                assert_eq!(got, Err(Status::KEY_DELETED), "{from} → {tag} {op}");
            }
        }
    }
    for handle in [fresh, node] {
        assert_eq!(open(&calls, "NtOpenKey", handle, "CLSID", KEY_WOW64_64KEY), Err(Status::OBJECT_NAME_NOT_FOUND));
        open(&calls, "NtOpenKey", handle, "Interface", KEY_WOW64_64KEY)?;
    }
    Ok(())
}

/// wow::turn_on 作用于整个进程。单独一个测试程序，先验 64 位，再按 ADR 0319 传入换宽后的参数。
#[test]
fn relative_key_views_match_both_wowmark_answers() -> Result<(), Status> {
    let mut differences = Vec::new();
    deleted_parent()?;
    check(false, include_str!("../../../../tools/nt-answers/wowmark/windows-2025.tsv"), &mut differences)?;
    base_nt::wow::turn_on(false);
    deleted_parent()?;
    check(true, include_str!("../../../../tools/nt-answers/wowmark32/windows-2025.tsv"), &mut differences)?;
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    Ok(())
}
