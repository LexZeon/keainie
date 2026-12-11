//! `keainie doctor`：这台 Mac 能不能用、还差什么、该谁去补。

use std::process::Command;

use keainie_core::{Check, Fix, FixBy, Home, HostInfo, Level, Report, Runtime};

/// 最低系统版本。暂定 13；等运行时和图形后端的版本钉死、核实它们的要求后再调整。
const MIN_MACOS: u32 = 13;
const RECOMMENDED_FREE_GIB: u64 = 50;

pub fn run(home: &Home) -> Report {
    let host = HostInfo::probe(home.root());
    let mut checks = Vec::new();

    checks.push(if host.apple_silicon {
        Check::pass("apple-silicon", Level::Required, format!("Apple 芯片：{}", host.chip))
    } else {
        Check::fail(
            "apple-silicon",
            Level::Required,
            "不是 Apple 芯片的 Mac",
            Fix { by: FixBy::User, command: None, note: "Keainie 只支持 Apple 芯片（M 系列）的 Mac".into() },
        )
    });

    if host.translated {
        checks.push(Check::fail(
            "native",
            Level::Recommended,
            "Keainie 自己正在被 Rosetta 转译运行",
            Fix {
                by: FixBy::Agent,
                command: None,
                note: "请用 arm64 原生的 Keainie（在 arm64 终端里重新编译安装）".into(),
            },
        ));
    }

    let major = host.macos_major();
    checks.push(if major >= MIN_MACOS {
        Check::pass("macos", Level::Required, format!("macOS {}（{}）", host.macos_version, host.macos_build))
    } else {
        Check::fail(
            "macos",
            Level::Required,
            format!("macOS {} 太旧，至少要 {MIN_MACOS}", host.macos_version),
            Fix { by: FixBy::User, command: None, note: format!("把系统升级到 macOS {MIN_MACOS} 或更新") },
        )
    });

    checks.push(if host.rosetta {
        Check::pass("rosetta", Level::Required, "已装 Rosetta 2（x64 游戏靠它转译）")
    } else {
        Check::fail(
            "rosetta",
            Level::Required,
            "没装 Rosetta 2：x64 的 Windows 游戏和目前的 Wine 构建都要靠它",
            Fix {
                by: FixBy::User,
                command: Some("softwareupdate --install-rosetta".into()),
                note: "安装时要接受苹果的许可协议，请你本人在「终端」里运行".into(),
            },
        )
    });

    let (runtimes, problems) = keainie_wine::discover(home, host.rosetta);
    let usable: Vec<_> = runtimes.iter().filter(|r| !r.info().needs_rosetta || host.rosetta).collect();
    checks.push(match (usable.first(), runtimes.first()) {
        (Some(rt), _) => {
            let i = rt.info();
            Check::pass("wine-runtime", Level::Required, format!("Wine 运行时 {}：{}", i.id, i.version))
        }
        (None, Some(rt)) => Check::fail(
            "wine-runtime",
            Level::Required,
            format!("找到 Wine 运行时 {}，但它要 Rosetta 2 才能运行", rt.info().id),
            Fix {
                by: FixBy::User,
                command: Some("softwareupdate --install-rosetta".into()),
                note: "先装 Rosetta 2".into(),
            },
        ),
        (None, None) => Check::fail(
            "wine-runtime",
            Level::Required,
            if problems.is_empty() {
                "还没有 Wine 运行时".to_string()
            } else {
                format!("没有能用的 Wine 运行时（{}）", problems.join("；"))
            },
            Fix {
                by: FixBy::Agent,
                command: Some("keainie runtime install".into()),
                note: format!(
                    "下载钉死版本的 Wine（默认 {}，连同它依赖的官方构建共约 {} MB）并核对 sha256",
                    keainie_wine::pins::DEFAULT,
                    keainie_wine::pins::find(keainie_wine::pins::DEFAULT)
                        .map(|p| keainie_wine::pins::download_bytes(p) >> 20)
                        .unwrap_or(0)
                ),
            },
        ),
    });

    // D3D10/11 游戏要靠 DXMT；官方 Wine 构建只有 wined3d，在 macOS 上只能给到特性级别 9_3。
    let dxmt_pin = keainie_wine::components::find("dxmt");
    let dxmt_dir = dxmt_pin.and_then(|p| keainie_wine::components::installed(home, p));
    let dxmt_rt = usable.iter().find(|r| r.info().features.dxmt());
    checks.push(match (dxmt_rt, &dxmt_dir) {
        (Some(rt), Some(_)) => Check::pass(
            "graphics-dxmt",
            Level::Recommended,
            format!("D3D10/11 可以走 DXMT（运行时 {}，组件 {}）", rt.info().id, dxmt_pin.map(|p| p.id).unwrap_or("?")),
        ),
        (Some(rt), None) => Check::fail(
            "graphics-dxmt",
            Level::Recommended,
            format!("运行时 {} 支持 DXMT，但还没装 DXMT 组件", rt.info().id),
            Fix {
                by: FixBy::Agent,
                command: Some("keainie component install dxmt".into()),
                note: "从 DXMT 官方发布页下载钉死版本（约 33 MB）并核对 sha256".into(),
            },
        ),
        (None, _) => Check::fail(
            "graphics-dxmt",
            Level::Recommended,
            "没有支持 DXMT 的运行时：D3D10/11 游戏只能用 wined3d，基本跑不起来",
            {
                let k = keainie_wine::pins::PINS.iter().find(|p| p.deps_from.is_some());
                Fix {
                    by: FixBy::Agent,
                    command: k.map(|p| format!("keainie runtime install {}", p.id)),
                    note: format!(
                        "装 Keainie 从 CrossOver LGPL 源码自建的 Wine（预编译版，连同依赖的官方构建共约 {} MB，核对 sha256）",
                        k.map(|p| keainie_wine::pins::download_bytes(p) >> 20).unwrap_or(0)
                    ),
                }
            },
        ),
    });

    let gib = 1024 * 1024 * 1024;
    checks.push(match host.free_disk_bytes {
        Some(b) if b / gib >= RECOMMENDED_FREE_GIB => {
            Check::pass("disk", Level::Recommended, format!("剩余磁盘 {} GB", b / gib))
        }
        Some(b) => Check::fail(
            "disk",
            Level::Recommended,
            format!("剩余磁盘只有 {} GB，大型游戏一般要几十 GB", b / gib),
            Fix { by: FixBy::User, command: None, note: format!("建议至少留出 {RECOMMENDED_FREE_GIB} GB") },
        ),
        None => Check::pass("disk", Level::Info, "读不出剩余磁盘空间"),
    });

    checks.push(Check::pass(
        "cpu-memory",
        Level::Info,
        format!(
            "{} 个性能核 + {} 个效率核，内存 {} GB",
            host.performance_cores,
            host.efficiency_cores,
            host.memory_bytes / gib
        ),
    ));

    checks.push(match gpu_summary() {
        Some(s) => Check::pass("gpu", Level::Info, s),
        None => Check::pass("gpu", Level::Info, "读不出显卡信息"),
    });

    Report::new(host, checks)
}

/// 显卡名字、核心数和 Metal 支持级别，来自 `system_profiler SPDisplaysDataType -json`。
fn gpu_summary() -> Option<String> {
    let out = Command::new("/usr/sbin/system_profiler").args(["SPDisplaysDataType", "-json"]).output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let gpu = v.get("SPDisplaysDataType")?.as_array()?.first()?;
    let name = gpu.get("sppci_model").or_else(|| gpu.get("_name"))?.as_str()?;
    let cores = gpu.get("sppci_cores").and_then(|c| c.as_str()).map(|c| format!("，{c} 核")).unwrap_or_default();
    let metal = gpu
        .get("spdisplays_mtlgpufamilysupport")
        .and_then(|m| m.as_str())
        .map(|m| format!("，{}", m.trim_start_matches("spdisplays_").replace("metal", "Metal ")))
        .unwrap_or_default();
    Some(format!("显卡 {name}{cores}{metal}"))
}

pub fn print_human(r: &Report) {
    let h = &r.host;
    println!(
        "Keainie 自检（{} · {} 性能核 + {} 效率核 · {} GB · macOS {}）",
        h.chip,
        h.performance_cores,
        h.efficiency_cores,
        h.memory_bytes / (1024 * 1024 * 1024),
        h.macos_version
    );
    for c in &r.checks {
        let mark = match (c.ok, c.level) {
            (true, _) => "✓",
            (false, Level::Required) => "✗",
            (false, _) => "!",
        };
        println!("  {mark} {:<14} {}", c.id, c.summary);
        if let Some(fix) = &c.fix {
            let who = match fix.by {
                FixBy::User => "需要你本人",
                FixBy::Agent => "可以自动处理",
            };
            match &fix.command {
                Some(cmd) => println!("      → {who}：{}。命令：{cmd}", fix.note),
                None => println!("      → {who}：{}", fix.note),
            }
        }
    }
    let missing = r.checks.iter().filter(|c| c.level == Level::Required && !c.ok).count();
    if r.available {
        println!("结论：可以使用");
    } else {
        println!("结论：还不能用（{missing} 项必需条件没通过）");
    }
}
