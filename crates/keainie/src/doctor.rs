//! `keainie doctor`：这台 Mac 能不能用、还差什么、该谁去补。

use keainie_core::{Check, Fix, FixBy, Home, HostInfo, Level, Report, Runtime, RuntimeInfo, RuntimeKind};

/// 最低系统版本。默认运行时 Keainie Wine 和 DXMT（官方版和 Keainie 版）的二进制都要求 macOS 15.0（otool 看 minos），
/// 更旧的系统上 Wine 根本启动不了（ADR 0022）。15 也是苹果现在还在出安全更新的最旧版本。
const MIN_MACOS: u32 = 15;
const RECOMMENDED_FREE_GIB: u64 = 50;

pub fn run(home: &Home) -> Report {
    let mut host = HostInfo::probe(home.root());
    // 显卡只在这里查（约 0.45 秒），--json 的 host.gpu 给测试报告比较不同芯片用（B67）
    host.gpu = keainie_core::host::probe_gpu();
    let (runtimes, problems) = keainie_wine::discover_with(home, host.rosetta, &crate::texts::wine_words());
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
        Check::pass("apple-silicon", Level::Required, tr!("doctor.chip", host.chip))
    } else {
        Check::fail(
            "apple-silicon",
            Level::Required,
            tr!("doctor.chip_missing"),
            Fix { by: FixBy::User, command: None, note: tr!("doctor.chip_fix") },
        )
    });

    if host.translated {
        checks.push(Check::fail(
            "native",
            Level::Recommended,
            tr!("doctor.translated"),
            Fix { by: FixBy::Agent, command: None, note: tr!("doctor.translated_fix") },
        ));
    }

    let major = host.macos_major();
    checks.push(if major >= MIN_MACOS {
        Check::pass("macos", Level::Required, tr!("doctor.macos", host.macos_version, host.macos_build))
    } else {
        Check::fail(
            "macos",
            Level::Required,
            tr!("doctor.macos_old", host.macos_version, MIN_MACOS),
            Fix { by: FixBy::User, command: None, note: tr!("doctor.macos_fix", MIN_MACOS) },
        )
    });

    checks.push(if host.rosetta {
        Check::pass("rosetta", Level::Required, tr!("doctor.rosetta"))
    } else {
        Check::fail(
            "rosetta",
            Level::Required,
            tr!("doctor.rosetta_missing"),
            Fix {
                by: FixBy::User,
                command: Some("softwareupdate --install-rosetta".into()),
                note: tr!("doctor.rosetta_fix"),
            },
        )
    });

    let runtimes: Vec<_> = runtimes.collect();
    let first = runtimes.first().copied();
    let mut usable: Vec<_> = runtimes.iter().copied().filter(|r| !r.needs_rosetta || host.rosetta).collect();
    // 默认运行时排在最前面：报告和下面的检查都以它为准（新环境也默认用它）。没装它时先用 Wine 的（和 keainie_wine::find 一样）
    usable.sort_by_key(|r| (r.id != keainie_wine::pins::DEFAULT, r.kind != RuntimeKind::Wine));
    checks.push(match (usable.first(), first) {
        (Some(i), _) => Check::pass("wine-runtime", Level::Required, tr!("doctor.runtime", i.id, i.version)),
        (None, Some(rt)) => Check::fail(
            "wine-runtime",
            Level::Required,
            tr!("doctor.runtime_needs_rosetta", rt.id),
            Fix {
                by: FixBy::User,
                command: Some("softwareupdate --install-rosetta".into()),
                note: tr!("doctor.runtime_needs_rosetta_fix"),
            },
        ),
        (None, None) => Check::fail(
            "wine-runtime",
            Level::Required,
            if problems.is_empty() {
                tr!("doctor.runtime_none")
            } else {
                tr!("doctor.runtime_unusable", problems.join(&tr!("doctor.separator")))
            },
            Fix {
                by: FixBy::Agent,
                command: Some("keainie runtime install".into()),
                note: tr!(
                    "doctor.runtime_fix",
                    keainie_wine::pins::DEFAULT,
                    keainie_wine::pins::find(keainie_wine::pins::DEFAULT)
                        .map(|p| keainie_wine::pins::download_bytes(p) >> 20)
                        .unwrap_or(0)
                ),
            },
        ),
    });

    let (envs, errors) = keainie_core::env::list_with(home, &crate::texts::env_words());
    checks.push(if errors.is_empty() {
        Check::pass("env-config", Level::Recommended, tr!("doctor.envs", envs.len()))
    } else {
        Check::fail(
            "env-config",
            Level::Recommended,
            tr!("doctor.envs_failed", errors.join(&tr!("doctor.separator"))),
            Fix { by: FixBy::User, command: None, note: tr!("doctor.envs_fix") },
        )
    });
    checks.push(logs_check(home));
    // 下面查的显示设置、补丁、DXMT、音视频组件都是 Wine 的：底座的运行时和它的环境不算（ADR 0320）。只装了底座的不查这几样
    let only_base = !usable.is_empty() && usable.iter().all(|r| r.kind == RuntimeKind::Base);
    usable.retain(|r| r.kind == RuntimeKind::Wine);
    let on_base =
        |e: &keainie_core::EnvConfig| runtimes.iter().any(|r| r.id == e.runtime && r.kind == RuntimeKind::Base);
    let envs: Vec<_> = envs.into_iter().filter(|e| !on_base(e)).collect();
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

    if !only_base {
        checks.extend(wine_parts(home, &usable));
    }

    let gib = 1024 * 1024 * 1024;
    checks.push(match host.free_disk_bytes {
        Some(b) if b / gib >= RECOMMENDED_FREE_GIB => {
            Check::pass("disk", Level::Recommended, tr!("doctor.disk", b / gib))
        }
        Some(b) => Check::fail(
            "disk",
            Level::Recommended,
            tr!("doctor.disk_low", b / gib),
            Fix { by: FixBy::User, command: None, note: tr!("doctor.disk_fix", RECOMMENDED_FREE_GIB) },
        ),
        None => Check::pass("disk", Level::Info, tr!("doctor.disk_unknown")),
    });

    checks.push(Check::pass(
        "cpu-memory",
        Level::Info,
        tr!("doctor.cpu_memory", host.performance_cores, host.efficiency_cores, host.memory_bytes / gib),
    ));

    checks.push(match &host.gpu {
        Some(g) => Check::pass("gpu", Level::Info, gpu_summary(g)),
        None => Check::pass("gpu", Level::Info, tr!("doctor.gpu_unknown")),
    });

    Report::new(host, checks)
}

/// Wine 要另装的两个组件：DXMT（D3D10/11）和 GStreamer（音视频）
fn wine_parts(home: &Home, usable: &[&RuntimeInfo]) -> [Check; 2] {
    // D3D10/11 游戏要靠 DXMT；上游 Wine 的构建只有 wined3d，在 macOS 上只能给到特性级别 9_3。
    let dxmt = keainie_wine::components::installed_dxmt(home);
    let dxmt_default = keainie_wine::components::find("dxmt");
    let dxmt_rt = usable.iter().find(|r| r.features.dxmt());
    let dxmt_fix =
        |note: String| Fix { by: FixBy::Agent, command: Some("keainie component install dxmt".into()), note };
    let dxmt_size = dxmt_default.map(|p| p.size_bytes >> 20).unwrap_or(0);
    let graphics = match (dxmt_rt, &dxmt) {
        (Some(rt), Some((pin, _))) if Some(pin.id) == dxmt_default.map(|p| p.id) => {
            Check::pass("graphics-dxmt", Level::Recommended, tr!("doctor.dxmt", rt.id, pin.id))
        }
        (Some(_), Some((pin, _))) => Check::fail(
            "graphics-dxmt",
            Level::Recommended,
            tr!("doctor.dxmt_old", pin.id),
            dxmt_fix(tr!("doctor.dxmt_old_fix", dxmt_size)),
        ),
        (Some(rt), None) => Check::fail(
            "graphics-dxmt",
            Level::Recommended,
            tr!("doctor.dxmt_missing", rt.id),
            dxmt_fix(tr!("doctor.dxmt_missing_fix", dxmt_size)),
        ),
        (None, _) => Check::fail("graphics-dxmt", Level::Recommended, tr!("doctor.dxmt_none"), {
            let k = keainie_wine::pins::PINS.iter().find(|p| p.deps_from.is_some());
            Fix {
                by: FixBy::Agent,
                command: k.map(|p| format!("keainie runtime install {}", p.id)),
                note: tr!("doctor.dxmt_none_fix", k.map(|p| keainie_wine::pins::download_bytes(p) >> 20).unwrap_or(0)),
            }
        }),
    };

    [graphics, media_check(home, usable.first().copied())]
}

/// 以前的版本装的 Gcenx 构建还是 Mac 应用包（`Wine Stable.app`）：系统会把它登记成 exe 的打开程序，
/// 双击 exe 会用它和 `~/.wine` 运行，绕过 Keainie（ADR 0052）。重新运行安装命令会改成普通目录并取消登记，不重新下载。
fn bundle_check(home: &Home) -> Option<Check> {
    let ids = keainie_wine::install::bundled_runtimes(home);
    let first = ids.first()?;
    Some(Check::fail(
        "runtime-bundle",
        Level::Recommended,
        tr!("doctor.bundle", ids.join(&tr!("doctor.list_separator"))),
        Fix {
            by: FixBy::Agent,
            command: Some(format!("keainie runtime install {first}")),
            note: tr!("doctor.bundle_fix"),
        },
    ))
}

/// 显卡名字、核心数和 Metal 支持级别，来自 `system_profiler SPDisplaysDataType -json`。
fn gpu_summary(g: &keainie_core::host::GpuInfo) -> String {
    let cores = g.cores.map(|c| tr!("doctor.gpu_cores", c)).unwrap_or_default();
    let metal = g.metal.as_deref().map(|m| tr!("doctor.gpu_metal", m)).unwrap_or_default();
    let generation = g.generation.as_deref().map(|x| tr!("doctor.gpu_generation", x)).unwrap_or_default();
    tr!("doctor.gpu", g.model, cores, metal, generation)
}

/// 自检结果的文字版（`keainie doctor` 打印的、`keainie diagnose` 放进报告的）。
pub fn human(r: &Report) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let h = &r.host;
    let heading = tr!(
        "doctor.heading",
        h.chip,
        h.performance_cores,
        h.efficiency_cores,
        h.memory_bytes / (1024 * 1024 * 1024),
        h.macos_version
    );
    let _ = writeln!(s, "{heading}");
    for c in &r.checks {
        let mark = match (c.ok, c.level) {
            (true, _) => "✓",
            (false, Level::Required) => "✗",
            (false, _) => "!",
        };
        let _ = writeln!(s, "  {mark} {:<14} {}", c.id, c.summary);
        if let Some(fix) = &c.fix {
            let who = match fix.by {
                FixBy::User => tr!("doctor.by_user"),
                FixBy::Agent => tr!("doctor.by_agent"),
            };
            let line = match &fix.command {
                Some(cmd) => tr!("doctor.fix_command", who, fix.note, cmd),
                None => tr!("doctor.fix", who, fix.note),
            };
            let _ = writeln!(s, "      → {line}");
        }
    }
    let missing = r.checks.iter().filter(|c| c.level == Level::Required && !c.ok).count();
    if r.available {
        let _ = writeln!(s, "{}", tr!("doctor.usable"));
    } else {
        let _ = writeln!(s, "{}", tr!("doctor.not_usable", missing));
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
        Check::pass("logs-writable", Level::Required, tr!("doctor.logs"))
    } else {
        Check::fail(
            "logs-writable",
            Level::Required,
            tr!("doctor.logs_failed", logs.display()),
            Fix { by: FixBy::User, command: None, note: tr!("doctor.logs_fix") },
        )
    }
}

/// 环境的 Retina、DPI 和主屏对不上的：开着 Retina、DPI 还是 96 的（以前建的，窗口和字只有一半大）；
/// 主屏是普通显示器却开着 Retina 的（白白多画 4 倍像素）；主屏是 Retina 却关着的（发糊）。
/// 不自动改（游戏的界面会跟着变），只提示。
fn dpi_summary(envs: &[keainie_core::EnvConfig], scale: Option<f64>) -> String {
    use keainie_core::env::{DEFAULT_DPI, RETINA_DPI};
    let names = |want: &dyn Fn(&keainie_core::EnvConfig) -> bool| {
        envs.iter().filter(|e| want(e)).map(|e| e.name.as_str()).collect::<Vec<_>>().join(&tr!("doctor.list_separator"))
    };
    let mut hints = Vec::new();
    if let Some(s) = scale.filter(|s| !keainie_core::display::is_retina(*s)) {
        let waste = names(&|e| e.retina);
        if !waste.is_empty() {
            hints.push(tr!("doctor.dpi_waste", s, waste, DEFAULT_DPI));
        }
    } else {
        let small = names(&|e| e.retina && e.dpi == DEFAULT_DPI);
        if !small.is_empty() {
            hints.push(tr!("doctor.dpi_small", small, DEFAULT_DPI, RETINA_DPI));
        }
        let blurry = if scale.is_some() { names(&|e| !e.retina) } else { String::new() };
        if !blurry.is_empty() {
            hints.push(tr!("doctor.dpi_blurry", blurry, RETINA_DPI));
        }
    }
    if hints.is_empty() {
        tr!("doctor.dpi_ok")
    } else {
        hints.join(&tr!("doctor.separator"))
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
            tr!("doctor.runtime_not_current", default),
            Fix {
                by: FixBy::Agent,
                command: Some("keainie runtime install".into()),
                note: tr!("doctor.runtime_not_current_fix"),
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
    let names = tr!("doctor.list_separator");
    let mut parts = vec![tr!("doctor.runtime_current", default)];
    if !older.is_empty() {
        parts.push(tr!("doctor.runtime_older", older.join(&names), default));
    }
    if !stuck.is_empty() {
        parts.push(tr!("doctor.runtime_stuck", stuck.join(&names), default));
    }
    Some(Check::pass("runtime-current", Level::Recommended, parts.join(&tr!("doctor.separator"))))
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
        None => Check::pass("runtime-data-readonly", Level::Recommended, tr!("doctor.data_readonly")),
        Some((_, d)) => Check::fail(
            "runtime-data-readonly",
            Level::Recommended,
            tr!(
                "doctor.data_writable",
                writable.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(&tr!("doctor.list_separator"))
            ),
            Fix {
                by: FixBy::Agent,
                command: Some(format!("chmod -R a-w '{}'", d.display())),
                note: tr!("doctor.data_fix"),
            },
        ),
    })
}

/// 音视频解码：默认运行时要有 winegstreamer，还要装 GStreamer 组件（ADR 0027）。没有能用的运行时时只给信息。
fn media_check(home: &Home, default_rt: Option<&RuntimeInfo>) -> Check {
    use keainie_wine::components;
    let Some(rt) = default_rt else {
        return Check::pass("media", Level::Info, tr!("doctor.media_no_runtime"));
    };
    let id = &rt.id;
    if !rt.features.gstreamer {
        return Check::pass("media", Level::Info, tr!("doctor.media_no_gstreamer", id, keainie_wine::pins::DEFAULT));
    }
    let pin = components::find("gstreamer");
    match components::installed_gstreamer(home) {
        Some(_) => {
            Check::pass("media", Level::Recommended, tr!("doctor.media", id, pin.map(|p| p.id).unwrap_or_default()))
        }
        None => Check::fail(
            "media",
            Level::Recommended,
            tr!("doctor.media_missing", id),
            Fix {
                by: FixBy::Agent,
                command: Some("keainie component install gstreamer".into()),
                note: tr!("doctor.media_fix", pin.map(|p| p.size_bytes >> 20).unwrap_or(0)),
            },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use keainie_core::{EnvConfig, Features};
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

    /// 装了底座：它的环境不用管 Wine 的显示设置、补丁；只有底座时不催着装 Wine 的组件。默认的还是 Wine
    #[test]
    fn a_base_runtime_is_not_asked_for_wine_parts() {
        let dir = root("base");
        let home = &dir.0;
        let own = RuntimeInfo { kind: RuntimeKind::Base, features: Features::default(), ..runtime(home, "a-own") };
        let mut cfg = EnvConfig::new("game", &own.id).unwrap();
        (cfg.retina, cfg.dpi) = (true, keainie_core::env::DEFAULT_DPI);
        cfg.save(&home.env_dir("game").unwrap()).unwrap();
        let r = inspect(home, std::slice::from_ref(&own));
        assert!(r.available && check(&r, "wine-runtime", true).summary.contains("a-own"));
        for id in ["display-dpi", "runtime-current", "runtime-data-readonly", "graphics-dxmt", "media"] {
            assert!(r.checks.iter().all(|c| c.id != id), "{id}");
        }
        let r = inspect(home, &[own.clone(), runtime(home, "wine")]);
        assert!(check(&r, "wine-runtime", true).summary.contains("wine"));
        let r = inspect(home, &[own, runtime(home, DEFAULT)]);
        assert!(check(&r, "wine-runtime", true).summary.contains(DEFAULT));
        assert!(!check(&r, "runtime-current", true).summary.contains("game"));
        check(&r, "graphics-dxmt", false);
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
