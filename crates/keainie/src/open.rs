//! `keainie open <程序>`：给一个 exe，自动选环境和图形后端，第一次用时自动装运行时和 DXMT，然后运行
//! （B50a，ADR 0047）。以后双击 exe（Keainie.app）背后就是这个命令。
//!
//! 选环境：程序就在某个环境里的，用那个环境；以前用 open 打开过的，用当时新建的环境；
//! 都不是的（下载的安装程序、Mac 上的绿色版游戏）新建一个环境，名字取产品名，一个程序一个环境。

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use keainie_core::pe::{self, Exe, Inspection};
use keainie_core::{env, EnvConfig, GraphicsBackend, Home, Runtime};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Plan {
    /// 程序在 Mac 上的完整路径。
    pub program: PathBuf,
    pub env: String,
    /// existing：用已有的环境；create：要新建；created：刚新建好。
    pub env_state: &'static str,
    /// inside-env：程序就在这个环境里；opened-before：以前用 open 打开过；new：新程序。
    pub reason: &'static str,
    pub runtime: String,
    pub graphics: GraphicsBackend,
    /// 要先装的运行时（还没装默认运行时的时候）。
    pub install_runtime: Option<&'static str>,
    /// 要先装 DXMT（D3D10/11 走 Metal）。
    pub install_dxmt: bool,
    /// 给用户看的提醒。
    pub notes: Vec<String>,
    pub inspection: Inspection,
}

/// 看程序、选环境，不改任何东西。
pub fn plan(home: &Home, path: &Path) -> Result<Plan> {
    let program = path.canonicalize().with_context(|| format!("找不到 {}", path.display()))?;
    if !program.is_file() {
        bail!("{} 不是文件", program.display());
    }
    let ext = program.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    if ext.as_deref() != Some("exe") {
        bail!("现在只能打开 .exe 程序（{} 不是）", program.display());
    }
    let inspection = pe::inspect(&program)?;
    let pe = refuse(&inspection)?;
    let apis = &inspection.graphics_apis;
    let has = |api: &str| apis.contains(&api);
    // 只用 D3D12 的程序要 wined3d（DXMT 的 dxgi 和 Wine 的 D3D12 配不上，ADR 0042）；
    // 同时导入 D3D11 的，大多能在游戏设置里选 DirectX 11，按 auto 走 DXMT 更快。
    let d3d12_only = has("d3d12") && !has("d3d11") && !has("d3d10");
    let mut notes = Vec::new();
    if has("d3d12") {
        notes.push(
            "这个程序用 D3D12：现在只支持到功能级别 11_0，启动就要求 12_0 的游戏会报错".to_string()
                + if d3d12_only {
                    ""
                } else {
                    "；它也能用 D3D11，游戏设置里有 DirectX 11 的话选它更稳"
                },
        );
    }
    if !pe.gui() {
        notes.push("这是命令行程序：没有窗口，输出写在日志里".into());
    }
    if inspection.uninstaller {
        notes.push("看名字是卸载程序：会把程序从这个环境里删掉".into());
    } else if let Some(kind) = pe.installer {
        notes.push(format!("这是安装程序（{}）：程序会装进这个环境", installer_name(kind)));
    } else if inspection.named_like_installer {
        notes.push("看名字是安装程序：程序会装进这个环境".into());
    }

    let found = env_containing(home, &program).map(|cfg| (cfg, "inside-env")).or_else(|| {
        env::list(home).0.into_iter().find(|c| c.opened_from.as_deref() == Some(&program)).map(|c| (c, "opened-before"))
    });
    let host = keainie_core::HostInfo::probe(home.root());
    let dxmt_installed = keainie_wine::components::installed_dxmt(home).is_some();
    let plan = match found {
        Some((cfg, reason)) => {
            let rt = super::pick_runtime(home, Some(&cfg.runtime))?;
            let f = rt.info().features;
            if d3d12_only && cfg.graphics != GraphicsBackend::Wined3d {
                notes.push(format!(
                    "环境 {} 的图形后端是 {}，D3D12 要 wined3d：keainie env set {} --graphics wined3d",
                    cfg.name,
                    cfg.graphics.id(),
                    cfg.name
                ));
            }
            if pe.dotnet && !f.mono {
                notes.push(format!("这是 .NET 程序，运行时 {} 没带 Mono，可能打不开", cfg.runtime));
            }
            Plan {
                program,
                env_state: "existing",
                reason,
                runtime: cfg.runtime.clone(),
                graphics: cfg.graphics,
                install_runtime: None,
                install_dxmt: f.dxmt() && !dxmt_installed && cfg.graphics != GraphicsBackend::Wined3d,
                env: cfg.name,
                notes,
                inspection,
            }
        }
        None => {
            let runtime = keainie_wine::pins::DEFAULT;
            let installed = home.runtimes().join(runtime).join(keainie_core::runtime::MANIFEST_FILE).exists();
            if !installed && !host.rosetta {
                bail!("要先装 Rosetta 2：请用户本人在「终端」里运行 softwareupdate --install-rosetta（要同意苹果的许可协议）");
            }
            Plan {
                env: new_env_name(home, &inspection),
                program,
                env_state: "create",
                reason: "new",
                runtime: runtime.to_string(),
                graphics: if d3d12_only { GraphicsBackend::Wined3d } else { GraphicsBackend::Auto },
                install_runtime: (!installed).then_some(runtime),
                // 默认运行时支持 DXMT
                install_dxmt: !dxmt_installed && !d3d12_only,
                notes,
                inspection,
            }
        }
    };
    Ok(plan)
}

/// 准备好环境：装运行时和 DXMT、新建环境。`quiet` 时不打印下载进度（给 --json 用）。
pub fn prepare(home: &Home, plan: &mut Plan, quiet: bool) -> Result<()> {
    if let Some(id) = plan.install_runtime {
        let pin = keainie_wine::pins::find(id).context("默认运行时不在钉死的列表里")?;
        if !quiet {
            println!("第一次使用，先装运行时 {id}（约 {} MB）……", keainie_wine::pins::download_bytes(pin) >> 20);
        }
        keainie_wine::install::install(home, pin, quiet)?;
        plan.install_runtime = None;
    }
    if plan.install_dxmt {
        let pin = keainie_wine::components::find(keainie_wine::components::DXMT).context("DXMT 不在钉死的列表里")?;
        if !quiet {
            println!("先装 DXMT（D3D10/11 走 Metal，约 {} MB）……", pin.size_bytes >> 20);
        }
        keainie_wine::components::install(home, pin, quiet)?;
        plan.install_dxmt = false;
    }
    if plan.env_state == "create" {
        if !quiet {
            println!("新建环境 {}（约 10 秒）……", plan.env);
        }
        let graphics = plan.graphics.id();
        super::create_env(home, &plan.env, &["--graphics", graphics], Some(plan.program.clone()))?;
        plan.env_state = "created";
    }
    Ok(())
}

pub fn print_plan(plan: &Plan) {
    println!("程序：{}（{}）", plan.program.display(), describe(&plan.inspection));
    let state = match plan.env_state {
        "create" => "新建",
        "created" => "刚建好",
        _ if plan.reason == "inside-env" => "程序装在这个环境里",
        _ => "以前打开过",
    };
    println!("环境：{}（{state}，运行时 {}，图形 {}）", plan.env, plan.runtime, plan.graphics.id());
    for n in &plan.notes {
        println!("！{n}");
    }
}

/// 一句话说明程序：架构、窗口还是命令行、产品名、图形接口。
pub fn describe(i: &Inspection) -> String {
    let Some(pe) = i.pe() else {
        return match i.exe {
            Exe::Ne => "16 位 Windows 程序".into(),
            Exe::Le => "LE/LX 格式（OS/2 或驱动）".into(),
            _ => "DOS 程序".into(),
        };
    };
    let bits = match pe.arch.as_str() {
        "i386" => "32 位",
        "x86_64" => "64 位",
        "arm64" => "ARM64",
        "arm" => "ARM",
        _ => "未知架构的",
    };
    let kind = if pe.dll {
        "DLL"
    } else if pe.gui() {
        "窗口程序"
    } else {
        "命令行程序"
    };
    // 中文和英文、数字之间留空格
    let gap = if bits.ends_with(|c: char| c.is_ascii_alphanumeric())
        || kind.starts_with(|c: char| c.is_ascii_alphanumeric())
    {
        " "
    } else {
        ""
    };
    let mut s = format!("{bits}{gap}{kind}");
    if pe.dotnet {
        s += "，.NET";
    }
    if let Some(p) = pe.product() {
        s += &format!("，{p}");
    }
    if !i.graphics_apis.is_empty() {
        s += &format!("，用 {}", i.graphics_apis.join("、"));
    }
    s
}

fn installer_name(kind: &str) -> &str {
    match kind {
        "inno" => "Inno Setup",
        "nsis" => "NSIS",
        "installshield" => "InstallShield",
        "wix-burn" => "WiX",
        other => other,
    }
}

/// 不能打开的程序：说清楚为什么。能打开时返回 PE 信息。
fn refuse(i: &Inspection) -> Result<&pe::PeInfo> {
    let Some(pe) = i.pe() else {
        bail!(
            "这是 {}。Mac 上的 Wine 只能运行 32 位和 64 位的 Windows 程序；DOS 游戏可以用 DOSBox 这类模拟器",
            describe(i)
        );
    };
    if pe.dll {
        bail!("这是 DLL（给别的程序用的库），不能单独运行");
    }
    match pe.arch.as_str() {
        "i386" | "x86_64" => {}
        "arm64" | "arm" => bail!("这是 ARM 版的 Windows 程序，现在只能运行 x86 和 x64 程序；找一下这个程序的 x64 版"),
        other => bail!("不认识这个程序的 CPU 架构（{other}）"),
    }
    if !i.anti_cheat.is_empty() {
        bail!(
            "这个游戏带 {} 反作弊，现在不支持：反作弊程序不认 Wine，进不了游戏，还可能被当成作弊封号",
            i.anti_cheat.join("、")
        );
    }
    Ok(pe)
}

/// 程序在哪个环境的目录里。
fn env_containing(home: &Home, program: &Path) -> Option<EnvConfig> {
    let root = home.envs().canonicalize().ok()?;
    let name = program.strip_prefix(&root).ok()?.components().next()?.as_os_str().to_str()?.to_string();
    EnvConfig::load(&home.env_dir(&name).ok()?).ok()
}

/// 新环境的名字：产品名或文件名，去掉 setup、版本号这类词，只留字母、数字和 -；重名时加 -2、-3。
fn new_env_name(home: &Home, i: &Inspection) -> String {
    let product = i.pe().and_then(|p| p.product()).map(slug).filter(|s| !s.is_empty());
    let stem = i.path.file_stem().map(|s| slug(&s.to_string_lossy())).filter(|s| !s.is_empty());
    let base = product.or(stem).unwrap_or_else(|| "app".into());
    let taken = |n: &str| home.env_dir(n).map(|d| d.join(env::CONFIG_FILE).exists()).unwrap_or(true);
    if !taken(&base) {
        return base;
    }
    (2..1000)
        .map(|k| format!("{base}-{k}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| format!("{base}-{}", std::process::id()))
}

fn slug(s: &str) -> String {
    const DROP: &[&str] = &["setup", "installer", "install", "x64", "x86", "win64", "win32", "amd64", "64bit", "32bit"];
    let words: Vec<String> = s
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
        .map(|w| w.trim_matches('.').to_ascii_lowercase())
        .filter(|w| !w.is_empty())
        .map(|w| {
            // SteamSetup → steam
            ["setup", "installer", "install"]
                .iter()
                .find_map(|suf| w.strip_suffix(suf).filter(|r| !r.is_empty()).map(str::to_string))
                .unwrap_or(w)
        })
        .filter(|w| !DROP.contains(&w.as_str()) && !is_version(w))
        .collect();
    let mut out = words.join("-");
    out.truncate(40);
    out.trim_matches(|c| c == '-' || c == '.').to_string()
}

/// 1.2.3、v2.0.1 这样的版本号（至少有一个点）。
fn is_version(w: &str) -> bool {
    let w = w.strip_prefix('v').unwrap_or(w);
    w.contains('.') && w.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_names_come_from_the_product() {
        assert_eq!(slug("Steam"), "steam");
        assert_eq!(slug("SteamSetup"), "steam");
        assert_eq!(slug("MyGame-Setup-1.2.3"), "mygame");
        assert_eq!(slug("Portal 2"), "portal-2");
        assert_eq!(slug("GOG Galaxy Installer v2.0.75"), "gog-galaxy");
        // 文件名（去掉 .exe 以后）
        assert_eq!(slug("setup_witcher3_x64_4.04"), "witcher3");
        assert_eq!(slug("原神"), "");
        assert_eq!(slug("..hidden.."), "hidden");
        assert!(slug(&"a".repeat(100)).len() <= 40);
        // 结果都是合法的环境名
        for s in ["Steam", "Portal 2", "a b c", "x.y.z"] {
            keainie_core::paths::validate_name(&slug(s)).unwrap();
        }
    }
}
