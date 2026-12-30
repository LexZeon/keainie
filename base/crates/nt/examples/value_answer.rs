// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0198、0200：在已经打开的键上读值和列举值。量找值、摆答案和释放，不含宿主写回。
use base_nt::registry::{
    Registry, ValueAnswer, KEY_VALUE_BASIC_INFORMATION, KEY_VALUE_FULL_INFORMATION, KEY_VALUE_PARTIAL_INFORMATION,
    REG_OPTION_VOLATILE,
};
use base_nt::Status;
use std::{hint::black_box, time::Instant};

fn measure(label: &str, times: u32, read: impl Fn() -> Result<ValueAnswer, Status>) -> Result<(), Status> {
    let answer = read()?;
    for _ in 0..128 {
        black_box(read()?);
    }
    let start = Instant::now();
    for _ in 0..times {
        black_box(read()?);
    }
    let ns = start.elapsed().as_secs_f64() * 1e9 / f64::from(times);
    println!("{label} {times} {} {} {ns:.2}", answer.bytes.len(), answer.bytes.capacity());
    Ok(())
}

fn main() -> Result<(), Status> {
    let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    let registry = Registry::new("S-1-5-21-0-0-0-1000");
    let (key, _) = registry.create(None, &wide(r"\Registry\Machine\Software\Settings"), &[], 0, REG_OPTION_VOLATILE)?;
    let name = wide("WindowPlacement");
    let upper = wide("WINDOWPLACEMENT");
    key.set_value(&name, 4, &1u32.to_le_bytes())?;
    measure("basic", 200_000, || key.query_value(&name, KEY_VALUE_BASIC_INFORMATION))?;
    measure("full", 200_000, || key.query_value(&name, KEY_VALUE_FULL_INFORMATION))?;
    measure("partial", 200_000, || key.query_value(&name, KEY_VALUE_PARTIAL_INFORMATION))?;
    measure("upper", 100_000, || key.query_value(&upper, KEY_VALUE_PARTIAL_INFORMATION))?;
    measure("enum", 200_000, || key.enumerate_value(0, KEY_VALUE_FULL_INFORMATION))?;
    key.set_value(&vec![0x4e00; 4096], 4, &1u32.to_le_bytes())?;
    measure("long", 50_000, || key.enumerate_value(1, KEY_VALUE_PARTIAL_INFORMATION))?;
    key.set_value(&name, 3, &[0x5a; 4096])?;
    measure("binary", 50_000, || key.query_value(&name, KEY_VALUE_FULL_INFORMATION))?;
    Ok(())
}
