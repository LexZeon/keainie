// SPDX-License-Identifier: LGPL-2.1-or-later
//! 真 Windows q_env.h 的 env_child_*。用本进程的启动参数和内存里的 START 消息，
//! 验底座从父程序读到的块、交给子程序的块。这里没经过 CreateProcessW 和进程间的套接字。

use super::objects::tests::{Alone, TestHost};
use super::Calls;
use crate::child::{self, Launch};
use crate::configured;
use base_nt::start::{Start, Startup};

fn transfer(given: &[String]) -> Result<Vec<String>, &'static str> {
    let calls = Calls::<TestHost, Alone>::new(Alone, crate::pages::MacPages::without_low());
    let image = r"C:\child.exe";
    let start = Start {
        image,
        directory: r"C:\",
        command_line: image,
        environment: given,
        input: 0,
        output: 0,
        error: 0,
        startup: &Startup::of_the_first(image),
    };
    let mut params = start.lay_out(0).map_err(|_| "量参数")?;
    let at = params.as_ptr() as u64;
    params.copy_from_slice(&start.lay_out(at).map_err(|_| "写参数")?);
    let launch = calls.read_launch(at).map_err(|_| "读参数")?;
    let mut channel = Vec::new();
    child::send(&mut channel, child::START, &launch.encode()).map_err(|_| "写消息")?;
    let (kind, body) = child::receive(&mut channel.as_slice()).map_err(|_| "读消息")?.ok_or("缺消息")?;
    assert_eq!(kind, child::START);
    Ok(Launch::decode(&body).ok_or("解消息")?.environment)
}

// ADR 0320：即使管理器的传递项还在，也不能重新读它或登记项。
fn child_block(given: &[String], narrow: bool) -> Vec<String> {
    let mut loaded = false;
    let result = configured::environment(given, false, narrow, || {
        loaded = true;
        (Some(vec!["PATH=registry".into()]), Some("5:A44=x".into()))
    });
    assert!(!loaded);
    result
}

#[test]
fn given_blocks_keep_their_order_and_count_in_transit() -> Result<(), &'static str> {
    // 2025 两种位数：given 44040d、unsorted 440301、empty 440000、ansi 440101（转宽以后）。
    for entries in
        [&[r"=C:=C:\k44", "A44=one", "b44=Two", "K44=中文"][..], &["Z44=z", "A44=a", "m44=m"], &[], &["A44=x"]]
    {
        let mut given: Vec<_> = entries.iter().copied().map(String::from).collect();
        let received = transfer(&given)?;
        assert_eq!(received, given);
        // ADR 0257、bareenv.c：借来的库靠这项认用户目录。比真机多一项，只准多这一项。
        given.push("KEAINIE_USERNAME=Keainie".into());
        for narrow in [false, true] {
            assert_eq!(child_block(&received, narrow), given);
        }
    }
    Ok(())
}

#[test]
fn parent_changes_survive_same_and_mixed_bitness() -> Result<(), &'static str> {
    // q_env.h 的 null_same 在同位数整块相同。跨位数按 WOW64 Implementation Details 和
    // env_self_* 核对处理器、两组程序目录。其它项要保留原位，不能复活已经删掉的值。
    let registry = [
        "Choice=registry",
        "CommonProgramFiles=common",
        "CommonProgramFiles(x86)=common32",
        "CommonProgramW6432=common",
        "PROCESSOR_ARCHITECTURE=AMD64",
        "ProgramFiles=bin",
        "ProgramFiles(x86)=bin32",
        "ProgramW6432=bin",
    ]
    .map(String::from);
    for parent32 in [false, true] {
        let mut parent = configured::environment(&[], true, parent32, || {
            (Some(registry.to_vec()), Some("10:choice=old6:Gone=x6:Empty=".into()))
        });
        assert_eq!(parent[0], "Choice=old");
        assert!(parent.iter().any(|v| v == "Gone=x"));
        parent.retain(|v| v != "Gone=x");
        parent[0] = "Choice=新😀=\n%TEMP%".into();
        let received = transfer(&parent)?;
        assert_eq!(received, parent);
        for child32 in [false, true] {
            let got = child_block(&received, child32);
            if child32 == parent32 {
                assert_eq!(got, parent);
            }
            let mut want = vec![
                "Choice=新😀=\n%TEMP%",
                if child32 { "CommonProgramFiles=common32" } else { "CommonProgramFiles=common" },
                "CommonProgramFiles(x86)=common32",
                "CommonProgramW6432=common",
                "Empty=",
            ];
            if child32 {
                want.extend(["PROCESSOR_ARCHITECTURE=x86", "PROCESSOR_ARCHITEW6432=AMD64", "ProgramFiles=bin32"]);
            } else {
                want.extend(["PROCESSOR_ARCHITECTURE=AMD64", "ProgramFiles=bin"]);
            }
            want.extend(["ProgramFiles(x86)=bin32", "ProgramW6432=bin", "KEAINIE_USERNAME=Keainie"]);
            assert_eq!(got, want);
        }
    }
    Ok(())
}

#[test]
fn child_command_drops_settings() {
    // ADR 0320：查准备好的命令，不改测试进程自己的环境，也不用真正启动它。
    let mut command = std::process::Command::new("keainie-base");
    command.env(configured::CONFIGURED, "5:A44=x");
    child::settle_environment(&mut command);
    assert!(command.get_envs().any(|(key, value)| key == configured::CONFIGURED && value.is_none()));
}
