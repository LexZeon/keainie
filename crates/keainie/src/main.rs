//! Keainie（可爱捏）命令行。
//!
//! 每个子命令都可以重复运行；给 agent 用的子命令都有 `--json`。

#[macro_use]
mod texts;
mod archive;
mod choice;
mod diagnose;
mod disc;
mod doctor;
mod launcher;
mod mcp;
mod open;
mod post_install;
mod recovery;
use recovery::Advice;
mod shortcuts;
mod steam;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use anyhow::{bail, Context, Result};
use keainie_core::runtime::{Staying, StillOpen};
use keainie_core::{env, EnvConfig, GraphicsBackend, Home, LaunchRequest, Runtime, RuntimeKind};

/// `keainie help` 打的用法：按次序拼起来的几段（ADR 0213 第十三轮：一段一个键，译文可以各段换行不同）
fn help() -> String {
    [
        tr!("cli.help.title"),
        tr!("cli.help.usage"),
        tr!("cli.help.doctor"),
        tr!("cli.help.diagnose"),
        tr!("cli.help.runtime.list"),
        tr!("cli.help.runtime.available"),
        tr!("cli.help.runtime.install"),
        tr!("cli.help.runtime.addons"),
        tr!("cli.help.runtime.use"),
        tr!("cli.help.runtime.remove"),
        tr!("cli.help.component.available"),
        tr!("cli.help.component.install"),
        tr!("cli.help.cache.clean"),
        tr!("cli.help.env.list"),
        tr!("cli.help.env.create"),
        tr!("cli.help.env.set"),
        tr!("cli.help.env.avx"),
        tr!("cli.help.env.dpi"),
        tr!("cli.help.env.retina"),
        tr!("cli.help.env.shell"),
        tr!("cli.help.env.modifiers"),
        tr!("cli.help.env.gamepad"),
        tr!("cli.help.env.linger"),
        tr!("cli.help.env.runtime"),
        tr!("cli.help.env.share"),
        tr!("cli.help.env.unshare"),
        tr!("cli.help.env.stop"),
        tr!("cli.help.env.delete"),
        tr!("cli.help.run"),
        tr!("cli.help.inspect"),
        tr!("cli.help.open"),
        tr!("cli.help.open.formats"),
        tr!("cli.help.open.preview"),
        tr!("cli.help.open.launcher"),
        tr!("cli.help.open.with"),
        tr!("cli.help.open.json"),
        tr!("cli.help.launcher.create"),
        tr!("cli.help.launcher.list"),
        tr!("cli.help.launcher.update"),
        tr!("cli.help.launcher.delete"),
        tr!("cli.help.steam.sync"),
        tr!("cli.help.mcp"),
        tr!("cli.help.graphics"),
        tr!("cli.help.paths"),
    ]
    .concat()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match real_main(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{}", tr!("cli.cmd.error", crate::texts::error_text(&e)));
            recovery::report(&e, &Parsed::new(&args));
            ExitCode::FAILURE
        }
    }
}

/// 命令行参数：第一个 `--` 以前是 keainie 自己的（`--json`、`--events` 放在哪儿都行），以后的原样交给程序，
/// 连 `--json`、`--` 也是（只有 `run` 用，ADR 0078）。
struct Parsed<'a> {
    json: bool,
    /// `run`、`open` 启动程序时另外输出一行机器可读的事件（ADR 0079）。
    events: bool,
    pos: Vec<&'a str>,
    rest: Option<Vec<&'a str>>,
}

impl<'a> Parsed<'a> {
    fn new(args: &'a [String]) -> Self {
        let (own, rest) = match args.iter().position(|a| a == "--") {
            Some(i) => (&args[..i], Some(args[i + 1..].iter().map(String::as_str).collect())),
            None => (args, None),
        };
        Parsed {
            json: own.iter().any(|a| a == "--json"),
            events: own.iter().any(|a| a == "--events"),
            pos: own.iter().map(String::as_str).filter(|a| *a != "--json" && *a != "--events").collect(),
            rest,
        }
    }
}

/// 一行机器可读的事件（ADR 0079）：`{"event":"<kind>", …}`，单独一行写到标准输出。
/// Keainie.app 和 MCP 认这一行，不去匹配给人看的中文提示。
fn event_line(kind: &str, fields: serde_json::Value) -> String {
    let mut v = fields;
    v["event"] = kind.into();
    v.to_string()
}

fn diagnose_options(rest: &[&str]) -> Result<(Option<std::path::PathBuf>, bool)> {
    let opts = Options::parse(rest, &["--out"], &["--explain"])?;
    Ok((opts.value("--out").map(std::path::PathBuf::from), opts.has("--explain")))
}

fn real_main(args: &[String]) -> Result<ExitCode> {
    let Parsed { json, events, pos, rest: passthrough } = Parsed::new(args);
    if passthrough.is_some() && pos.first() != Some(&"run") {
        bail!(tr!("cli.cmd.passthrough_run_only"));
    }
    if events && !matches!(pos.first(), Some(&"run" | &"open")) {
        bail!(tr!("cli.cmd.events_run_open_only"));
    }
    let passthrough = passthrough.unwrap_or_default();
    let home = Home::resolve()?;

    match pos.as_slice() {
        [] | ["help"] | ["-h"] | ["--help"] => {
            print!("{}", help());
            Ok(ExitCode::SUCCESS)
        }
        ["--version"] | ["version"] => {
            println!("keainie {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        ["doctor"] => {
            let report = doctor::run(&home);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                doctor::print_human(&report);
            }
            // 不可用时退出码为 1，方便脚本判断；JSON 里的 available 是同一个结论。
            Ok(if report.available { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        ["diagnose", rest @ ..] => {
            let (out, explain) = diagnose_options(rest)?;
            let (path, logs) = diagnose::run(&home, out, explain)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "path": path, "logs": logs }))?);
            } else {
                println!("{}", tr!("cli.cmd.diagnose_written", path.display()));
                println!("{}", tr!("cli.cmd.diagnose_contents", logs.len()));
                println!("{}", tr!("cli.cmd.diagnose_review"));
                println!("{}", tr!("cli.cmd.diagnose_attach", path.display()));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["runtime", "list"] => {
            let host = keainie_core::HostInfo::probe(home.root());
            let words = texts::wine_words();
            let (rts, mut problems) = keainie_wine::discover_with(&home, host.rosetta, &words);
            // ADR 0395：后台补附件的进程可能早已结束。只列仍未齐的，不把正在下载说成失败。
            // 重试命令只能用与安装目录相符、能原样作为单个参数的编号。
            let mut incomplete = Vec::new();
            for info in rts.iter().map(|r| r.info()) {
                let id = info.id.as_str();
                if info.kind != RuntimeKind::Base
                    || !id.starts_with(|c: char| c.is_ascii_alphanumeric())
                    || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                    || !info.entry.starts_with(home.runtimes().join(id))
                {
                    continue;
                }
                match keainie_wine::addons::missing(&home, id, None, &words) {
                    Ok(parts) if !parts.is_empty() => incomplete.push(id),
                    Ok(_) => {}
                    Err(e) => problems.push(texts::error_text(&e)),
                }
            }
            // 没装、可以下来试的：Keainie 自己写的最新那一版。文件夹在（哪怕是坏的）就不提，免得盖掉
            let available: Vec<_> = keainie_wine::pins::newest_base()
                .filter(|pin| !home.runtimes().join(pin.id).exists())
                .map(|pin| serde_json::json!({ "id": pin.id, "kind": "base", "size_bytes": pin.size_bytes }))
                .into_iter()
                .collect();
            if json {
                let infos: Vec<_> = rts.iter().map(|r| r.info()).collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "runtimes": infos, "problems": problems, "available": available,
                                             "incomplete_addons": incomplete })
                    )?
                );
            } else {
                if rts.is_empty() {
                    println!("{}", tr!("cli.cmd.runtime_empty"));
                }
                for r in &rts {
                    let i = r.info();
                    let rosetta = if i.needs_rosetta { tr!("cli.cmd.runtime_needs_rosetta") } else { String::new() };
                    let f = i.features;
                    let shell = tr!("cli.cmd.runtime_shell");
                    let mut feats = Vec::new();
                    if f.msync {
                        feats.push("msync");
                    }
                    if f.dxmt() {
                        feats.push("DXMT");
                    }
                    if f.shell_taskbar {
                        feats.push(shell.as_str());
                    }
                    let feats = if feats.is_empty() {
                        String::new()
                    } else {
                        tr!("cli.cmd.runtime_features", feats.join(&tr!("cli.cmd.list_separator")))
                    };
                    println!(
                        "{}  {}  [{}{}]{feats}  {}",
                        i.id,
                        i.version,
                        i.archs.join("+"),
                        rosetta,
                        i.entry.display()
                    );
                    if incomplete.contains(&i.id.as_str()) {
                        let fix = format!("keainie runtime addons {}", i.id);
                        println!("  {}  {fix}", tr!("recovery.addons"));
                    }
                }
                for p in &problems {
                    println!("{}", tr!("cli.cmd.list_problem", p));
                }
                if !problems.is_empty() {
                    eprintln!("{}", Advice::List.message());
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ["runtime", "available"] => {
            let rows: Vec<_> = keainie_wine::pins::PINS
                .iter()
                .map(|p| {
                    serde_json::json!({
                        "id": p.id, "version": p.version, "url": p.url, "sha256": p.sha256,
                        "size_bytes": p.size_bytes, "default": p.id == keainie_wine::pins::DEFAULT,
                        "installed": home.runtimes().join(p.id).join(keainie_core::runtime::MANIFEST_FILE).exists(),
                        "note": p.note,
                    })
                })
                .collect();
            if json {
                println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "available": rows }))?);
            } else {
                for p in keainie_wine::pins::PINS {
                    let default = if p.id == keainie_wine::pins::DEFAULT {
                        tr!("cli.cmd.runtime_default")
                    } else {
                        String::new()
                    };
                    println!(
                        "{}",
                        tr!(
                            "cli.cmd.available",
                            p.id,
                            default,
                            tr!("cli.size.mb", p.size_bytes >> 20),
                            texts::pin_note(p)
                        )
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ["runtime", "install", rest @ ..] if rest.len() <= 1 => {
            let id = rest.first().copied().unwrap_or(keainie_wine::pins::DEFAULT);
            let pin = keainie_wine::pins::find(id)
                .with_context(|| Advice::Component.reason(tr!("cli.cmd.runtime_unknown", id)))?;
            let present = home.runtimes().join(pin.id).join(keainie_core::runtime::MANIFEST_FILE).exists();
            if !json && !present {
                println!("{}", tr!("cli.cmd.install_download", pin.id, pin.url, pin.size_bytes >> 20));
            }
            let outcome = keainie_wine::install::install_with(&home, pin, json, &waits(json), &texts::wine_words())?;
            report_install(pin.id, &outcome, json);
            addons_later(&home, pin.id);
            Ok(ExitCode::SUCCESS)
        }
        ["runtime", "addons", id, rest @ ..] => {
            Options::parse(rest, &[], &[])?;
            let w = texts::wine_words();
            if !json {
                for addon in keainie_wine::addons::missing(&home, id, None, &w)? {
                    println!("{}", tr!("cli.cmd.addon_download", id, addon.name, addon.pin.size_bytes >> 20));
                }
            }
            let added = keainie_wine::addons::add(&home, id, None, json, &waits(json), &w)?;
            if json {
                println!("{}", serde_json::json!({ "id": id, "added": added }));
            } else {
                println!("{}", tr!("cli.cmd.addons_complete", id));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["runtime", "use", rest @ ..] => {
            match rest {
                [] => {}
                ["default"] => choice::choose(&home, None)?,
                [id] => {
                    choice::choose(&home, Some(id))?;
                    let runtime = pick_runtime(&home, Some(id))?;
                    if !json && runtime.info().kind == RuntimeKind::Base {
                        println!("{}", tr!("cli.cmd.runtime_preparing"));
                    }
                    // 没备成也选上了，只是头一回打开慢
                    if let Err(error) = runtime.prepare() {
                        eprintln!("{}", tr!("cli.cmd.runtime_not_prepared", format!("{error:#}")));
                    }
                }
                [_, more, ..] => bail!(tr!("cli.cmd.unknown_command", more)),
            }
            let default = keainie_wine::pins::DEFAULT;
            let chosen = choice::read_choice(&home)?;
            if json {
                println!("{}", serde_json::json!({ "runtime": chosen, "default": default }));
            } else {
                println!("{}", tr!("cli.cmd.runtime_in_use", chosen.as_deref().unwrap_or(default)));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["runtime", "remove", id, rest @ ..] => {
            let opts = Options::parse(rest, &[], &["--force"])?;
            let dir = keainie_wine::install::remove_with(&home, id, opts.has("--force"), &texts::wine_words())?;
            if json {
                println!("{}", serde_json::json!({ "id": id, "state": "trashed", "dir": dir }));
            } else {
                println!("{}", tr!("cli.cmd.runtime_trashed", id));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["component", "available"] => {
            use keainie_wine::components;
            let rows: Vec<_> = components::COMPONENTS
                .iter()
                .map(|p| {
                    serde_json::json!({
                        "id": p.id, "version": p.version, "url": p.url, "sha256": p.sha256,
                        "size_bytes": p.size_bytes, "installed": components::installed(&home, p).is_some(),
                        "note": p.note,
                    })
                })
                .collect();
            if json {
                println!("{}", serde_json::to_string_pretty(&serde_json::json!({ "available": rows }))?);
            } else {
                for p in components::COMPONENTS {
                    let mark = if components::installed(&home, p).is_some() {
                        tr!("cli.cmd.component_installed")
                    } else {
                        String::new()
                    };
                    println!(
                        "{}",
                        tr!(
                            "cli.cmd.available",
                            p.id,
                            mark,
                            tr!("cli.size.mb", p.size_bytes >> 20),
                            texts::pin_note(p)
                        )
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ["component", "install", id] => {
            let pin = keainie_wine::components::find(id)
                .with_context(|| Advice::Component.reason(tr!("cli.cmd.component_unknown", id)))?;
            if !json && keainie_wine::components::installed(&home, pin).is_none() {
                println!("{}", tr!("cli.cmd.install_download", pin.id, pin.url, pin.size_bytes >> 20));
            }
            let outcome = keainie_wine::components::install_with(&home, pin, json, &waits(json), &texts::wine_words())?;
            report_install(pin.id, &outcome, json);
            Ok(ExitCode::SUCCESS)
        }
        ["env", "set", name, rest @ ..] => {
            let EnvArgs { mut changes, force, .. } = EnvArgs::parse(rest, false)?;
            if changes.is_empty() {
                bail!(tr!("cli.cmd.env_set_requires_option"));
            }
            let dir = home.env_dir(name)?;
            let _lock = lock_env(&home, name)?;
            let mut cfg = load_environment(&dir)?;
            // 运行时必须已经装好、在这台机器上能用；不能用就报错，不改配置。
            let runtime = match changes.runtime {
                Some(id) => {
                    let rt = switch_runtime(&home, &cfg, id, force)?;
                    check_username(&rt, &cfg)?;
                    check_profile(&rt, &cfg, &EnvConfig::prefix_dir(&dir))?;
                    Some(rt.info().id.clone())
                }
                None => None,
            };
            changes.runtime = runtime.as_deref();
            let want = changes;
            // 换了运行时的上面已经看过它在不在；没换的，运行时没装也照旧能改设置
            if let Ok(rt) = pick_runtime(&home, Some(runtime.as_deref().unwrap_or(&cfg.runtime))) {
                check_settings(&rt, &cfg, &want)?;
            }
            // 换运行时或 AVX 设置前等旧的 wineserver 退出：程序结束后它还会留几秒。
            // - 换运行时：这时启动的程序会连到旧的服务端（实测同一个 Wine 慢约 3%；版本不同时直接报协议不匹配）。
            // - 换 AVX：IsProcessorFeaturePresent 和异常时保存哪些寄存器（XState）由会话里第一个进程填写，
            //   旧会话没结束时新程序的 cpuid 和它们对不上（实测 cpuid 说有 AVX，IsProcessorFeaturePresent 说没有）。
            // - 换 DPI、Retina：每个进程启动时读一次，旧会话里的程序（比如桌面进程 explorer）还按旧的画。
            // - 换外壳：任务栏是会话的桌面进程，旧会话里还是原来的样子。
            // - 换手柄模式：winebus 在会话开始时读一次。
            // 还有程序在运行就不改。
            let new_session = want.runtime.is_some_and(|r| r != cfg.runtime)
                || want.avx.is_some_and(|a| a != cfg.advertise_avx)
                || want.retina.is_some_and(|r| r != cfg.retina)
                || want.dpi.is_some_and(|d| d != cfg.dpi)
                || want.shell.is_some_and(|s| s != cfg.shell)
                || want.gamepad_raw.is_some_and(|g| g != cfg.gamepad_raw)
                || want.option_alt.is_some_and(|b| b != cfg.option_alt)
                || want.command_ctrl.is_some_and(|b| b != cfg.command_ctrl);
            if new_session {
                if let Ok(old) = pick_runtime(&home, Some(&cfg.runtime)) {
                    old.wait_idle(&home, &cfg, std::time::Duration::from_secs(15))
                        .with_context(|| tr!("cli.cmd.env_busy", name))?;
                }
            }
            let changed = apply_env_set(&mut cfg, &want);
            if cfg.shell && (changed.contains(&"shell") || changed.contains(&"runtime")) {
                check_shell(&pick_runtime(&home, Some(&cfg.runtime))?, &cfg)?;
            }
            if !changed.is_empty() {
                cfg.save_with(&dir, &crate::texts::env_words())?;
            }
            if changed.contains(&"runtime") {
                // 没告诉成也不要紧：从 Keainie 里开一回，它自己会改过来
                let _ = pick_runtime(&home, Some(&cfg.runtime)).and_then(|rt| rt.adopt(&home, &cfg));
            }
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "name": name,
                        "changed": changed,
                        "runtime": cfg.runtime,
                        "graphics": cfg.graphics.id(),
                        "advertise_avx": cfg.advertise_avx,
                        "retina": cfg.retina,
                        "dpi": cfg.dpi,
                        "shell": cfg.shell,
                        "option_alt": cfg.option_alt,
                        "command_ctrl": cfg.command_ctrl,
                        "gamepad": if cfg.gamepad_raw { "raw" } else { "xinput" },
                        "linger": cfg.linger,
                    })
                );
            } else {
                let what = if changed.is_empty() { tr!("cli.cmd.env_unchanged") } else { tr!("cli.cmd.env_updated") };
                let avx = if cfg.advertise_avx { tr!("cli.cmd.avx_reported") } else { tr!("cli.cmd.avx_not_reported") };
                let retina = if cfg.retina { tr!("cli.cmd.retina_on") } else { tr!("cli.cmd.retina_off") };
                let shell = if cfg.shell { tr!("cli.cmd.env_shell_on") } else { String::new() };
                println!(
                    "{}",
                    tr!(
                        "cli.cmd.env_set_summary",
                        name,
                        what,
                        cfg.runtime,
                        cfg.graphics.id(),
                        avx,
                        retina,
                        cfg.dpi,
                        shell
                    )
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        ["env", "share", name, folder, rest @ ..] => {
            let drive = Options::optional_positional(rest)?;
            let user =
                std::env::var_os("HOME").filter(|v| !v.is_empty()).with_context(|| tr!("cli.cmd.home_unknown"))?;
            let change = keainie_core::share::share_with(
                &home,
                std::path::Path::new(&user),
                name,
                std::path::Path::new(folder),
                drive,
                &crate::texts::share_words(),
            )?;
            if json {
                println!("{}", serde_json::to_string(&change)?);
            } else {
                println!("{}", tr!("cli.cmd.env_shared", name, change.drive, folder));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["env", "unshare", name, rest @ ..] => {
            let drive = Options::optional_positional(rest)?.with_context(|| tr!("cli.cmd.env_unshare_drive"))?;
            let change = keainie_core::share::unshare_with(&home, name, drive, &crate::texts::share_words())?;
            if json {
                println!("{}", serde_json::to_string(&change)?);
            } else if change.state == "absent" {
                println!("{}", tr!("cli.cmd.env_share_absent", name, change.drive));
            } else {
                println!("{}", tr!("cli.cmd.env_unshared", name, change.drive));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["env", "stop", name, rest @ ..] => {
            Options::parse(rest, &[], &[])?;
            let state = match env_stop(&home, name) {
                Ok(state) => state,
                Err(error) => {
                    let open = error.downcast::<StillOpen>()?;
                    if json {
                        let reason = match open.why {
                            Staying::Refused => "refused",
                            Staying::Silent => "silent",
                            Staying::Open => "open",
                        };
                        println!(
                            "{}",
                            serde_json::json!({
                                "name": name, "state": "still-open", "reason": reason, "programs": open.programs
                            })
                        );
                    } else {
                        let who = program_names(&open);
                        let why = match open.why {
                            Staying::Refused => tr!("cli.stop.refused", who),
                            Staying::Silent => tr!("cli.stop.silent", who),
                            Staying::Open => tr!("cli.stop.open", who),
                        };
                        eprintln!("{why}");
                    }
                    return Ok(ExitCode::from(STILL_OPEN));
                }
            };
            if json {
                println!("{}", serde_json::json!({"name": name, "state": state}));
            } else if state == "absent" {
                println!("{}", tr!("cli.stop.absent", name));
            } else {
                println!("{}", tr!("cli.stop.stopped", name));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["env", "delete", name, rest @ ..] => {
            let opts = Options::parse(rest, &[], &["--force", "--launchers"])?;
            let state = match env_delete(&home, name, opts.has("--force")) {
                // App 认这个退出码：问用户要不要强行结束（ADR 0320）。用户在程序里点了「取消」的也说得出这条路：有的程序怎么问都不走
                Err(e) if e.is::<StillOpen>() => {
                    eprintln!("{}", tr!("cli.cmd.error", still_open(&e)));
                    println!("{}", tr!("cli.action.delete.force_hint"));
                    return Ok(ExitCode::from(STILL_OPEN));
                }
                done => done?,
            };
            // 环境没了，它的图标点了也开不了：--launchers 一起收走（ADR 0320）
            let mut launchers = Vec::new();
            if opts.has("--launchers") {
                let folder = launcher::dir()?;
                for l in launcher::list(&folder).into_iter().filter(|l| l.env == *name) {
                    launcher::delete(&folder, &l.name)?;
                    launchers.push(l.name);
                }
            }
            if json {
                println!("{}", serde_json::json!({ "name": name, "state": state, "launchers": launchers }));
            } else if state == "absent" {
                println!("{}", tr!("cli.cmd.env_delete_absent", name));
            } else {
                println!("{}", tr!("cli.cmd.env_trashed", name));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["cache", "clean"] => {
            let done = keainie_wine::download::clean_cache_with(&home, &texts::wine_words())?;
            if json {
                let rows = serde_json::json!({
                    "removed": done.removed, "freed_bytes": done.freed, "in_use": done.in_use,
                });
                println!("{rows}");
                return Ok(ExitCode::SUCCESS);
            }
            if !done.removed.is_empty() {
                println!("{}", tr!("cli.cmd.cache_removed", done.removed.len(), done.freed >> 20));
            } else if done.in_use.is_empty() {
                println!("{}", tr!("cli.cmd.cache_empty"));
            }
            if !done.in_use.is_empty() {
                println!("{}", tr!("cli.cmd.cache_in_use", done.in_use.join(" ")));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["env", "list"] => {
            let (envs, problems) = env::list_with(&home, &crate::texts::env_words());
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({ "envs": envs, "problems": problems }))?
                );
            } else {
                if envs.is_empty() && problems.is_empty() {
                    println!("{}", tr!("cli.cmd.env_empty"));
                }
                for e in &envs {
                    let avx = if e.advertise_avx { String::new() } else { tr!("cli.cmd.env_list_no_avx") };
                    let retina = if e.retina { tr!("cli.cmd.retina_on") } else { tr!("cli.cmd.retina_off") };
                    let avx = if e.shell { tr!("cli.cmd.env_list_shell", avx) } else { avx };
                    println!("{}", tr!("cli.cmd.env_list_row", e.name, e.runtime, e.graphics.id(), retina, e.dpi, avx));
                }
                for p in &problems {
                    println!("{}", tr!("cli.cmd.list_problem", p));
                }
                if !problems.is_empty() {
                    eprintln!("{}", Advice::List.message());
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ["env", "create", name, rest @ ..] => {
            env_create(&home, name, rest)?;
            Ok(ExitCode::SUCCESS)
        }
        // 启动器脚本用：参数、从哪个文件夹开始可能是安装包写的，只用环境已有的盘，参数原样交给程序。文件夹没了、不在盘上的
        // 从程序自己的文件夹开始
        ["run", "--from-icon", rest @ ..] => {
            let (folder, rest) = match rest {
                ["--in", folder, rest @ ..] => (Some(*folder), rest),
                _ => (None, rest),
            };
            let [name, program, rest @ ..] = rest else { bail!(tr!("cli.cmd.unknown_command", "--from-icon")) };
            let args = rest.iter().chain(&passthrough).map(|arg| arg.to_string()).collect();
            let prefix = EnvConfig::prefix_dir(&home.env_dir(name)?);
            let folder = folder.and_then(|folder| keainie_core::winpath::to_mac(&prefix, folder));
            let cwd = folder.filter(|folder| folder.is_dir());
            run_program(
                &home,
                name,
                LaunchRequest { program: program.to_string(), args, cwd, ..Default::default() },
                events,
            )?;
            Ok(ExitCode::SUCCESS)
        }
        ["run", name, program, rest @ ..] => {
            let program = absolute_program(std::env::current_dir().ok().as_deref(), program);
            let args = rest.iter().chain(&passthrough).map(|arg| arg.to_string()).collect();
            run_program(&home, name, LaunchRequest { program, args, typed: true, ..Default::default() }, events)?;
            Ok(ExitCode::SUCCESS)
        }
        ["launcher", "create", env, program, rest @ ..] => {
            let name = Options::parse(rest, &["--name"], &[])?.value("--name");
            let keainie = std::env::current_exe()?.canonicalize()?;
            let program = absolute_program(std::env::current_dir().ok().as_deref(), program);
            // 写的是 Mac 路径：那个文件夹是用户现在给的，点图标的时候不再配
            let mac = std::path::Path::new(&program);
            if let Some(folder) = mac.parent().filter(|_| mac.is_file()) {
                let prefix = EnvConfig::prefix_dir(&home.env_dir(env)?);
                if keainie_core::winpath::to_windows(&prefix, folder).is_none() {
                    let mac_home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
                    let whole = keainie_core::share::software_folder(&home, &mac_home, folder);
                    keainie_core::winpath::map_folder(&prefix, &whole)?;
                }
            }
            let l =
                launcher::create(&home, &launcher::dir()?, &launcher::Target::program(env, &program), name, &keainie)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&l)?);
            } else {
                let icon = if l.icon { String::new() } else { tr!("cli.cmd.launcher_default_icon") };
                println!("{}", tr!("cli.cmd.launcher_created", l.app.display(), icon, l.name));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["steam", "sync", env, rest @ ..] => {
            let dry_run = Options::parse(rest, &[], &["--dry-run"])?.has("--dry-run");
            let keainie = std::env::current_exe()?.canonicalize()?;
            let r = steam::sync(&home, env, &launcher::dir()?, &keainie, dry_run, false)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&r)?);
            } else {
                steam::print(&r, false);
            }
            Ok(ExitCode::SUCCESS)
        }
        ["launcher", "option-held"] => {
            // 启动器脚本用：Option 键按着就退出码 0（ADR 0077）
            Ok(if keainie_core::keyboard::option_held() { ExitCode::SUCCESS } else { ExitCode::from(1) })
        }
        ["launcher", "update"] => {
            let folder = launcher::dir()?;
            let me = std::env::current_exe()?.canonicalize()?;
            let names = launcher::update(&home, &folder, &me)?;
            if json {
                println!("{}", serde_json::json!({ "updated": names }));
            } else if names.is_empty() {
                println!("{}", tr!("cli.cmd.launcher_update_empty"));
            } else {
                println!(
                    "{}",
                    tr!("cli.cmd.launcher_updated", names.len(), names.join(&tr!("cli.cmd.list_separator")))
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        ["launcher", "list"] => {
            let all = launcher::try_list(&launcher::dir()?)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&all)?);
            } else if all.is_empty() {
                println!("{}", tr!("cli.cmd.launcher_empty"));
            } else {
                for l in all {
                    println!("{}", tr!("cli.cmd.launcher_row", l.name, l.env, l.program));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ["launcher", "delete", name] => {
            let to = launcher::delete(&launcher::dir()?, name)?;
            if json {
                println!("{}", serde_json::json!({ "name": name, "state": "trashed", "trash": to }));
            } else {
                println!("{}", tr!("cli.cmd.launcher_trashed", name, to.display()));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["inspect", path] => {
            let i = keainie_core::pe::inspect(std::path::Path::new(path))?;
            if json {
                println!("{}", serde_json::to_string_pretty(&i)?);
            } else {
                println!("{}", tr!("cli.cmd.inspect_summary", i.path.display(), open::describe(&i)));
                let format = i.pe().and_then(|p| p.installer);
                if i.uninstaller {
                    let format = format.map(|f| tr!("cli.cmd.inspect_format", f)).unwrap_or_default();
                    println!("{}", tr!("cli.cmd.inspect_uninstaller", format));
                } else if let Some(kind) = format {
                    println!("{}", tr!("cli.cmd.inspect_installer", kind));
                } else if i.named_like_installer {
                    println!("{}", tr!("cli.cmd.inspect_likely_installer"));
                }
                if !i.anti_cheat.is_empty() {
                    println!(
                        "{}",
                        tr!("cli.cmd.inspect_anti_cheat", i.anti_cheat.join(&tr!("cli.cmd.list_separator")))
                    );
                }
                if let Some(pe) = i.pe() {
                    println!("{}", tr!("cli.cmd.inspect_imports", pe.imports.join(" ")));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        ["open", path, rest @ ..] => {
            let opts = Options::parse(
                rest,
                &["--env", "--expect-sha256", "--with"],
                &["--dry-run", "--no-launch", "--yes", "--create-launcher"],
            )?;
            // open <文件> --with <程序>：用这个程序打开这个文件（B61b，ADR 0107）；环境、图形后端都按程序定
            let (path, document) = match opts.value("--with") {
                Some(program) => (program, Some(*path)),
                None => (*path, None),
            };
            let create_launcher = opts.has("--create-launcher");
            let (dry_run, no_launch, yes) = (opts.has("--dry-run"), opts.has("--no-launch"), opts.has("--yes"));
            let env_name = opts.value("--env");
            let expect = opts.value("--expect-sha256").map(str::to_ascii_lowercase);
            if expect.as_ref().is_some_and(|v| !keainie_core::sha256::is_hex(v)) {
                bail!(tr!("cli.cmd.open_invalid_sha256"));
            }
            let is_reg = open::kind_of(std::path::Path::new(path)).ok() == Some(open::Kind::Reg);
            if (yes || expect.is_some()) && !is_reg {
                bail!(tr!("cli.cmd.open_registry_only"));
            }
            if json && !dry_run && !no_launch && !(is_reg && yes) {
                bail!(tr!("cli.cmd.open_json_mode"));
            }
            // 现在的运行时都是 x64 的。没有 Rosetta 时说清楚要用户做什么，别去下载运行时、建环境，再报一个看不懂的错
            if !keainie_core::host::rosetta_installed() {
                bail!(Advice::Rosetta.reason(tr!("open.no_rosetta")));
            }
            let mut plan = open::plan(&home, std::path::Path::new(path), !dry_run, env_name)?;
            if let Some(doc) = document {
                let user =
                    std::env::var_os("HOME").filter(|v| !v.is_empty()).with_context(|| tr!("cli.cmd.home_unknown"))?;
                plan = plan.with_document(&home, std::path::Path::new(&user), std::path::Path::new(doc))?;
            }
            if !json {
                open::print_plan(&plan);
            }
            if is_reg {
                if !dry_run && !no_launch {
                    import_reg(&home, &plan, yes, expect.as_deref(), json)?;
                } else if json {
                    println!("{}", serde_json::to_string_pretty(&plan)?);
                }
                return Ok(ExitCode::SUCCESS);
            }
            // 只是预览、或者只准备环境时，这次挂上的光盘映像再推出：Keainie.app 先预览再弹确认框，
            // 用户点取消的话不留一个盘；真正运行时会再挂上（顾问审查 b607a42）
            let preview_disc =
                plan.disc.as_ref().filter(|d| d.newly_mounted && (dry_run || no_launch)).map(|d| d.mount.clone());
            let eject_preview = || {
                if let Some(m) = &preview_disc {
                    match disc::eject(m) {
                        Ok(()) if !json => println!("{}", tr!("cli.cmd.open_preview_ejected")),
                        Ok(()) => {}
                        Err(e) => {
                            eprintln!("{}", tr!("cli.warning", crate::texts::error_text(&e)));
                            // ADR 0057、0395：计划仍然可用。只提醒本人在用完后推出，不能强退。
                            if dry_run && json && events {
                                eprintln!("{}", event_line("disc_eject_failed", serde_json::json!({})));
                            } else {
                                eprintln!("{}", tr!("recovery.eject"));
                            }
                        }
                    }
                }
            };
            if !dry_run {
                open::prepare(&home, &mut plan, json).inspect_err(|_| eject_preview())?;
            }
            eject_preview();
            if json {
                println!("{}", serde_json::to_string_pretty(&plan)?);
            } else if !dry_run && !no_launch {
                let install = |command: open::Launch| {
                    let open::Launch { program, args, cwd, share } = command;
                    run_program(
                        &home,
                        &plan.env,
                        LaunchRequest { program, args, cwd, share, ..Default::default() },
                        events,
                    )
                };
                // Wine 的环境先不照快捷方式建：还没拿够真安装包证明不变坏（ADR 0320）
                let base = on_base(&home, &plan.env).then_some(|| uninstall_strings(&home, &plan.env));
                let made = post_install::launch(&home, &plan, create_launcher, events, install, base)?;
                warm(&home, &plan.env, &made);
            } else if no_launch {
                let with = plan.document.as_ref().map(|d| format!("'{}' --with ", d.display())).unwrap_or_default();
                println!("{}", tr!("cli.cmd.open_prepared", plan.env, with, plan.program.display()));
            }
            Ok(ExitCode::SUCCESS)
        }
        ["mcp"] => {
            mcp::serve(&home)?;
            Ok(ExitCode::SUCCESS)
        }
        _ => bail!(tr!("cli.cmd.unknown_command", pos.join(" "))),
    }
}

/// 别的 Keainie 正在下、正在装，要等它的时候说一声。`quiet` 时不说（给 --json 用）
pub(crate) fn waits(quiet: bool) -> impl Fn() {
    move || {
        if !quiet {
            println!("{}", tr!("cli.cmd.addon_waits"));
        }
    }
}

fn report_install(id: &str, outcome: &keainie_wine::install::Outcome, json: bool) {
    let (state, dir) = match outcome {
        keainie_wine::install::Outcome::AlreadyInstalled(d) => ("already-installed", d),
        keainie_wine::install::Outcome::Installed(d) => ("installed", d),
    };
    if json {
        println!("{}", serde_json::json!({ "id": id, "state": state, "dir": dir }));
    } else if state == "installed" {
        println!("{}", tr!("cli.action.install.done", dir.display()));
    } else {
        println!("{}", tr!("cli.action.install.present", id));
    }
}

/// 子命令自己的选项。取值前先读完整个参数表，漏项或重复值不能悄悄变成有效配置。
struct Options<'a>(std::collections::BTreeMap<&'a str, Option<&'a str>>);

impl<'a> Options<'a> {
    fn parse(words: &[&'a str], valued: &[&str], flags: &[&str]) -> Result<Self> {
        let mut options = std::collections::BTreeMap::new();
        let mut words = words.iter().copied();
        while let Some(key) = words.next() {
            if flags.contains(&key) {
                options.insert(key, None);
            } else if valued.contains(&key) {
                let value = words
                    .next()
                    .filter(|v| !valued.contains(v) && !flags.contains(v))
                    .with_context(|| tr!("cli.action.option.missing_value", key))?;
                if options.insert(key, Some(value)).is_some() {
                    bail!(tr!("cli.action.option.duplicate", key));
                }
            } else {
                bail!(tr!("cli.action.option.unknown", key));
            }
        }
        Ok(Self(options))
    }

    /// share/unshare 的盘符是位置参数。多余的词和未知开关沿用子命令的选项检查。
    fn optional_positional(words: &[&'a str]) -> Result<Option<&'a str>> {
        let (value, rest) = match words.split_first() {
            Some((&word, rest)) if !word.starts_with("--") => (Some(word), rest),
            _ => (None, words),
        };
        Self::parse(rest, &[], &[])?;
        Ok(value)
    }

    fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
    fn value(&self, key: &str) -> Option<&'a str> {
        self.0.get(key).copied().flatten()
    }
    fn on_off(&self, key: &str) -> Result<Option<bool>> {
        match self.value(key) {
            Some("on") => Ok(Some(true)),
            Some("off") => Ok(Some(false)),
            Some(v) => bail!(tr!("cli.action.option.boolean", key, v)),
            None => Ok(None),
        }
    }
}

/// 开着 Windows 外壳的环境，运行时要带补丁 0004：没有它的话 explorer 不会在 Mac 桌面上显示任务栏，
/// 设置等于没生效（Wine 原来的做法要建虚拟桌面，会把显示器合成一个、让程序以为分辨率真的变了，不用，ADR 0037）。
fn check_shell(rt: &keainie_wine::WineRuntime, cfg: &EnvConfig) -> Result<()> {
    let info = rt.info();
    if cfg.shell && !info.features.shell_taskbar {
        bail!(tr!("cli.action.runtime.shell", info.id));
    }
    Ok(())
}

/// 环境用底座时，`changes` 里有没有它不认的设置（ADR 0320）：那些都是写进 Wine 的登记项、换 Wine 的 dll 用的，存下来也不会生效。
/// 设成新环境本来的样子的不算
fn check_settings(rt: &keainie_wine::WineRuntime, cfg: &EnvConfig, changes: &EnvChanges) -> Result<()> {
    if rt.info().kind != RuntimeKind::Base {
        return Ok(());
    }
    let changes = EnvChanges { runtime: None, linger: None, ..*changes };
    let ignored = apply_env_set(&mut EnvConfig::new(&cfg.name, &rt.info().id)?, &changes);
    if !ignored.is_empty() {
        bail!(tr!("cli.action.runtime.base_settings", rt.info().id, ignored.join(&tr!("cli.cmd.list_separator"))));
    }
    Ok(())
}

/// 要换成的运行时。换到 Wine 版本更低的要 `--force`：新旧两个都要真跑一次 `wine --version` 比版本（ADR 0155），
/// 只看说明文件比不了，会放行。
fn switch_runtime(home: &Home, cfg: &EnvConfig, id: &str, force: bool) -> Result<keainie_wine::WineRuntime> {
    let rt = pick_runtime_with(home, Some(id), true)?;
    if id != cfg.runtime {
        let old = pick_runtime_with(home, Some(&cfg.runtime), true).ok();
        // 原来的运行时没装的，看 C 盘是谁建的
        let made = old.as_ref().map(|o| o.info().kind).or_else(|| {
            let dir = home.env_dir(&cfg.name).ok()?;
            keainie_wine::base::made_by(&EnvConfig::prefix_dir(&dir))
        });
        if made.is_some_and(|kind| kind != rt.info().kind) {
            bail!(tr!("cli.action.runtime.other_kind", cfg.name, cfg.runtime, id));
        }
        if let Some(note) = check_downgrade(cfg, old.as_ref().map(|o| o.info()), rt.info(), force)? {
            eprintln!("{}", tr!("cli.warning", note));
        }
    }
    Ok(rt)
}

/// 换到 Wine 版本更低的运行时要 `--force`（B56，ADR 0063）。wineboot 发现 wine.inf 和上次不一样（不分新旧）就用这份
/// wine.inf 把环境更新一遍：Wine 自带的占位 DLL 整个换成旧的，新版才有的 DLL 留下旧版加载不了的占位文件，
/// 新版写进注册表的设置旧版不一定认。同一个 Wine 版本的不同构建（k1～k5、Gcenx 的 11.0）之间换不拦。
/// 原来的运行时没装、或者版本看不懂时比不了，放行。返回 `--force` 时要打印的提醒。
fn check_downgrade(
    cfg: &EnvConfig,
    old: Option<&keainie_core::RuntimeInfo>,
    new: &keainie_core::RuntimeInfo,
    force: bool,
) -> Result<Option<String>> {
    let Some(old) = old else { return Ok(None) };
    let (Some(from), Some(to)) = (keainie_wine::wine_version(&old.version), keainie_wine::wine_version(&new.version))
    else {
        return Ok(None);
    };
    if !keainie_wine::version_lower(&to, &from) {
        return Ok(None);
    }
    let what = tr!("cli.action.runtime.downgrade", cfg.name, old.id, old.version.trim(), new.id, new.version.trim());
    if !force {
        bail!(tr!("cli.action.runtime.downgrade_blocked", what));
    }
    Ok(Some(what))
}

/// 环境的 Windows 用户名不是 crossover 时，运行时要能按环境设用户名（补丁 0005）。否则换过去以后
/// 用户目录变成 `C:\users\crossover`，原来的存档、设置都找不到（ADR 0039）。
fn check_username(rt: &keainie_wine::WineRuntime, cfg: &EnvConfig) -> Result<()> {
    let info = rt.info();
    if let Some(user) = cfg.username.as_deref().filter(|_| !info.features.user_name) {
        bail!(tr!("cli.action.runtime.username_changed", cfg.name, user, info.id));
    }
    Ok(())
}

/// 换运行时不能换用户目录：CrossOver 系是 crossover，上游 Wine 是 Mac 的用户名，名字一变 Wine 就另建一个
/// 用户目录，原来的存档、设置都找不到（B46，ADR 0041）。
fn check_profile(rt: &keainie_wine::WineRuntime, cfg: &EnvConfig, prefix: &std::path::Path) -> Result<()> {
    let user = std::env::var("USER").ok();
    if let Some((now, then)) = keainie_wine::profile::would_change(prefix, &rt.info().features, cfg, user.as_deref()) {
        bail!(tr!("cli.action.runtime.profile_changed", cfg.name, now, rt.info().id, then));
    }
    Ok(())
}

/// `env set` 要改的项；`None` 是不改。
#[derive(Default, Clone, Copy)]
struct EnvChanges<'a> {
    graphics: Option<GraphicsBackend>,
    runtime: Option<&'a str>,
    avx: Option<bool>,
    retina: Option<bool>,
    dpi: Option<u32>,
    shell: Option<bool>,
    gamepad_raw: Option<bool>,
    option_alt: Option<bool>,
    command_ctrl: Option<bool>,
    linger: Option<u32>,
}

impl EnvChanges<'_> {
    fn is_empty(&self) -> bool {
        self.graphics.is_none()
            && self.runtime.is_none()
            && self.avx.is_none()
            && self.retina.is_none()
            && self.dpi.is_none()
            && self.shell.is_none()
            && self.gamepad_raw.is_none()
            && self.option_alt.is_none()
            && self.command_ctrl.is_none()
            && self.linger.is_none()
    }
}

/// 按 `env set` 的参数改环境配置，返回改了哪些项（"graphics"、"runtime"、"advertise_avx"、"retina"、"dpi"、"shell"）；
/// 值没变的不算。Retina、DPI、外壳只改配置，下次启动程序前运行时再写进环境。
fn apply_env_set(cfg: &mut EnvConfig, want: &EnvChanges) -> Vec<&'static str> {
    let mut changed = Vec::new();
    if let Some(g) = want.graphics.filter(|g| *g != cfg.graphics) {
        cfg.graphics = g;
        changed.push("graphics");
    }
    if let Some(r) = want.runtime.filter(|r| *r != cfg.runtime) {
        cfg.runtime = r.to_string();
        changed.push("runtime");
    }
    if let Some(a) = want.avx.filter(|a| *a != cfg.advertise_avx) {
        cfg.advertise_avx = a;
        changed.push("advertise_avx");
    }
    if let Some(r) = want.retina.filter(|r| *r != cfg.retina) {
        cfg.retina = r;
        changed.push("retina");
    }
    if let Some(d) = want.dpi.filter(|d| *d != cfg.dpi) {
        cfg.dpi = d;
        changed.push("dpi");
    }
    if let Some(s) = want.shell.filter(|s| *s != cfg.shell) {
        cfg.shell = s;
        changed.push("shell");
    }
    if let Some(g) = want.gamepad_raw.filter(|g| *g != cfg.gamepad_raw) {
        cfg.gamepad_raw = g;
        changed.push("gamepad");
    }
    if let Some(value) = want.option_alt.filter(|v| *v != cfg.option_alt) {
        cfg.option_alt = value;
        changed.push("option_alt");
    }
    if let Some(value) = want.command_ctrl.filter(|v| *v != cfg.command_ctrl) {
        cfg.command_ctrl = value;
        changed.push("command_ctrl");
    }
    if let Some(secs) = want.linger.filter(|s| *s != cfg.linger) {
        cfg.linger = secs;
        changed.push("linger");
    }
    changed
}

struct EnvArgs<'a> {
    changes: EnvChanges<'a>,
    force: bool,
    username: Option<String>,
}

impl<'a> EnvArgs<'a> {
    fn parse(words: &[&'a str], create: bool) -> Result<Self> {
        let mut valued = vec!["--graphics", "--runtime", "--avx", "--retina", "--dpi", "--shell"];
        let flags: &[&str] = if create {
            valued.push("--username");
            &[]
        } else {
            valued.extend(["--gamepad", "--option-alt", "--command-ctrl", "--linger"]);
            &["--force"]
        };
        let opts = Options::parse(words, &valued, flags)?;
        let changes = EnvChanges {
            graphics: opts
                .value("--graphics")
                .map(|g| GraphicsBackend::parse(g).with_context(|| tr!("cli.action.option.graphics", g)))
                .transpose()?,
            runtime: opts.value("--runtime"),
            avx: opts.on_off("--avx")?,
            retina: opts.on_off("--retina")?,
            dpi: opts.value("--dpi").map(|s| env::parse_dpi_with(s, &crate::texts::env_words())).transpose()?,
            shell: opts.on_off("--shell")?,
            option_alt: opts.on_off("--option-alt")?,
            command_ctrl: opts.on_off("--command-ctrl")?,
            linger: opts
                .value("--linger")
                .map(|s| env::parse_linger_with(s, &crate::texts::env_words()))
                .transpose()?,
            gamepad_raw: match opts.value("--gamepad") {
                Some("xinput") => Some(false),
                Some("raw") => Some(true),
                Some(v) => bail!(tr!("cli.action.option.gamepad", v)),
                None => None,
            },
        };
        Ok(Self {
            changes,
            force: opts.has("--force"),
            username: opts
                .value("--username")
                .map(|s| env::parse_username_with(s, &crate::texts::env_words()))
                .transpose()?,
        })
    }
}

/// ADR 0395：读不出配置时照原样说清楚原因，不能一概说没有这个环境。
fn load_environment(dir: &Path) -> Result<EnvConfig> {
    EnvConfig::load_with(dir, &texts::env_words()).map_err(|e| Advice::Environment.described(e))
}

/// 要用的运行时（没指定时优先用默认运行时，没装默认的就用第一个能用的）。只查它一个，不跑 `wine --version`：
/// 每次启动程序都要经过这里，以前把装着的运行时都查一遍、各跑一次，占了 `keainie run` 自己的大半时间（ADR 0155）。
fn pick_runtime(home: &Home, wanted: Option<&str>) -> Result<keainie_wine::WineRuntime> {
    pick_runtime_with(home, wanted, false)
}

/// 同上，`run_version` 为 true 时跑一次 `wine --version`：换运行时要比新旧版本。
fn pick_runtime_with(home: &Home, wanted: Option<&str>, run_version: bool) -> Result<keainie_wine::WineRuntime> {
    let rosetta = keainie_core::host::rosetta_installed();
    let (found, problems) = keainie_wine::find_with(home, rosetta, wanted, run_version, &texts::wine_words());
    found.with_context(|| {
        let why = if problems.is_empty() {
            String::new()
        } else {
            tr!("cli.action.runtime.reasons", problems.join(&tr!("cli.action.runtime.reason_separator")))
        };
        Advice::Component.reason(tr!(
            "cli.action.runtime.unavailable",
            wanted.map(|w| format!(" {w}")).unwrap_or_default(),
            why
        ))
    })
}

// 锁放在环境目录外，移到废纸篓再重建也用同一把锁。调用前先用 env_dir 校验名字。
fn lock_env(home: &Home, name: &str) -> Result<std::fs::File> {
    let path = home.envs().join(format!(".{name}.lock"));
    keainie_core::paths::check_managed_path(home.root(), &path)?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .with_context(|| tr!("cli.action.env.lock_open", name))?;
    file.lock().with_context(|| tr!("cli.action.env.lock_failed", name))?;
    Ok(file)
}

fn env_create(home: &Home, name: &str, rest: &[&str]) -> Result<()> {
    match create_env(home, name, rest, None)? {
        Some(rt) => println!("{}", tr!("cli.action.env.created", name, rt)),
        None => println!("{}", tr!("cli.action.env.unchanged", name)),
    }
    Ok(())
}

/// 新建环境，返回用的运行时；已经存在时不改动，返回 None。`opened_from` 是 `keainie open` 为哪个程序建的。
fn create_env(
    home: &Home,
    name: &str,
    rest: &[&str],
    opened_from: Option<std::path::PathBuf>,
) -> Result<Option<String>> {
    let EnvArgs { changes, username, .. } = EnvArgs::parse(rest, true)?;
    home.ensure()?;
    let dir = home.env_dir(name)?;
    let _lock = lock_env(home, name)?;
    if dir.join(env::CONFIG_FILE).try_exists()? {
        let existing = load_environment(&dir)?;
        if opened_from.is_some() && existing.opened_from != opened_from {
            bail!(tr!("cli.action.env.taken", name));
        }
        return Ok(None);
    }
    // 没说用哪个的，用选过的那个（ADR 0320）
    let chosen = changes.runtime.is_none().then(|| choice::usable(home)).flatten();
    let rt = pick_runtime(home, changes.runtime.or(chosen.as_ref().map(|(id, _)| id.as_str())))?;
    let mut cfg = EnvConfig::new(name, &rt.info().id)?;
    cfg.opened_from = opened_from;
    check_settings(&rt, &cfg, &changes)?;
    // Retina 和 DPI 按主屏定（ADR 0036）；用户给了的照用户的。底座自己照屏幕画，用不着
    if rt.info().kind == RuntimeKind::Wine {
        (cfg.retina, cfg.dpi) = keainie_core::display::new_env_defaults(keainie_core::display::main_display_scale());
    }
    let changes = EnvChanges { runtime: None, ..changes };
    apply_env_set(&mut cfg, &changes);
    check_shell(&rt, &cfg)?;
    if rt.info().features.user_name {
        cfg.username = Some(username.unwrap_or_else(|| env::NEW_ENV_USERNAME.to_string()));
    } else if username.is_some() {
        bail!(tr!("cli.action.runtime.no_username", rt.info().id));
    }
    rt.init_env(home, &mut cfg)?;
    // 初始化成功后才写配置：配置文件存在就代表环境可用。
    cfg.save_with(&dir, &crate::texts::env_words())?;
    Ok(Some(rt.info().id.clone()))
}

/// ADR 0320：有程序不走（用户取消、不理人、没法请）。只有删除命令另有强行结束的选项。
const STILL_OPEN: u8 = 3;

fn program_names(open: &StillOpen) -> String {
    // 说不出名字的（停住了、又没在程序坞里的）
    if open.programs.is_empty() {
        tr!("cli.action.delete.some_program")
    } else {
        open.programs.join(&tr!("open.list_separator"))
    }
}

/// 有程序没走，说给用户听
fn still_open(error: &anyhow::Error) -> String {
    let Some(open) = error.downcast_ref::<StillOpen>() else { return crate::texts::error_text(error) };
    let who = program_names(open);
    match open.why {
        Staying::Refused => tr!("cli.action.delete.refused", who),
        Staying::Silent => tr!("cli.action.delete.silent", who),
        Staying::Open => tr!("cli.action.delete.open", who),
    }
}

/// ADR 0320：停止和删除都只认指定环境。和启动、换运行时用同一把文件锁，等到锁再看一次。
fn lock_existing_env(home: &Home, name: &str, dir: &Path) -> Result<Option<std::fs::File>> {
    keainie_core::paths::check_managed_path(home.root(), dir)?;
    if !dir.try_exists()? {
        return Ok(None);
    }
    let lock = lock_env(home, name)?;
    keainie_core::paths::check_managed_path(home.root(), &EnvConfig::prefix_dir(dir))?;
    keainie_core::paths::check_managed_path(home.root(), &dir.join(env::CONFIG_FILE))?;
    Ok(dir.try_exists()?.then_some(lock))
}

/// ADR 0320：只请求程序退出，不进删除、强停或清理启动器的流程。
fn env_stop(home: &Home, name: &str) -> Result<&'static str> {
    let dir = home.env_dir(name)?;
    let Some(_lock) = lock_existing_env(home, name, &dir)? else { return Ok("absent") };
    let cfg = load_environment(&dir)?;
    if cfg.name != name {
        bail!(tr!("cli.stop.mismatch", name));
    }
    let prefix = EnvConfig::prefix_dir(&dir);
    if !prefix.is_dir() {
        bail!(tr!("core.winpath.not_folder", prefix.display()));
    }
    pick_runtime(home, Some(&cfg.runtime))?.stop_session(home, &cfg)?;
    Ok("stopped")
}

/// 删除环境：先停掉环境里的程序，再把整个环境目录移到废纸篓（不直接删，装在里面的游戏可以找回来）。
/// 有程序不走的什么都不动，答 [`StillOpen`]；`force` 时强行结束它们。
/// 返回 "absent"（本来就没有）或 "trashed"。
fn env_delete(home: &Home, name: &str, force: bool) -> Result<&'static str> {
    let dir = home.env_dir(name)?;
    let Some(_lock) = lock_existing_env(home, name, &dir)? else { return Ok("absent") };
    let config = EnvConfig::load_with(&dir, &crate::texts::env_words());
    if config.as_ref().is_ok_and(|cfg| cfg.name != name) {
        bail!(tr!("cli.action.delete.name_mismatch", name));
    }
    let stopped = config.and_then(|cfg| pick_runtime(home, Some(&cfg.runtime))?.stop_env(home, &cfg, force));
    if let Err(e) = stopped {
        if e.is::<StillOpen>() {
            return Err(e);
        }
        if !force {
            bail!(tr!("cli.action.delete.stop_failed", name, crate::texts::error_text(&e)));
        }
    }
    launcher::forget_shells(&EnvConfig::prefix_dir(&dir));
    let status = Command::new("/usr/bin/trash")
        .arg(&dir)
        .stdin(std::process::Stdio::null())
        .status()
        .with_context(|| tr!("cli.action.delete.trash_command"))?;
    if !status.success() || dir.exists() {
        bail!(tr!("cli.action.delete.trash_failed", dir.display(), status));
    }
    Ok("trashed")
}

/// 底座的主包不带 .NET 那份（见 [`keainie_wine::addons`]），平常装好就在后台补。还没补到就开 .NET 程序的，先补齐这一样再开：
/// 少了它，程序一定开不起来。环境、程序有不对的，这里不说，留给后面开的时候照平常那样说
fn dotnet_first(home: &Home, env: &Path, program: &str, events: bool) -> Result<()> {
    let w = texts::wine_words();
    let Ok(cfg) = EnvConfig::load_with(env, &texts::env_words()) else { return Ok(()) };
    // 主包装坏了、清单读不了的，也留给后面说
    let lacking = keainie_wine::addons::missing(home, &cfg.runtime, Some("mono"), &w).unwrap_or_default();
    let Some(addon) = lacking.first() else { return Ok(()) };
    let mac = if program.starts_with('/') {
        Some(PathBuf::from(program))
    } else {
        keainie_core::winpath::to_mac(&EnvConfig::prefix_dir(env), program)
    };
    if !mac.is_some_and(|p| matches!(keainie_core::pe::read(&p), Ok(keainie_core::pe::Exe::Pe(pe)) if pe.dotnet)) {
        return Ok(());
    }
    println!("{}", tr!("cli.cmd.addon_download", cfg.runtime, addon.name, addon.pin.size_bytes >> 20));
    keainie_wine::addons::add_before_launch(home, &cfg.runtime, "mono", events, &waits(false), &w)
        .with_context(|| tr!("cli.action.run.dotnet_missing"))?;
    Ok(())
}

/// 刚装好的运行时还缺附件的，另开一个自己在后台补：装的人不用等，自己先结束了也照样补完。没补成不要紧：.NET 那份用到时会再补（`dotnet_first`），
/// 网页控件那份要等下回装运行时，或者自己跑 `runtime addons`
pub(crate) fn addons_later(home: &Home, id: &str) {
    if !keainie_wine::addons::missing(home, id, None, &texts::wine_words()).is_ok_and(|m| !m.is_empty()) {
        return;
    }
    use std::os::unix::process::CommandExt as _;
    use std::process::{Command, Stdio};
    if let Ok(keainie) = std::env::current_exe() {
        let _ = Command::new(keainie)
            .args(["runtime", "addons", id, "--json"])
            .env("KEAINIE_HOME", home.root())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
    }
}

/// 在环境 `name` 里开 `req`，等它结束。没写从哪个文件夹开始的，从程序所在的文件夹开始；日志由这里定
fn run_program(home: &Home, name: &str, req: LaunchRequest, events: bool) -> Result<()> {
    let program = &*req.program.clone();
    let dir = home.env_dir(name)?;
    // 拿锁以前：下载要一阵子，别让这个环境里的别的事等着
    dotnet_first(home, &dir, program, events)?;
    let lock = lock_env(home, name)?;
    let mut cfg = load_environment(&dir)?;
    let rt = pick_runtime(home, Some(&cfg.runtime))?;
    // 旧环境缺的固定设置（比如关掉崩溃对话框）在启动前补上，只做一次。
    if rt.upgrade_env(home, &mut cfg)? {
        cfg.save_with(&dir, &crate::texts::env_words())?;
    }
    let log = run_log(home, name, unix_millis(), std::process::id());
    let prefix = EnvConfig::prefix_dir(&dir);
    let req = LaunchRequest {
        cwd: req.cwd.or_else(|| program_dir(&prefix, program)),
        log: Some(log.clone()),
        log_words: texts::log_words(),
        ..req
    };
    let graphics = rt.resolve_graphics(home, &cfg).map_err(|e| Advice::Component.described(e))?;
    // 环境里还没有会话时先起服务端，程序都退出后让它再留 cfg.linger 秒：这期间再启动快约 1 秒（ADR 0210）。
    // 只在这里（正常启动程序）做，初始化、写注册表、导入这些不留
    rt.keep_session(home, &cfg)?;
    // 启动前已经在运行的同名进程（比如另一个实例）不算接手的进程：只认这以后才开始的（ADR 0159）
    let launched_at = std::time::SystemTime::now();
    let started = std::time::Instant::now();
    let mut child = rt.launch(home, &cfg, &req)?;
    drop(lock); // 不持锁等程序退出
    println!("{}", tr!("cli.action.run.started", child.id(), graphics.id(), log.display()));
    if events {
        let fields = serde_json::json!({ "pid": child.id(), "graphics": graphics.id(), "log": log, "runtime_kind": rt.info().kind });
        println!("{}", event_line("launched", fields));
    }
    // 输出可能接在管道上（Keainie.app、MCP）：马上送出去，别等程序结束
    use std::io::Write as _;
    let _ = std::io::stdout().flush();
    // Windows 版 Steam：运行期间装好的游戏自动建启动器（B50e，ADR 0069）
    let steam_sync = is_steam_client(program).then(|| watch_steam(home, name, &prefix)).flatten();
    // wineserver 意外退出时程序会卡着不退出，独占全屏的游戏还会一直占着显示器：后台看着（ADR 0081）
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let guard = rt.guard_server(&prefix, child.id(), done.clone());
    let status = complete_wait(child.wait(), &done, &log, started)?;
    // 被信号结束的才可能是看守动的手；正常结束时不等看守（它下一轮自己停）
    if status.code().is_none() && guard.is_some_and(|g| g.join().unwrap_or(false)) {
        end_log(&log, &tr!("cli.action.log.server_exit"), started);
        bail!(Advice::Exit.reason(tr!("cli.action.run.server_exit", name, log.display())));
    }
    let stopped = was_stopped(rt.info().kind, status);
    if !status.success() && !stopped {
        let code = status.code().map(|c| c.to_string()).unwrap_or_else(|| tr!("cli.action.run.no_code"));
        // 有的程序启动一个同名的新进程接手，自己以非零退出码结束（Steam 更新后重启，退出码 42）。
        // 这时等接手的进程结束，不算失败（B32，ADR 0034）。
        let new_instances = || -> Vec<u32> {
            let mut v = rt.instances_since(&prefix, program, launched_at);
            v.retain(|p| *p != child.id());
            v
        };
        let mut next = new_instances();
        if next.is_empty() {
            // 新进程刚创建时可能还没改好进程名，稍等再看一次。
            std::thread::sleep(std::time::Duration::from_millis(200));
            next = new_instances();
        }
        if next.is_empty() {
            end_log(&log, &tr!("cli.action.log.exit_code", code), started);
            let said = tr!("cli.action.run.failed", code, log.display());
            return Err(post_install::Exited { code: status.code(), said }.into());
        }
        let pids = next.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(&tr!("cli.cmd.list_separator"));
        println!("{}", tr!("cli.action.run.restarted", code, pids));
        while !next.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(500));
            next = new_instances();
        }
        println!("{}", tr!("cli.action.run.replacement_finished"));
        end_log(&log, &tr!("cli.action.log.replacement_finished", code), started);
    } else {
        let how = if stopped { tr!("cli.action.log.stopped") } else { tr!("cli.action.log.success") };
        end_log(&log, &how, started);
    }
    // Steam 退出了：最后再同步一次（期间装好、卸载的都算上）
    if let Some(sync) = steam_sync {
        sync();
    }
    Ok(())
}

/// 底座上给强行结束的（SIGKILL）：停环境收的、用户在 Mac 上强制退出的，是人要它停，不当它失败（ADR 0320）。
/// 底座答应了走的不在这里，它的 Mac 退出码是 0
fn was_stopped(kind: RuntimeKind, status: std::process::ExitStatus) -> bool {
    const SIGKILL: i32 = 9;
    kind == RuntimeKind::Base && std::os::unix::process::ExitStatusExt::signal(&status) == Some(SIGKILL)
}

fn complete_wait(
    result: std::io::Result<std::process::ExitStatus>,
    done: &std::sync::atomic::AtomicBool,
    log: &std::path::Path,
    started: std::time::Instant,
) -> Result<std::process::ExitStatus> {
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    result
        .inspect_err(|_| end_log(log, &tr!("cli.action.log.wait_failed"), started))
        .with_context(|| tr!("cli.action.run.wait_failed", log.display()))
}

/// 运行日志的结尾一行：怎么退出的、运行了多久（B88，ADR 0088）。追加写，写不进去不影响结果。
fn end_log(log: &std::path::Path, outcome: &str, started: std::time::Instant) {
    use std::io::Write as _;
    if let Ok(mut f) = std::fs::File::options().append(true).open(log) {
        let line = tr!("cli.action.log.footer", outcome, format!("{:.1}", started.elapsed().as_secs_f64()));
        let _ = f.write_all(keainie_core::runlog::footer(&line).as_bytes());
    }
}

/// 程序是 Windows 版 Steam 的 steam.exe（Windows 路径或 Mac 路径都行）。
fn is_steam_client(program: &str) -> bool {
    program.rsplit(['\\', '/']).next().is_some_and(|f| f.eq_ignore_ascii_case("steam.exe"))
}

/// 在后台每 20 秒看一次 Steam 的库有没有变化，变了就同步启动器（只说有变化的）。返回最后同步一次的函数。
/// 出错只打印，不影响 Steam 本身。
fn watch_steam(home: &Home, env: &str, prefix: &std::path::Path) -> Option<impl FnOnce()> {
    let keainie = std::env::current_exe().and_then(|p| p.canonicalize()).ok()?;
    let folder = launcher::dir().ok()?;
    let run = {
        let (home, env, folder, keainie) = (home.clone(), env.to_string(), folder.clone(), keainie.clone());
        move || match steam::sync(&home, &env, &folder, &keainie, false, true) {
            Ok(r) => steam::print(&r, true),
            Err(e) => println!("{}", tr!("cli.action.steam.launcher_failed", crate::texts::error_text(&e))),
        }
    };
    let (prefix, watcher) = (prefix.to_path_buf(), run.clone());
    std::thread::spawn(move || {
        let mut last = None;
        loop {
            let now = steam::signature(&prefix);
            if last.as_ref() != Some(&now) {
                watcher();
                last = Some(now);
            }
            std::thread::sleep(std::time::Duration::from_secs(20));
        }
    });
    Some(run)
}

/// 导入 .reg：要定了环境，用户确认过（`--yes`，或者在终端里回答 y），再用 Wine 的 `reg import`（ADR 0061）。
/// 预览里有看不懂的行时不导入；导入的是核对过 sha256 的那一份内容的副本，不是再读一遍原文件（ADR 0062）。
fn import_reg(home: &Home, plan: &open::Plan, yes: bool, expect: Option<&str>, json: bool) -> Result<()> {
    use std::io::{IsTerminal, Write};
    let preview = plan.registry.as_ref().with_context(|| tr!("cli.action.registry.no_preview"))?;
    let dir = (!plan.env.is_empty()).then(|| home.env_dir(&plan.env)).transpose()?;
    // 先核对内容：调用方看过的预览和现在的文件对不上，别的都不用说了
    let want = expect.unwrap_or(&preview.sha256);
    if want != preview.sha256 {
        bail!(tr!("cli.action.registry.hash_changed", want, preview.sha256));
    }
    if let Some(why) = preview.refusal(&texts::reg_words()) {
        let win = dir
            .as_ref()
            .and_then(|d| keainie_core::winpath::to_windows(&EnvConfig::prefix_dir(d), &plan.program))
            .unwrap_or_else(|| tr!("cli.action.registry.path_placeholder"));
        let env = if plan.env.is_empty() { tr!("cli.action.registry.env_placeholder") } else { plan.env.clone() };
        bail!(tr!("cli.action.registry.refused", why, env, win));
    }
    if plan.env.is_empty() {
        let names: Vec<String> =
            env::list_with(home, &crate::texts::env_words()).0.into_iter().map(|c| c.name).collect();
        bail!(tr!("cli.action.registry.choose_env", names.join(&tr!("cli.cmd.list_separator"))));
    }
    // 预览过的内容：没有终端时由调用方带来（Keainie.app、MCP 先预览再导入，是两次运行），终端里就是上面刚打印的
    if yes && expect.is_none() {
        bail!(tr!("cli.action.registry.hash_required", preview.sha256));
    }
    let confirmed = yes || {
        let ask = std::io::stdin().is_terminal() && !json;
        if ask {
            print!("{}", tr!("cli.action.registry.confirm", plan.env));
            std::io::stdout().flush()?;
            let mut answer = String::new();
            std::io::stdin().read_line(&mut answer)?;
            matches!(answer.trim(), "y" | "Y" | "yes")
        } else {
            false
        }
    };
    if !confirmed {
        bail!(tr!("cli.action.registry.cancelled"));
    }
    let dir = dir.with_context(|| tr!("cli.action.registry.no_env"))?;
    // 再读一次、核对，把这份字节写成副本交给 Wine：核对之后原文件再被换掉也不影响
    let bytes = keainie_core::regfile::read_file_with(&plan.program, &texts::reg_words())?;
    if keainie_core::sha256::hex(&bytes) != want {
        bail!(tr!("cli.action.registry.file_changed"));
    }
    let lock = lock_env(home, &plan.env)?;
    let mut cfg = load_environment(&dir)?;
    let rt = pick_runtime(home, Some(&cfg.runtime))?;
    if rt.upgrade_env(home, &mut cfg)? {
        cfg.save_with(&dir, &crate::texts::env_words())?;
    }
    let prefix = EnvConfig::prefix_dir(&dir);
    // 副本放进环境的 C 盘（C:\windows\temp）：新环境没有整盘的 Z:，放在缓存文件夹里 Wine 看不到（ADR 0075）
    let temp = prefix.join("drive_c/windows/temp");
    keainie_core::paths::check_managed_path(home.root(), &temp)?;
    std::fs::create_dir_all(&temp)?;
    let temp = temp.canonicalize()?;
    let copy = temp.join(format!("reg-import-{}-{}.reg", std::process::id(), unix_millis()));
    std::fs::OpenOptions::new().write(true).create_new(true).open(&copy)?.write_all(&bytes)?;
    let win = keainie_core::winpath::to_windows(&prefix, &copy).with_context(|| tr!("cli.action.registry.copy_path"));
    let log = run_log(home, &plan.env, unix_millis(), std::process::id());
    let started = std::time::Instant::now();
    let status = win.and_then(|win| {
        let req = LaunchRequest {
            program: "reg".into(),
            args: vec!["import".into(), win],
            log: Some(log.clone()),
            log_words: texts::log_words(),
            ..Default::default()
        };
        let mut child = rt.launch(home, &cfg, &req)?;
        drop(lock);
        Ok(child.wait()?)
    });
    if let Ok(s) = &status {
        let code = s.code().map(|c| c.to_string()).unwrap_or_else(|| tr!("cli.action.run.no_code"));
        end_log(&log, &tr!("cli.action.log.exit_code", code), started);
    }
    let _ = std::fs::remove_file(&copy);
    let status = status?;
    if !status.success() {
        bail!(tr!("cli.action.registry.import_failed", status.code().unwrap_or(-1), log.display()));
    }
    if json {
        println!("{}", serde_json::json!({ "imported": true, "env": plan.env, "log": log, "open": plan }));
    } else {
        println!("{}", tr!("cli.action.registry.imported", plan.env));
    }
    Ok(())
}

/// 刚给环境里的程序建了图标 `made`：头一回点也不用等（[`keainie_wine::WineRuntime::warm`]）。没成不要紧，只是头一回点的时候等一下
fn warm(home: &Home, env: &str, made: &[PathBuf]) {
    let (Ok(folder), Ok(dir)) = (launcher::dir(), home.env_dir(env)) else { return };
    let prefix = EnvConfig::prefix_dir(&dir);
    let new = launcher::list(&folder).into_iter().filter(|launcher| made.contains(&launcher.app));
    let programs: Vec<_> =
        new.filter_map(|launcher| keainie_core::winpath::to_mac(&prefix, &launcher.program)).collect();
    let runtime = EnvConfig::load(&dir).and_then(|cfg| pick_runtime(home, Some(&cfg.runtime)));
    if let (false, Ok(runtime)) = (programs.is_empty(), runtime) {
        let _ = runtime.warm(&prefix, &programs);
    }
}

/// 这个环境是不是底座的
fn on_base(home: &Home, name: &str) -> bool {
    let runtime = home.env_dir(name).ok().and_then(|dir| EnvConfig::load(&dir).ok());
    let runtime = runtime.and_then(|cfg| pick_runtime(home, Some(&cfg.runtime)).ok());
    runtime.is_some_and(|rt| rt.info().kind == RuntimeKind::Base)
}

/// 环境的登记项里每个程序写的卸载命令（文档「Uninstall Registry Key」的 UninstallString），64 位、32 位和这个用户的三处。
/// 用 Windows 自带的 reg.exe 导出来看；读不到的当没有
fn uninstall_strings(home: &Home, name: &str) -> Vec<String> {
    const KEYS: [&str; 3] = [
        r"HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    let export = |key: &str| -> Result<Vec<String>> {
        let dir = home.env_dir(name)?;
        let _lock = lock_env(home, name)?;
        let cfg = EnvConfig::load(&dir)?;
        let temp = EnvConfig::prefix_dir(&dir).join("drive_c/windows/temp");
        keainie_core::paths::check_managed_path(home.root(), &temp)?;
        std::fs::create_dir_all(&temp)?;
        let file = format!("uninstall-{}-{}.reg", std::process::id(), unix_millis());
        let req = LaunchRequest {
            program: "reg".into(),
            args: ["export", key, &format!(r"C:\windows\temp\{file}"), "/y"].map(String::from).to_vec(),
            log: Some(run_log(home, name, unix_millis(), std::process::id())),
            log_words: texts::log_words(),
            ..Default::default()
        };
        pick_runtime(home, Some(&cfg.runtime))?.launch(home, &cfg, &req)?.wait()?;
        let exported = std::fs::read(temp.join(&file))?;
        std::fs::remove_file(temp.join(&file))?;
        Ok(shortcuts::uninstall_strings(&exported))
    };
    KEYS.iter().flat_map(|key| export(key).unwrap_or_default()).collect()
}

/// 程序所在的文件夹，作为启动时的当前目录：和在 Windows 里双击一样，游戏常按相对路径读自己的数据（ADR 0047）。
/// 只认完整路径：Mac 上的路径，或者 `C:\…` 这样的 Windows 路径（按环境的 dosdevices 找到 Mac 上的位置）。
/// `notepad`、相对路径这类返回 None，当前目录不变。
fn program_dir(prefix: &std::path::Path, program: &str) -> Option<std::path::PathBuf> {
    let path = keainie_core::winpath::to_mac(prefix, program).unwrap_or_else(|| std::path::PathBuf::from(program));
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    path.parent().map(std::path::Path::to_path_buf)
}

/// 用户给的程序是相对 `cwd` 的 Mac 路径（`下载/安装.exe`、`./x.exe`）时换成完整路径：启动时当前目录会换成程序所在的文件夹，
/// 相对路径就找不到了。不带 `/` 的名字（`notepad.exe`）是 Windows 里的程序，和 shell 一样不在当前文件夹里找。
/// `cwd` 为 None（终端所在的文件夹被删了）时原样返回。
fn absolute_program(cwd: Option<&std::path::Path>, program: &str) -> String {
    let path = cwd.filter(|_| program.contains('/')).map(|d| d.join(program)).filter(|p| p.is_file());
    path.as_deref().and_then(std::path::Path::to_str).unwrap_or(program).to_string()
}

fn run_log(home: &Home, name: &str, millis: u128, pid: u32) -> std::path::PathBuf {
    home.logs().join(format!("{name}-{millis}-{pid}.log"))
}

fn unix_millis() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_someone_stopped_did_not_fail() {
        use std::os::unix::process::ExitStatusExt;
        let ended = |raw| std::process::ExitStatus::from_raw(raw);
        assert!(was_stopped(RuntimeKind::Base, ended(9)));
        // 自己退的、崩了的照旧；Wine 的有看守在认
        assert!(!was_stopped(RuntimeKind::Base, ended(3 << 8)) && !was_stopped(RuntimeKind::Base, ended(11)));
        assert!(!was_stopped(RuntimeKind::Wine, ended(9)));
    }

    #[test]
    fn diagnose_switch_defaults_off_and_combines_with_output() {
        assert_eq!(diagnose_options(&[]).unwrap(), (None, false));
        for options in [["--explain", "--out", "report.txt"], ["--out", "report.txt", "--explain"]] {
            assert_eq!(diagnose_options(&options).unwrap(), (Some("report.txt".into()), true));
        }
        assert!(diagnose_options(&["--out", "--explain"]).is_err());
        assert!(diagnose_options(&["--unexpected"]).is_err());
    }

    #[test]
    fn diagnose_documents_the_optional_explanation() {
        let help = help();
        let usage = help.lines().find(|line| line.trim_start().starts_with("keainie diagnose ")).unwrap();
        assert!(usage.contains("[--explain]"));
    }

    #[test]
    fn path_options_preserve_their_value() {
        for (key, value) in [("--out", "报告 1.txt"), ("--name", "--demo")] {
            let opts = Options::parse(&[key, value], &[key], &[]).unwrap();
            assert_eq!(opts.value(key), Some(value));
            assert!(Options::parse(&[key], &[key], &[]).is_err());
        }
        let a: Vec<String> =
            ["run", "game", "program", "--", "", "有 空格", "--json", "--", "--events"].map(String::from).to_vec();
        let p = Parsed::new(&a);
        assert_eq!(p.rest.unwrap(), ["", "有 空格", "--json", "--", "--events"]);
        assert!(!p.json && !p.events);
    }

    #[test]
    fn env_option_values_and_combinations() {
        let both = [
            "--runtime",
            "demo",
            "--graphics",
            "dxmt",
            "--avx",
            "on",
            "--retina",
            "off",
            "--dpi",
            "192",
            "--shell",
            "off",
        ];
        for create in [true, false] {
            let mut args = both.to_vec();
            args.extend_from_slice(if create {
                &["--username", "玩家"][..]
            } else {
                &["--force", "--gamepad", "raw", "--option-alt", "on", "--command-ctrl", "off"][..]
            });
            let options = EnvArgs::parse(&args, create).unwrap();
            assert_eq!(options.changes.runtime, Some("demo"));
            assert_eq!(options.changes.graphics, Some(GraphicsBackend::Dxmt));
            assert_eq!(
                (options.changes.avx, options.changes.retina, options.changes.dpi, options.changes.shell),
                (Some(true), Some(false), Some(192), Some(false))
            );
            assert_eq!((options.username.as_deref(), options.force), (create.then_some("玩家"), !create));
            assert_eq!(options.changes.gamepad_raw, (!create).then_some(true));
            assert_eq!(options.changes.option_alt, (!create).then_some(true));
            assert_eq!(options.changes.command_ctrl, (!create).then_some(false));
        }
        for args in [
            &["--dpi"][..],
            &["--dpi", "--force"],
            &["--dpi", "95"],
            &["--dpi", "481"],
            &["--dpi", "200px"],
            &["--graphics", "bad"],
            &["--avx", "yes"],
            &["--retina", "auto"],
            &["--shell", "true"],
            &["--gamepad", "x"],
            &["--avx", "on", "--avx", "off"],
            &["--dpi", "96", "stray"],
            &["--username", "user"],
        ] {
            assert!(EnvArgs::parse(args, false).is_err(), "{args:?}");
        }
        assert!(EnvArgs::parse(&["--username", "a/b"], true).is_err());
        assert!(EnvArgs::parse(&["--gamepad", "raw"], true).is_err());
        assert!(EnvArgs::parse(&["--force"], true).is_err());
        for dpi in ["96", "480"] {
            assert!(EnvArgs::parse(&["--dpi", dpi], false).is_ok());
        }
        assert!(EnvArgs::parse(&["--runtime", "demo", "--force", "--force"], false).unwrap().force);
    }

    #[test]
    fn existing_environment_requires_same_open_source() {
        let root = std::env::temp_dir().join(format!("keainie-open-source-{}", std::process::id()));
        let home = Home::at(&root);
        home.ensure().unwrap();
        let mut cfg = EnvConfig::new("game", "rt").unwrap();
        cfg.opened_from = Some(root.join("first.exe"));
        cfg.save(&home.env_dir("game").unwrap()).unwrap();
        let conflict = create_env(&home, "game", &[], Some(root.join("second.exe")));
        let same = create_env(&home, "game", &[], cfg.opened_from);
        let ordinary = create_env(&home, "game", &[], None);
        std::fs::remove_dir_all(root).unwrap();
        assert!(conflict.is_err());
        assert_eq!(same.unwrap(), None);
        assert_eq!(ordinary.unwrap(), None);
    }

    #[test]
    fn wait_error_notifies_guard_and_finishes_log() {
        let log = std::env::temp_dir().join(format!("keainie-wait-error-{}.log", std::process::id()));
        std::fs::write(&log, b"").unwrap();
        let done = std::sync::atomic::AtomicBool::new(false);
        let result = complete_wait(Err(std::io::ErrorKind::Interrupted.into()), &done, &log, std::time::Instant::now());
        let contents = std::fs::read_to_string(&log).unwrap();
        std::fs::remove_file(&log).unwrap();
        assert!(done.load(std::sync::atomic::Ordering::SeqCst));
        assert!(result.unwrap_err().to_string().contains("等待程序退出失败"));
        assert!(contents.contains("等待程序退出失败"));
    }

    #[test]
    fn concurrent_launch_logs_are_distinct() {
        let home = Home::at(std::env::temp_dir());
        assert_ne!(run_log(&home, "game", 123, 1), run_log(&home, "game", 123, 2));
    }

    #[test]
    fn environment_lock_releases_on_drop() {
        let root = std::env::temp_dir().join(format!("keainie-lock-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let home = Home::at(&root);
        home.ensure().unwrap();
        let lock = lock_env(&home, "game").unwrap();
        let other = std::fs::OpenOptions::new().write(true).open(home.envs().join(".game.lock")).unwrap();
        assert!(matches!(other.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
        drop(lock);
        // 放开锁以后另一个描述符能不能拿到。同一进程里别的测试正在起子进程（tar、curl 这些）时，起的那一瞬间子进程
        // 也有这把锁的一份描述符，exec 时才关掉，锁要等它关了才真正放开（并发跑 40 次有 6 次失败，单线程 0 次）。
        // 所以给几秒：几秒内拿得到就是放开了，一直拿不到才算失败
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match other.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(10))
                }
                Err(e) => panic!("放开锁以后拿不到：{e:?}"),
            }
        }
        drop(other);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn double_dash_ends_keainie_options() {
        let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        // 没有 --：--json 在哪儿都是 keainie 自己的
        let a = s(&["run", "game", "x.exe", "--json", "-w"]);
        let p = Parsed::new(&a);
        assert!(p.json);
        assert_eq!(p.pos, ["run", "game", "x.exe", "-w"]);
        assert!(p.rest.is_none());
        // -- 后面原样交给程序，连 --json、第二个 -- 也是
        let a = s(&["run", "game", "x.exe", "-a", "--", "--json", "--", "b"]);
        let p = Parsed::new(&a);
        assert!(!p.json);
        assert_eq!(p.pos, ["run", "game", "x.exe", "-a"]);
        assert_eq!(p.rest.unwrap(), ["--json", "--", "b"]);
        // -- 前面的 --json 还是 keainie 的
        let a = s(&["run", "--json", "game", "x.exe", "--"]);
        let p = Parsed::new(&a);
        assert!(p.json);
        assert_eq!(p.pos, ["run", "game", "x.exe"]);
        assert_eq!(p.rest.unwrap(), [] as [&str; 0]);
        // --events 也是 keainie 自己的（-- 以前）；-- 以后的交给程序
        let a = s(&["open", "--events", "x.exe"]);
        let p = Parsed::new(&a);
        assert!(p.events && !p.json);
        assert_eq!(p.pos, ["open", "x.exe"]);
        let a = s(&["run", "game", "x.exe", "--", "--events"]);
        let p = Parsed::new(&a);
        assert!(!p.events);
        assert_eq!(p.rest.unwrap(), ["--events"]);
    }

    #[test]
    fn event_lines_are_one_json_object() {
        let line = event_line("launched", serde_json::json!({ "pid": 42, "log": "/l/a\nb.log" }));
        assert!(!line.contains('\n'), "{line}");
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!((v["event"].as_str(), v["pid"].as_u64()), (Some("launched"), Some(42)));
        assert_eq!(v["log"], "/l/a\nb.log");
    }

    #[test]
    fn steam_client_names() {
        for yes in [r"C:\Program Files (x86)\Steam\steam.exe", "STEAM.EXE", "/e/drive_c/Steam/Steam.exe"] {
            assert!(is_steam_client(yes), "{yes}");
        }
        for no in ["steamwebhelper.exe", r"C:\Steam\steam.exe.old", "game.exe", ""] {
            assert!(!is_steam_client(no), "{no}");
        }
    }

    #[test]
    fn runtime_downgrade_needs_force() {
        let info = |id: &str, version: &str| keainie_core::RuntimeInfo {
            id: id.into(),
            kind: keainie_core::RuntimeKind::Wine,
            version: version.into(),
            entry: "/x/wine".into(),
            archs: vec!["x86_64".into()],
            needs_rosetta: true,
            source: "pinned:x".into(),
            features: Default::default(),
        };
        let cfg = EnvConfig::new("game", "k5").unwrap();
        let (k5, k4, gcenx) = (info("k5", "wine-11.0"), info("k4", "wine-11.0"), info("gcenx", "wine-11.0"));
        let old = info("w10", "wine-10.0 (Staging)");
        // 同一个 Wine 版本的不同构建之间、换到新版：不拦
        for (from, to) in [(&k5, &k4), (&k5, &gcenx), (&old, &k5)] {
            assert_eq!(check_downgrade(&cfg, Some(from), to, false).unwrap(), None);
        }
        // 换回旧版：不带 --force 报错并说明原因，带了放行但要提醒
        let e = check_downgrade(&cfg, Some(&k5), &old, false).unwrap_err().to_string();
        assert!(e.contains("wine.inf") && e.contains("--force") && e.contains("wine-10.0"), "{e}");
        let note = check_downgrade(&cfg, Some(&k5), &old, true).unwrap().unwrap();
        assert!(note.contains("k5") && !note.contains("--force"));
        // 原来的运行时没装、版本看不懂：比不了，放行
        assert_eq!(check_downgrade(&cfg, None, &old, false).unwrap(), None);
        assert_eq!(check_downgrade(&cfg, Some(&info("x", "CrossOver")), &old, false).unwrap(), None);
    }

    /// 换运行时真跑 `wine --version` 比新旧；启动程序选运行时不跑（ADR 0155）
    #[test]
    fn switching_runtime_runs_both_wines_but_launching_runs_none() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("keainie-switch-{}", std::process::id()));
        let home = Home::at(&root);
        for (id, says) in [("new", "wine-11.0"), ("old", "wine-10.0")] {
            let dir = home.runtimes().join(id);
            std::fs::create_dir_all(&dir).unwrap();
            let manifest = serde_json::json!({ "id": id, "kind": "wine", "version": format!("v-{id}"),
                "source": "https://example.invalid/", "sha256": "0", "entry": "wine" });
            std::fs::write(dir.join(keainie_core::runtime::MANIFEST_FILE), manifest.to_string()).unwrap();
            std::fs::write(dir.join("wine"), format!("#!/bin/sh\necho {says}\n")).unwrap();
            std::fs::set_permissions(dir.join("wine"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let cfg = EnvConfig::new("game", "new").unwrap();
        let e = switch_runtime(&home, &cfg, "old", false).err().unwrap().to_string();
        assert!(e.contains("wine-10.0") && e.contains("--force"), "{e}");
        assert_eq!(switch_runtime(&home, &cfg, "old", true).unwrap().info().id, "old");
        assert_eq!(pick_runtime(&home, Some("new")).unwrap().info().version, "v-new（没有运行它查）");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Wine 和底座的环境互相换不了（ADR 0320）；原来的运行时没装，也从 C 盘认得出是谁建的。底座不认的设置说出来
    #[test]
    fn wine_and_base_environments_do_not_mix() {
        let root = std::env::temp_dir().join(format!("keainie-kinds-{}", std::process::id()));
        let home = Home::at(&root);
        for (id, kind) in [("wine", "wine"), ("own", "base"), ("own2", "base")] {
            let dir = home.runtimes().join(id);
            std::fs::create_dir_all(dir.join("bin")).unwrap();
            let manifest = serde_json::json!({ "id": id, "kind": kind, "version": "1",
                "source": "https://example.invalid/", "sha256": "0", "entry": "bin/it" });
            std::fs::write(dir.join(keainie_core::runtime::MANIFEST_FILE), manifest.to_string()).unwrap();
            std::fs::write(dir.join("bin/it"), "#!/bin/sh\necho wine-11.0\n").unwrap();
            let dlls = dir.join("lib/wine/x86_64-windows");
            std::fs::create_dir_all(&dlls).unwrap();
            std::fs::write(dlls.join("ntdll.dll"), b"MZ").unwrap();
        }
        let kind = |cfg: &EnvConfig, id: &str| match switch_runtime(&home, cfg, id, true) {
            Ok(rt) => Ok(rt.info().kind),
            Err(e) => Err(e.to_string()),
        };
        let (wine, own) = (EnvConfig::new("w", "wine").unwrap(), EnvConfig::new("o", "own").unwrap());
        for (cfg, id) in [(&wine, "own"), (&own, "wine")] {
            let e = kind(cfg, id).unwrap_err();
            assert!(e.contains(&cfg.runtime) && e.contains(&format!("--runtime {id}")), "{e}");
        }
        assert_eq!(kind(&own, "own2"), Ok(RuntimeKind::Base));
        let gone = EnvConfig::new("g", "gone").unwrap();
        assert_eq!(kind(&gone, "own"), Ok(RuntimeKind::Base));
        let prefix = EnvConfig::prefix_dir(&home.env_dir("g").unwrap());
        std::fs::create_dir_all(&prefix).unwrap();
        std::fs::write(prefix.join("system.reg"), "").unwrap();
        assert!(kind(&gone, "own").is_err());
        assert_eq!(kind(&gone, "wine"), Ok(RuntimeKind::Wine));

        let set = |id: &str, words: &[&str]| {
            let rt = pick_runtime(&home, Some(id)).unwrap();
            check_settings(&rt, &own, &EnvArgs::parse(words, false).unwrap().changes).map_err(|e| e.to_string())
        };
        let e = set("own", &["--dpi", "144", "--graphics", "dxmt", "--option-alt", "on"]).unwrap_err();
        assert!(e.contains("own") && e.contains("graphics") && e.contains("dpi") && e.contains("option_alt"), "{e}");
        assert_eq!(set("own", &["--graphics", "auto", "--shell", "off", "--linger", "5"]), Ok(()));
        assert_eq!(set("wine", &["--dpi", "144"]), Ok(()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn relative_mac_paths_become_absolute() {
        let tmp = std::env::temp_dir().join(format!("keainie-relprog-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("下载")).unwrap();
        std::fs::write(tmp.join("下载/a b.exe"), b"MZ").unwrap();
        std::fs::write(tmp.join("notepad.exe"), b"MZ").unwrap();
        let abs = |p: &str| absolute_program(Some(&tmp), p);
        assert_eq!(abs("下载/a b.exe"), tmp.join("下载/a b.exe").to_str().unwrap());
        assert_eq!(abs("./notepad.exe"), tmp.join("./notepad.exe").to_str().unwrap());
        // 不带 / 的名字是 Windows 里的程序，不拿当前文件夹里碰巧同名的文件顶替；其余原样交给 Wine
        for p in ["notepad.exe", "notepad", "C:/x.exe", "C:\\x.exe", "没有/x.exe", "/no/such.exe", "下载/"] {
            assert_eq!(abs(p), p);
        }
        assert_eq!(absolute_program(None, "下载/a b.exe"), "下载/a b.exe");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn programs_start_in_their_own_folder() {
        let tmp = std::env::temp_dir().join(format!("keainie-cwd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let prefix = tmp.join("prefix");
        let game = prefix.join("drive_c").join("Games").join("X");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(prefix.join("dosdevices")).unwrap();
        std::os::unix::fs::symlink("../drive_c", prefix.join("dosdevices").join("c:")).unwrap();
        std::fs::write(game.join("x.exe"), b"MZ").unwrap();
        let mac = game.join("x.exe");
        assert_eq!(program_dir(&prefix, mac.to_str().unwrap()), Some(game.clone()));
        // Windows 路径按 dosdevices 找，盘符大小写都行
        let dir = program_dir(&prefix, "c:\\Games\\X\\x.exe").unwrap();
        assert_eq!(dir.canonicalize().unwrap(), game.canonicalize().unwrap());
        assert!(program_dir(&prefix, "C:/Games/X/x.exe").is_some());
        // 内置程序、相对路径、不存在的文件：不改当前目录
        for p in ["notepad", "cmd", "x.exe", "Games/X/x.exe", "C:\\nope.exe", "D:\\x.exe", "C:"] {
            assert_eq!(program_dir(&prefix, p), None, "{p}");
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// 有程序没走：说得出是谁，也说强行结束会怎样；说不出名字的也有话说
    #[test]
    fn programs_that_stay_are_named() {
        let said = |why, programs: &[&str]| {
            still_open(&StillOpen { why, programs: programs.iter().map(|p| p.to_string()).collect() }.into())
        };
        let refused = said(Staying::Refused, &["记事本"]);
        assert!(refused.contains("「记事本」") && refused.contains("存好、关掉它再来一次"), "{refused}");
        for why in [Staying::Refused, Staying::Silent, Staying::Open] {
            let one = said(why, &["a.exe", "b.exe"]);
            assert!(one.contains("a.exe") && one.contains("b.exe") && one.contains("强行结束"), "{one}");
            assert!(one.contains("什么都没删"), "{one}");
        }
        assert!(!said(Staying::Silent, &[]).contains("「」"));
    }

    #[test]
    fn cleanup_refuses_redirected_environment_even_with_force() {
        let root = std::env::temp_dir().join(format!("keainie-redirected-env-{}", std::process::id()));
        let home = Home::at(&root);
        std::fs::create_dir_all(home.envs()).unwrap();
        std::os::unix::fs::symlink(root.join("missing"), home.env_dir("demo").unwrap()).unwrap();
        assert!(env_delete(&home, "demo", true).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn deleting_a_missing_env_is_a_no_op() {
        let tmp = std::env::temp_dir().join(format!("keainie-envdel-{}", std::process::id()));
        let home = Home::at(tmp.clone());
        assert_eq!(env_delete(&home, "nothing-here", false).unwrap(), "absent");
        assert!(env_delete(&home, "../escape", false).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn env_set_reports_only_real_changes() {
        let mut cfg = EnvConfig::new("t", "keainie-wine-cx26.3.0-k1").unwrap();
        let g = cfg.graphics;
        // 新环境默认不声明 AVX（ADR 0026），外壳默认关（ADR 0037）
        assert!(!cfg.advertise_avx && !cfg.shell);
        // 值没变：不算改动
        let same = EnvChanges {
            graphics: Some(g),
            runtime: Some("keainie-wine-cx26.3.0-k1"),
            avx: Some(false),
            retina: Some(true),
            dpi: Some(192),
            shell: Some(false),
            gamepad_raw: Some(false),
            option_alt: Some(false),
            command_ctrl: Some(false),
            linger: Some(30),
        };
        assert!(apply_env_set(&mut cfg, &same).is_empty());
        let runtime = EnvChanges { runtime: Some("keainie-wine-cx26.3.0-k2"), ..Default::default() };
        assert_eq!(apply_env_set(&mut cfg, &runtime), vec!["runtime"]);
        assert_eq!(cfg.runtime, "keainie-wine-cx26.3.0-k2");
        let graphics = EnvChanges { graphics: Some(GraphicsBackend::Wined3d), ..Default::default() };
        assert_eq!(apply_env_set(&mut cfg, &graphics), vec!["graphics"]);
        assert_eq!(cfg.graphics, GraphicsBackend::Wined3d);
        assert_eq!(
            apply_env_set(&mut cfg, &EnvChanges { avx: Some(true), ..Default::default() }),
            vec!["advertise_avx"]
        );
        assert!(cfg.advertise_avx);
        // DPI 只改想要的值，写进环境的事留给下次启动前（dpi_applied 不动）
        let applied = cfg.dpi_applied;
        assert_eq!(apply_env_set(&mut cfg, &EnvChanges { dpi: Some(144), ..Default::default() }), vec!["dpi"]);
        assert_eq!((cfg.dpi, cfg.dpi_applied), (144, applied));
        // Retina 也一样：只改配置
        let applied = cfg.retina_applied;
        let display = EnvChanges { retina: Some(false), dpi: Some(96), ..Default::default() };
        assert_eq!(apply_env_set(&mut cfg, &display), vec!["retina", "dpi"]);
        assert_eq!((cfg.retina, cfg.retina_applied), (false, applied));
        // 外壳也是
        assert_eq!(apply_env_set(&mut cfg, &EnvChanges { shell: Some(true), ..Default::default() }), vec!["shell"]);
        assert!(cfg.shell && !cfg.shell_applied);
        // 手柄的原样模式也是（ADR 0086）
        assert_eq!(
            apply_env_set(&mut cfg, &EnvChanges { gamepad_raw: Some(true), ..Default::default() }),
            vec!["gamepad"]
        );
        assert!(cfg.gamepad_raw);
        assert_eq!(EnvArgs::parse(&["--gamepad", "raw"], false).unwrap().changes.gamepad_raw, Some(true));
        assert_eq!(EnvArgs::parse(&["--gamepad", "xinput"], false).unwrap().changes.gamepad_raw, Some(false));
        assert!(EnvArgs::parse(&["--gamepad", "ps"], false).is_err());
        assert!(EnvChanges::default().is_empty());
        // 会话留几秒（ADR 0210）：默认 30，同样的值不算改
        assert_eq!(apply_env_set(&mut cfg, &EnvChanges { linger: Some(30), ..Default::default() }), Vec::<&str>::new());
        assert_eq!(apply_env_set(&mut cfg, &EnvChanges { linger: Some(0), ..Default::default() }), vec!["linger"]);
        assert_eq!(cfg.linger, 0);
        assert_eq!(EnvArgs::parse(&["--linger", "0"], false).unwrap().changes.linger, Some(0));
        assert!(!EnvChanges { linger: Some(0), ..Default::default() }.is_empty());
        for bad in [&["--linger", "601"][..], &["--linger", "-1"], &["--linger"]] {
            assert!(EnvArgs::parse(bad, false).is_err(), "{bad:?}");
        }
        // 新建环境时不收这一项：先用默认，要改再 env set
        assert!(EnvArgs::parse(&["--linger", "0"], true).is_err());
    }
}
