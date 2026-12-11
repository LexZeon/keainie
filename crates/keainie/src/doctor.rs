//! `keainie doctor`：这台 Mac 能不能用、还差什么、该谁去补。

use keainie_core::{Check, Fix, FixBy, Home, HostInfo, Level, Report, Runtime, RuntimeInfo};

/// 最低系统版本。默认运行时 Keainie Wine 和 DXMT（官方版和 Keainie 版）的二进制都要求 macOS 15.0（otool 看 minos），
/// 更旧的系统上 Wine 根本启动不了（ADR 0022）。15 也是苹果现在还在出安全更新的最旧版本。
const MIN_MACOS: u32 = 15;
const RECOMMENDED_FREE_GIB: u64 = 50;

pub fn run(home: &Home) -> Report {
    let mut host = HostInfo::probe(home.root());
    // 显卡只在这里查（约 0.45 秒），--json 的 host.gpu 给测试报告比较不同芯片用（B67）
    host.gpu = keainie_core::host::probe_gpu();
    let (runtimes, problems) = keainie_wine::discover(home, host.rosetta);
    report(home, host, runtimes.iter().map(|r| r.info()), &problems, keainie_core::display::main_display_scale)
}

fn report<'a>(
    home: &Home,
    host: HostInfo,
    runtimes: impl Iterator<Item = &'a RuntimeInfo>,
    problems: &[String],
    scale: impl FnOnce() -> Option<f64>,
) -> Report {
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

    let mut runtimes = runtimes.peekable();
    let first = runtimes.peek().copied();
    let mut usable: Vec<_> = runtimes.filter(|r| !r.needs_rosetta || host.rosetta).collect();
    // 默认运行时排在最前面：报告和下面的检查都以它为准（新环境也默认用它）。
    usable.sort_by_key(|r| r.id != keainie_wine::pins::DEFAULT);
    checks.push(match (usable.first(), first) {
        (Some(i), _) => Check::pass("wine-runtime", Level::Required, format!("Wine 运行时 {}：{}", i.id, i.version)),
        (None, Some(rt)) => Check::fail(
            "wine-runtime",
            Level::Required,
            format!("找到 Wine 运行时 {}，但它要 Rosetta 2 才能运行", rt.id),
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

    let (envs, errors) = keainie_core::env::list(home);
    checks.push(if errors.is_empty() {
        Check::pass("env-config", Level::Recommended, format!("读到 {} 个环境配置", envs.len()))
    } else {
        Check::fail(
            "env-config",
            Level::Recommended,
            format!("环境配置读取失败：{}", errors.join("；")),
            Fix {
                by: FixBy::User, command: None, note: "请检查提示中的配置文件，先备份再修复".into()
            },
        )
    });
    checks.push(logs_check(home));
    if !envs.is_empty() {
        checks.push(Check::pass("display-dpi", Level::Info, dpi_summary(&envs, scale())));
    }
    if let Some(c) = runtime_current_check(home, &usable, &envs) {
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
    let dxmt_rt = usable.iter().find(|r| r.features.dxmt());
    let dxmt_fix =
        |note: String| Fix { by: FixBy::Agent, command: Some("keainie component install dxmt".into()), note };
    let dxmt_size = dxmt_default.map(|p| p.size_bytes >> 20).unwrap_or(0);
    checks.push(match (dxmt_rt, &dxmt) {
        (Some(rt), Some((pin, _))) if Some(pin.id) == dxmt_default.map(|p| p.id) => Check::pass(
            "graphics-dxmt",
            Level::Recommended,
            format!("D3D10/11 可以走 DXMT（运行时 {}，组件 {}）", rt.id, pin.id),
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
            format!("运行时 {} 支持 DXMT，但还没装 DXMT 组件", rt.id),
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

/// 自检不创建目录或试写文件。首次使用时检查最近的已有父目录。
fn logs_check(home: &Home) -> Check {
    use std::ffi::{c_char, c_int, CString};
    use std::os::unix::ffi::OsStrExt;
    extern "C" {
        fn access(path: *const c_char, mode: c_int) -> c_int;
    }
    const WRITE_AND_SEARCH: c_int = 2 | 1;
    let logs = home.logs();
    let writable = keainie_core::paths::check_managed_path(home.root(), &logs).is_ok()
        && logs.ancestors().find_map(|dir| match std::fs::metadata(dir) {
            Ok(m) => {
                Some(
                    m.is_dir()
                        && CString::new(dir.as_os_str().as_bytes()).is_ok_and(|path| {
                            // path 在调用期间有效；access 只查询当前用户的权限，不修改目录。
                            unsafe { access(path.as_ptr(), WRITE_AND_SEARCH) == 0 }
                        }),
                )
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => Some(false),
        }) == Some(true);
    if writable {
        Check::pass("logs-writable", Level::Required, "当前用户可写入并访问日志目录或其上级目录")
    } else {
        Check::fail(
            "logs-writable",
            Level::Required,
            format!("无法在 {} 写入日志", logs.display()),
            Fix { by: FixBy::User, command: None, note: "请检查日志目录的位置和写入权限".into() },
        )
    }
}

/// 环境的 Retina、DPI 和主屏对不上的：开着 Retina、DPI 还是 96 的（以前建的，窗口和字只有一半大）；
/// 主屏是普通显示器却开着 Retina 的（白白多画 4 倍像素）；主屏是 Retina 却关着的（发糊）。
/// 不自动改（游戏的界面会跟着变），只提示。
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
fn runtime_current_check(home: &Home, usable: &[&RuntimeInfo], envs: &[keainie_core::EnvConfig]) -> Option<Check> {
    let default = keainie_wine::pins::DEFAULT;
    if usable.is_empty() {
        return None;
    }
    if !usable.iter().any(|r| r.id == default) {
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
    let default_rt = usable.iter().find(|r| r.id == default)?;
    let user = std::env::var("USER").ok();
    // 换了会换用户目录的（上游 Wine 和 CrossOver 系之间，B46）单独说：env set 会拒绝
    let (mut older, mut stuck) = (Vec::new(), Vec::new());
    for e in envs.iter().filter(|e| e.runtime != default) {
        let prefix = home.env_dir(&e.name).map(|d| keainie_core::EnvConfig::prefix_dir(&d));
        let moves =
            prefix.ok().and_then(|p| keainie_wine::profile::would_change(&p, &default_rt.features, e, user.as_deref()));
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
fn runtime_data_check(usable: &[&RuntimeInfo]) -> Option<Check> {
    let data = |rt: &RuntimeInfo| rt.entry.parent()?.parent().map(|r| r.join("share/wine"));
    let all: Vec<_> =
        usable.iter().filter_map(|rt| Some((rt.id.clone(), data(rt)?))).filter(|(_, d)| d.is_dir()).collect();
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
fn media_check(home: &Home, default_rt: Option<&RuntimeInfo>) -> Check {
    use keainie_wine::components;
    let Some(rt) = default_rt else {
        return Check::pass("media", Level::Info, "还没有能用的运行时，先装运行时");
    };
    let id = &rt.id;
    if !rt.features.gstreamer {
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
    use keainie_core::{EnvConfig, Features, RuntimeKind};
    use keainie_wine::{components, pins::DEFAULT};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    struct Root(Home);

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.root());
        }
    }

    fn root(tag: &str) -> Root {
        let dir = std::env::temp_dir().join(format!("keainie-doctor-{tag}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Root(Home::at(dir))
    }

    fn host() -> HostInfo {
        HostInfo {
            apple_silicon: true,
            translated: false,
            chip: "test".into(),
            performance_cores: 4,
            efficiency_cores: 2,
            logical_cpus: 6,
            memory_bytes: 16 << 30,
            macos_version: "15.0".into(),
            macos_build: "test".into(),
            rosetta: true,
            free_disk_bytes: Some(50 << 30),
            gpu: Some(keainie_core::host::GpuInfo { model: "test".into(), ..Default::default() }),
        }
    }

    fn runtime(home: &Home, id: &str) -> RuntimeInfo {
        RuntimeInfo {
            id: id.into(),
            kind: RuntimeKind::Wine,
            version: "test".into(),
            entry: home.runtimes().join(id).join("bin/wine"),
            archs: vec!["x86_64".into()],
            needs_rosetta: true,
            source: "test".into(),
            features: Features { dxmt_hooks: true, dllpath_prepend: true, gstreamer: true, ..Default::default() },
        }
    }

    fn inspect(home: &Home, runtimes: &[RuntimeInfo]) -> Report {
        report(home, host(), runtimes.iter(), &[], || Some(2.0))
    }

    fn check<'a>(r: &'a Report, id: &str, ok: bool) -> &'a Check {
        let c = r.checks.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("缺少 {id}"));
        assert_eq!(c.ok, ok, "{c:?}");
        assert_eq!(c.fix.is_none(), ok, "{c:?}");
        c
    }

    #[test]
    fn empty_root_needs_runtime_only() {
        let dir = root("empty");
        let r = inspect(&dir.0, &[]);
        assert!(!r.available);
        let fix = check(&r, "wine-runtime", false).fix.as_ref().unwrap();
        assert_eq!(fix.by, FixBy::Agent);
        assert_eq!(fix.command.as_deref(), Some("keainie runtime install"));
        assert_eq!(check(&r, "media", true).level, Level::Info);
        assert!(!r.checks.iter().any(|c| c.id == "runtime-current"));
        check(&r, "logs-writable", true);
        assert!(!dir.0.logs().exists());
    }

    #[test]
    fn host_limits_and_missing_probes() {
        let dir = root("host");
        let rt = runtime(&dir.0, DEFAULT);
        let good = inspect(&dir.0, std::slice::from_ref(&rt));
        assert!(good.available);
        for id in ["apple-silicon", "macos", "rosetta", "wine-runtime", "disk", "cpu-memory", "gpu"] {
            check(&good, id, true);
        }
        assert!(!good.checks.iter().any(|c| c.id == "native"));
        assert!(check(&good, "gpu", true).summary.contains("test"));

        let mut h = host();
        h.apple_silicon = false;
        h.translated = true;
        h.macos_version = "14.9".into();
        h.rosetta = false;
        h.free_disk_bytes = Some((50 << 30) - 1);
        h.gpu = None;
        h.memory_bytes = 0;
        let bad = report(&dir.0, h.clone(), std::iter::once(&rt), &[], || None);
        assert!(!bad.available);
        for id in ["apple-silicon", "macos", "rosetta", "wine-runtime", "native", "disk"] {
            check(&bad, id, false);
        }
        assert_eq!(check(&bad, "wine-runtime", false).fix.as_ref().unwrap().by, FixBy::User);
        assert!(check(&bad, "gpu", true).summary.contains("读不出"));
        assert!(check(&bad, "cpu-memory", true).summary.contains("内存 0 GB"));
        h.free_disk_bytes = None;
        let unknown = report(&dir.0, h, std::iter::empty(), &[], || None);
        assert_eq!(check(&unknown, "disk", true).level, Level::Info);
    }

    #[test]
    fn old_runtime_is_usable_but_not_current() {
        let dir = root("old");
        let home = &dir.0;
        let old = runtime(home, "keainie-wine-cx26.3.0-k2");
        EnvConfig::new("game", &old.id).unwrap().save(&home.env_dir("game").unwrap()).unwrap();
        let r = inspect(home, std::slice::from_ref(&old));
        assert!(r.available);
        check(&r, "wine-runtime", true);
        assert_eq!(check(&r, "runtime-current", false).level, Level::Recommended);
        let r = inspect(home, &[old, runtime(home, DEFAULT)]);
        assert!(check(&r, "wine-runtime", true).summary.contains(DEFAULT));
        assert!(check(&r, "runtime-current", true).summary.contains("game"));
    }

    #[test]
    fn malformed_config_does_not_hide_valid_env() {
        let dir = root("env");
        let home = &dir.0;
        EnvConfig::new("game", DEFAULT).unwrap().save(&home.env_dir("game").unwrap()).unwrap();
        let rt = [runtime(home, DEFAULT)];
        check(&inspect(home, &rt), "env-config", true);
        let broken = home.env_dir("broken").unwrap();
        fs::create_dir(&broken).unwrap();
        fs::write(broken.join(keainie_core::env::CONFIG_FILE), "{").unwrap();
        let r = inspect(home, &rt);
        assert!(r.available);
        assert!(check(&r, "env-config", false).summary.contains("broken"));
        assert!(check(&r, "display-dpi", true).summary.contains("匹配"));
    }

    #[test]
    fn logs_must_be_a_writable_directory() {
        let dir = root("logs");
        let home = &dir.0;
        let rt = [runtime(home, DEFAULT)];
        let logs = home.logs();
        fs::create_dir(&logs).unwrap();
        check(&inspect(home, &rt), "logs-writable", true);
        for mode in [0o555, 0o003] {
            fs::set_permissions(&logs, fs::Permissions::from_mode(mode)).unwrap();
            // 普通用户与 root 的实际权限可能不同；在合成目录验证内核的结果。
            let probe = logs.join("fixture");
            let can_write = fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
            let r = inspect(home, &rt);
            assert_eq!(r.available, can_write);
            assert_eq!(check(&r, "logs-writable", can_write).level, Level::Required);
            fs::set_permissions(&logs, fs::Permissions::from_mode(0o700)).unwrap();
            if can_write {
                fs::remove_file(probe).unwrap();
            }
        }
        fs::remove_dir(&logs).unwrap();
        fs::write(&logs, "test").unwrap();
        check(&inspect(home, &rt), "logs-writable", false);
    }

    #[test]
    fn shared_data_and_legacy_bundle() {
        let dir = root("data");
        let home = &dir.0;
        let rt = [runtime(home, DEFAULT)];
        let base = home.runtimes().join(DEFAULT);
        let data = base.join("share/wine");
        fs::create_dir_all(&data).unwrap();
        let manifest = base.join(keainie_core::runtime::MANIFEST_FILE);
        let write = |entry: &str| {
            let m = serde_json::json!({
                "id": DEFAULT, "kind": "wine", "version": "test", "source": "test", "sha256": "", "entry": entry
            });
            fs::write(&manifest, m.to_string()).unwrap();
        };
        write("Wine.app/Contents/Resources/wine/bin/wine");
        let r = inspect(home, &rt);
        check(&r, "runtime-bundle", false);
        check(&r, "runtime-data-readonly", false);
        write("bin/wine");
        fs::set_permissions(data, fs::Permissions::from_mode(0o555)).unwrap();
        let r = inspect(home, &rt);
        assert!(!r.checks.iter().any(|c| c.id == "runtime-bundle"));
        check(&r, "runtime-data-readonly", true);
    }

    #[test]
    fn components_need_markers_alongside_manifests() {
        let dir = root("components");
        let home = &dir.0;
        let rt = [runtime(home, DEFAULT)];
        for (name, id, marker) in
            [("dxmt", "graphics-dxmt", "x86_64-windows"), ("gstreamer", "media", keainie_wine::gstreamer::MARKER)]
        {
            let pin = components::find(name).unwrap();
            let base = home.components().join(pin.id);
            fs::create_dir_all(&base).unwrap();
            let m = serde_json::json!({
                "id": pin.id, "version": pin.version, "source": pin.url, "sha256": pin.sha256
            });
            fs::write(base.join(components::MANIFEST_FILE), m.to_string()).unwrap();
            let r = inspect(home, &rt);
            assert_eq!(check(&r, id, false).fix.as_ref().unwrap().by, FixBy::Agent);
            if name == "dxmt" {
                fs::create_dir(base.join(marker)).unwrap();
                fs::write(base.join(marker).join("d3d11.dll"), b"fixture").unwrap();
            } else {
                fs::create_dir_all(base.join("lib")).unwrap();
                fs::write(base.join(marker), b"fixture").unwrap();
                fs::write(base.join(keainie_wine::gstreamer::REGISTRY), b"fixture").unwrap();
            }
            assert_eq!(check(&inspect(home, &rt), id, true).level, Level::Recommended);
        }
    }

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
