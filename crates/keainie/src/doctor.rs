//! `keainie doctor`：这台 Mac 能不能用、还差什么、该谁去补。

use keainie_core::{Check, Fix, FixBy, Home, HostInfo, Level, Report, Runtime};

/// 最低系统版本。默认运行时 Keainie Wine 和 DXMT（官方版和 Keainie 版）的二进制都要求 macOS 15.0（otool 看 minos），
/// 更旧的系统上 Wine 根本启动不了（ADR 0022）。15 也是苹果现在还在出安全更新的最旧版本。
const MIN_MACOS: u32 = 15;
const RECOMMENDED_FREE_GIB: u64 = 50;

pub fn run(home: &Home) -> Report {
    let mut host = HostInfo::probe(home.root());
    // 显卡只在这里查（约 0.45 秒），--json 的 host.gpu 给测试报告比较不同芯片用（B67）
    host.gpu = keainie_core::host::probe_gpu();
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
    let mut usable: Vec<_> = runtimes.iter().filter(|r| !r.info().needs_rosetta || host.rosetta).collect();
    // 默认运行时排在最前面：报告和下面的检查都以它为准（新环境也默认用它）。
    usable.sort_by_key(|r| r.info().id != keainie_wine::pins::DEFAULT);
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
                    "下载钉死版本的 Wine（默认 {}，连同它依赖的 Gcenx 构建共约 {} MB）并核对 sha256",
                    keainie_wine::pins::DEFAULT,
                    keainie_wine::pins::find(keainie_wine::pins::DEFAULT)
                        .map(|p| keainie_wine::pins::download_bytes(p) >> 20)
                        .unwrap_or(0)
                ),
            },
        ),
    });

    if let Some(c) = dpi_check(home) {
        checks.push(c);
    }
    if let Some(c) = runtime_current_check(home, &usable) {
        checks.push(c);
    }
    if let Some(c) = runtime_data_check(&usable) {
        checks.push(c);
    }
    if let Some(c) = bundle_check(home) {
        checks.push(c);
    }

    // D3D10/11 游戏要靠 DXMT；上游 Wine 的构建只有 wined3d，在 macOS 上只能给到特性级别 9_3。
    let dxmt = keainie_wine::components::installed_dxmt(home);
    let dxmt_default = keainie_wine::components::find("dxmt");
    let dxmt_rt = usable.iter().find(|r| r.info().features.dxmt());
    let dxmt_fix =
        |note: String| Fix { by: FixBy::Agent, command: Some("keainie component install dxmt".into()), note };
    let dxmt_size = dxmt_default.map(|p| p.size_bytes >> 20).unwrap_or(0);
    checks.push(match (dxmt_rt, &dxmt) {
        (Some(rt), Some((pin, _))) if Some(pin.id) == dxmt_default.map(|p| p.id) => Check::pass(
            "graphics-dxmt",
            Level::Recommended,
            format!("D3D10/11 可以走 DXMT（运行时 {}，组件 {}）", rt.info().id, pin.id),
        ),
        (Some(_), Some((pin, _))) => Check::fail(
            "graphics-dxmt",
            Level::Recommended,
            format!("装的是 {}：能用，但窗口里有帧延迟的 bug（用 bgfx 的程序慢一半）", pin.id),
            dxmt_fix(format!("装默认的 Keainie 版 DXMT（官方源码加补丁，约 {dxmt_size} MB，核对 sha256），装好后自动改用它")),
        ),
        (Some(rt), None) => Check::fail(
            "graphics-dxmt",
            Level::Recommended,
            format!("运行时 {} 支持 DXMT，但还没装 DXMT 组件", rt.info().id),
            dxmt_fix(format!("从 Keainie 的发布页下载钉死版本的 DXMT（官方源码加补丁，约 {dxmt_size} MB）并核对 sha256")),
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
                        "装 Keainie 从 CrossOver LGPL 源码自建的 Wine（预编译版，连同依赖的 Gcenx 构建共约 {} MB，核对 sha256）",
                        k.map(|p| keainie_wine::pins::download_bytes(p) >> 20).unwrap_or(0)
                    ),
                }
            },
        ),
    });

    checks.push(media_check(home, usable.first().copied()));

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

    checks.push(match &host.gpu {
        Some(g) => Check::pass("gpu", Level::Info, gpu_summary(g)),
        None => Check::pass("gpu", Level::Info, "读不出显卡信息"),
    });

    Report::new(host, checks)
}

/// 以前的版本装的 Gcenx 构建还是 Mac 应用包（`Wine Stable.app`）：系统会把它登记成 exe 的打开程序，
/// 双击 exe 会用它和 `~/.wine` 运行，绕过 Keainie（ADR 0052）。重新运行安装命令会改成普通目录并取消登记，不重新下载。
fn bundle_check(home: &Home) -> Option<Check> {
    let ids = keainie_wine::install::bundled_runtimes(home);
    let first = ids.first()?;
    Some(Check::fail(
        "runtime-bundle",
        Level::Recommended,
        format!("运行时 {} 还是 Mac 应用包：在访达里双击 exe 可能会用它运行，绕过 Keainie 的环境", ids.join("、")),
        Fix {
            by: FixBy::Agent,
            command: Some(format!("keainie runtime install {first}")),
            note: "改成普通目录并在系统里取消它的登记，不重新下载；运行时里有程序在跑时要等它们结束".into(),
        },
    ))
}

/// 显卡名字、核心数和 Metal 支持级别，来自 `system_profiler SPDisplaysDataType -json`。
fn gpu_summary(g: &keainie_core::host::GpuInfo) -> String {
    let cores = g.cores.map(|c| format!("，{c} 核")).unwrap_or_default();
    let metal = g.metal.as_deref().map(|m| format!("，Metal {m}")).unwrap_or_default();
    let generation = g.generation.as_deref().map(|x| format!("，代号 {x}")).unwrap_or_default();
    format!("显卡 {}{cores}{metal}{generation}", g.model)
}

/// 自检结果的文字版（`keainie doctor` 打印的、`keainie diagnose` 放进报告的）。
pub fn human(r: &Report) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let h = &r.host;
    let _ = writeln!(
        s,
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
        let _ = writeln!(s, "  {mark} {:<14} {}", c.id, c.summary);
        if let Some(fix) = &c.fix {
            let who = match fix.by {
                FixBy::User => "需要你本人",
                FixBy::Agent => "可以自动处理",
            };
            match &fix.command {
                Some(cmd) => writeln!(s, "      → {who}：{}。命令：{cmd}", fix.note),
                None => writeln!(s, "      → {who}：{}", fix.note),
            }
            .ok();
        }
    }
    let missing = r.checks.iter().filter(|c| c.level == Level::Required && !c.ok).count();
    if r.available {
        let _ = writeln!(s, "结论：可以使用");
    } else {
        let _ = writeln!(s, "结论：还不能用（{missing} 项必需条件没通过）");
    }
    s
}

pub fn print_human(r: &Report) {
    print!("{}", human(r));
}

/// 环境的 Retina、DPI 和主屏对不上的：开着 Retina、DPI 还是 96 的（以前建的，窗口和字只有一半大）；
/// 主屏是普通显示器却开着 Retina 的（白白多画 4 倍像素）；主屏是 Retina 却关着的（发糊）。
/// 不自动改（游戏的界面会跟着变），只提示。
fn dpi_check(home: &Home) -> Option<Check> {
    let (envs, _) = keainie_core::env::list(home);
    if envs.is_empty() {
        return None;
    }
    Some(Check::pass("display-dpi", Level::Info, dpi_summary(&envs, keainie_core::display::main_display_scale())))
}

fn dpi_summary(envs: &[keainie_core::EnvConfig], scale: Option<f64>) -> String {
    use keainie_core::env::{DEFAULT_DPI, RETINA_DPI};
    let names = |want: &dyn Fn(&keainie_core::EnvConfig) -> bool| {
        envs.iter().filter(|e| want(e)).map(|e| e.name.as_str()).collect::<Vec<_>>().join("、")
    };
    let mut hints = Vec::new();
    if let Some(s) = scale.filter(|s| !keainie_core::display::is_retina(*s)) {
        let waste = names(&|e| e.retina);
        if !waste.is_empty() {
            hints.push(format!(
                "主屏不是 Retina（缩放系数 {s}），环境 {waste} 开着 Retina 模式：Windows 程序按 2 倍分辨率画、再缩小显示，\
                 白白多画 4 倍像素；要改用 keainie env set <名字> --retina off --dpi {DEFAULT_DPI}\
                 （由用户决定：游戏的界面大小会跟着变）"
            ));
        }
    } else {
        let small = names(&|e| e.retina && e.dpi == DEFAULT_DPI);
        if !small.is_empty() {
            hints.push(format!(
                "环境 {small} 开着 Retina、DPI 还是 {DEFAULT_DPI}，窗口和字只有一半大；要改用 keainie env set <名字> --dpi {RETINA_DPI}\
                 （由用户决定：游戏的界面大小会跟着变）"
            ));
        }
        let blurry = if scale.is_some() { names(&|e| !e.retina) } else { String::new() };
        if !blurry.is_empty() {
            hints.push(format!(
                "主屏是 Retina，环境 {blurry} 关着 Retina 模式：画面按一半的分辨率画再放大，会发糊；\
                 要改用 keainie env set <名字> --retina on --dpi {RETINA_DPI}（由用户决定：游戏的界面大小会跟着变）"
            ));
        }
    }
    if hints.is_empty() {
        "环境的 Retina、DPI 设置和主屏匹配".into()
    } else {
        hints.join("；")
    }
}

/// 默认运行时有没有装上；装上了的话，哪些环境还在用别的运行时。没有任何能用的运行时时不报（上面的检查会报）。
fn runtime_current_check(home: &Home, usable: &[&keainie_wine::WineRuntime]) -> Option<Check> {
    let default = keainie_wine::pins::DEFAULT;
    if usable.is_empty() {
        return None;
    }
    if !usable.iter().any(|r| r.info().id == default) {
        return Some(Check::fail(
            "runtime-current",
            Level::Recommended,
            format!("默认运行时已更新到 {default}，还没装"),
            Fix {
                by: FixBy::Agent,
                command: Some("keainie runtime install".into()),
                note: "装好后新建的环境用它；已有环境不会自动换，要换用 keainie env set <名字> --runtime <id>（由用户决定）"
                    .into(),
            },
        ));
    }
    let (envs, _) = keainie_core::env::list(home);
    let default_rt = usable.iter().find(|r| r.info().id == default)?;
    let user = std::env::var("USER").ok();
    // 换了会换用户目录的（上游 Wine 和 CrossOver 系之间，B46）单独说：env set 会拒绝
    let (mut older, mut stuck) = (Vec::new(), Vec::new());
    for e in envs.iter().filter(|e| e.runtime != default) {
        let prefix = home.env_dir(&e.name).map(|d| keainie_core::EnvConfig::prefix_dir(&d));
        let moves = prefix
            .ok()
            .and_then(|p| keainie_wine::profile::would_change(&p, &default_rt.info().features, e, user.as_deref()));
        if moves.is_some() {
            stuck.push(e.name.as_str())
        } else {
            older.push(e.name.as_str())
        }
    }
    let mut msg = format!("默认运行时 {default} 已装好");
    if !older.is_empty() {
        msg += &format!(
            "；环境 {} 还在用别的运行时，要换的话用 keainie env set <名字> --runtime {default}（由用户决定）",
            older.join("、")
        );
    }
    if !stuck.is_empty() {
        msg += &format!(
            "；环境 {} 用的是上游 Wine（Gcenx 构建），换到 {default} 会换用户目录（存档找不到），不能换，要用新运行时就新建环境",
            stuck.join("、")
        );
    }
    Some(Check::pass("runtime-current", Level::Recommended, msg))
}

/// 运行时的 share/wine（新环境里的 Z: 盘，所有环境共用）应该是只读的（ADR 0075 补充）。在用它的环境里运行
/// 任何程序时 Keainie 会自动改成只读，所以一般只有刚装好、还没用过的运行时会不过。
fn runtime_data_check(usable: &[&keainie_wine::WineRuntime]) -> Option<Check> {
    let data = |rt: &keainie_wine::WineRuntime| rt.info().entry.parent()?.parent().map(|r| r.join("share/wine"));
    let all: Vec<_> =
        usable.iter().filter_map(|rt| Some((rt.info().id.clone(), data(rt)?))).filter(|(_, d)| d.is_dir()).collect();
    if all.is_empty() {
        return None;
    }
    let writable: Vec<_> = all.iter().filter(|(_, d)| keainie_wine::data_writable(d)).collect();
    Some(match writable.first() {
        None => Check::pass(
            "runtime-data-readonly",
            Level::Recommended,
            "运行时的 share/wine（新环境里的 Z: 盘）都是只读的",
        ),
        Some((_, d)) => Check::fail(
            "runtime-data-readonly",
            Level::Recommended,
            format!(
                "运行时 {} 的 share/wine 还能写：一个环境里的程序经 Z: 盘能改别的环境要加载的 Gecko、Mono",
                writable.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>().join("、")
            ),
            Fix {
                by: FixBy::Agent,
                command: Some(format!("chmod -R a-w '{}'", d.display())),
                note: "在用它的环境里运行一次程序也会自动改成只读；Wine 不往这里写".into(),
            },
        ),
    })
}

/// 音视频解码：默认运行时要有 winegstreamer，还要装 GStreamer 组件（ADR 0027）。没有能用的运行时时只给信息。
fn media_check(home: &Home, default_rt: Option<&keainie_wine::WineRuntime>) -> Check {
    use keainie_wine::components;
    let Some(rt) = default_rt else {
        return Check::pass("media", Level::Info, "还没有能用的运行时，先装运行时");
    };
    let id = &rt.info().id;
    if !rt.info().features.gstreamer {
        return Check::pass(
            "media",
            Level::Info,
            format!(
                "运行时 {id} 不带 winegstreamer：游戏里的视频（过场动画）放不了；默认运行时 {} 带，\
                 用 keainie runtime install 装上，再用 keainie env set <名字> --runtime 换过去",
                keainie_wine::pins::DEFAULT
            ),
        );
    }
    let pin = components::find("gstreamer");
    match components::installed_gstreamer(home) {
        Some(_) => Check::pass(
            "media",
            Level::Recommended,
            format!("视频和音频解码可以用（运行时 {id}，组件 {}）", pin.map(|p| p.id).unwrap_or_default()),
        ),
        None => Check::fail(
            "media",
            Level::Recommended,
            format!("运行时 {id} 能解码视频，但还没装 GStreamer 组件：游戏的过场动画、视频放不了"),
            Fix {
                by: FixBy::Agent,
                command: Some("keainie component install gstreamer".into()),
                note: format!(
                    "从 GStreamer 官网下载钉死版本的安装包（约 {} MB，核对 sha256），解开到 Keainie 自己的目录（约 180 MB），\
                     不装进系统、不要密码；装的时候建插件索引约 1 分钟。里面有 H.264、AAC、WMV 这类在部分国家和地区\
                     可能受专利限制的解码器，装之前告诉用户（docs/LEGAL.md）",
                    pin.map(|p| p.size_bytes >> 20).unwrap_or(0)
                ),
            },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keainie_core::EnvConfig;

    #[test]
    fn dpi_hints_follow_the_main_display() {
        let new = EnvConfig::new("new", "r").unwrap();
        let mut old = EnvConfig::new("old", "r").unwrap();
        old.dpi = 96;
        let mut plain = EnvConfig::new("plain", "r").unwrap();
        (plain.retina, plain.dpi) = (false, 96);
        let ok = "环境的 Retina、DPI 设置和主屏匹配";
        // 读不到主屏：只看 Retina 和 DPI 自己对不对得上
        assert_eq!(dpi_summary(&[new.clone(), plain.clone()], None), ok);
        let s = dpi_summary(&[new.clone(), old.clone(), plain.clone()], None);
        assert!(s.starts_with("环境 old 开着 Retina") && s.contains("--dpi 192"), "{s}");
        // Retina 主屏：关着 Retina 的会发糊
        let s = dpi_summary(&[new.clone(), plain.clone()], Some(2.0));
        assert!(s.starts_with("主屏是 Retina，环境 plain 关着") && s.contains("--retina on"), "{s}");
        // 普通显示器：开着 Retina 的白白多画像素，DPI 96 的旧环境不再说「只有一半大」
        let s = dpi_summary(&[new, old, plain.clone()], Some(1.0));
        assert!(
            s.starts_with("主屏不是 Retina（缩放系数 1），环境 new、old 开着") && s.contains("--retina off"),
            "{s}"
        );
        assert!(!s.contains("一半大"), "{s}");
        assert_eq!(dpi_summary(&[plain], Some(1.0)), ok);
    }
}
