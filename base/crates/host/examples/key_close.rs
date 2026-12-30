// SPDX-License-Identifier: LGPL-2.1-or-later
//! 据 ADR 0198、0247 和 NtOpenKey/other_case，从宿主入口量同一把键反复开关的时间。
#[path = "../tests/waits/mod.rs"]
mod waits;

use base_host::{calls::Arguments, pages::MacPages};
use base_nt::{handles::Handle, registry::KEY_READ, Status};
use std::{sync::Arc, time::Instant};
use waits::{Alone, TestCalls};

fn main() -> Result<(), Status> {
    let calls = Arc::new(TestCalls::new(Alone, MacPages::without_low()));
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let path = r"\Registry\Machine\Software\Classes\CLSID\{00000000-0000-0000-0000-000000000001}\InprocServer32";
    let mut key = calls.registry.open(None, &wide(r"\Registry"), 0)?;
    for part in path.split('\\').skip(2) {
        key = calls.registry.create(Some(&key), &wide(part), &[], 0, 0)?.0;
    }
    let dispatch = calls.by_number([(1, "NtOpenKey".into()), (2, "NtClose".into())].into());
    let call = |number, args: &[u64; 8]| {
        // 安全：两种调用的参数各不超过八个，参数和它们指向的名字、句柄槽都活到调用返回。
        let status = Status(dispatch(number, unsafe { Arguments::new(args.as_ptr()) }));
        if status == Status::SUCCESS {
            Ok(())
        } else {
            Err(status)
        }
    };
    let open = |root: Handle, name: &[u16]| {
        let len = name.len() as u64 * 2;
        let string = [len | len << 16, name.as_ptr() as u64];
        let attrs = [48, root as u64, string.as_ptr() as u64, 0x40, 0, 0];
        let mut handle: Handle = 0;
        call(1, &[&raw mut handle as u64, u64::from(KEY_READ), attrs.as_ptr() as u64, 0, 0, 0, 0, 0])?;
        Ok::<_, Status>(handle)
    };
    let close = |handle: Handle| call(2, &[handle as u64, 0, 0, 0, 0, 0, 0, 0]);
    let software = open(0, &wide(r"\Registry\Machine\Software"))?;
    for (label, root, name) in [("relative", software, wide("cLASSES")), ("absolute", 0, wide(path))] {
        let once = || close(open(root, &name)?);
        for _ in 0..256 {
            once()?;
        }
        let times = 50_000;
        let start = Instant::now();
        for _ in 0..times {
            once()?;
        }
        let ns = start.elapsed().as_secs_f64() * 1e9 / f64::from(times);
        println!("{label} {times} {ns:.2}");
    }
    close(software)
}
