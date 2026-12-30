//! Mac 上的启动器（B50d，ADR 0055）：把环境里的一个 Windows 程序做成 `~/Applications/Keainie/<名字>.app`，
//! 在启动台、聚焦搜索、Dock 里点一下就运行（背后是 `keainie run <环境> <程序>`）。
//!
//! App 里只有 Info.plist、图标和一个很短的 shell 脚本：脚本在后台启动 keainie 就退出，程序自己的窗口和 Dock 图标由 Wine 显示；
//! 启动失败时弹窗说明并给出日志位置。删掉启动器不影响环境和程序。只改我们自己建的启动器（Info.plist 里有 KeainieEnv）。

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use keainie_core::{winpath, EnvConfig, Home};
use serde::Serialize;

const MARKER: &str = "KeainieEnv";
const LSREGISTER: &str =
    "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

#[derive(Debug, Serialize)]
pub struct Launcher {
    pub name: String,
    pub env: String,
    pub program: String,
    /// 程序的参数（Steam 游戏是 `steam://rungameid/<appid>`）。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Steam 游戏的 appid：`steam sync` 建的才有（ADR 0069）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steam_app: Option<u32>,
    /// 从哪个快捷方式建的（环境里的 Windows 路径，ADR 0320）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    /// 快捷方式写的「起始位置」，没写的从程序自己的文件夹开始
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub app: PathBuf,
    pub icon: bool,
}

/// 启动器运行什么。
pub struct Target<'a> {
    pub env: &'a str,
    /// 程序的 Windows 路径（也可以是环境里的 Mac 路径）。
    pub program: &'a str,
    pub args: &'a [String],
    /// 图标从哪个程序、哪个 .ico 取（Mac 路径）；None 时用程序自己的。
    pub icon_from: Option<&'a Path>,
    /// 那个文件里的第几个图标，负的是资源编号
    pub icon_index: i32,
    pub steam_app: Option<u32>,
    pub shortcut: Option<&'a str>,
    pub folder: Option<&'a str>,
}

impl<'a> Target<'a> {
    pub fn program(env: &'a str, program: &'a str) -> Self {
        Target {
            env,
            program,
            args: &[],
            icon_from: None,
            icon_index: 0,
            steam_app: None,
            shortcut: None,
            folder: None,
        }
    }
}

/// 放启动器的文件夹：`~/Applications/Keainie`（启动台和聚焦搜索都会找这里）。
pub fn dir() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").with_context(|| tr!("launcher.no_home"))?;
    Ok(PathBuf::from(home).join("Applications/Keainie"))
}

/// 建（或者更新）一个启动器。`keainie` 是启动器里要调用的 keainie 程序。
pub fn create(home: &Home, folder: &Path, t: &Target, name: Option<&str>, keainie: &Path) -> Result<Launcher> {
    create_bundle(home, folder, t, name, keainie, true)
}

/// 安装后自动生成的入口不替换任何已有 App，包括 Keainie 自己建的。
pub fn create_new(home: &Home, folder: &Path, t: &Target, keainie: &Path) -> Result<Launcher> {
    create_bundle(home, folder, t, None, keainie, false)
}

fn create_bundle(
    home: &Home,
    folder: &Path,
    t: &Target,
    name: Option<&str>,
    keainie: &Path,
    update: bool,
) -> Result<Launcher> {
    let (env, program) = (t.env, t.program);
    let env_dir = home.env_dir(env)?;
    EnvConfig::load_with(&env_dir, &crate::texts::env_words()).with_context(|| tr!("launcher.no_env", env))?;
    let prefix = EnvConfig::prefix_dir(&env_dir);
    let mac = winpath::to_mac(&prefix, program).unwrap_or_else(|| PathBuf::from(program));
    if !mac.is_file() {
        bail!(tr!("launcher.program_not_found", env, program));
    }
    let name = match name {
        Some(n) if update && is_there(folder, n) => n.to_string(),
        name => {
            let name = name.map_or_else(|| default_name(&mac), |n| n.trim().to_string());
            check_name(&name)?;
            name
        }
    };
    let app = folder.join(format!("{name}.app"));
    keainie_core::paths::check_managed_path(folder, &app.join("Contents/Info.plist"))?;
    if std::fs::symlink_metadata(&app).is_ok() {
        if !update {
            bail!(tr!("launcher.app_exists", app.display()));
        }
        if read_marker(&app).is_none() {
            bail!(tr!("launcher.not_overwritten", app.display()));
        }
    }
    std::fs::create_dir_all(folder).with_context(|| tr!("launcher.create_folder_failed", folder.display()))?;
    // 只清理由本次调用新建的临时目录。用户已有的同名目录、其它进程正在建的 App 都保留。
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let staging = folder.join(format!(".keainie-launcher-{}-{stamp}.new", std::process::id()));
    std::fs::create_dir(&staging).with_context(|| tr!("launcher.create_staging_failed", staging.display()))?;
    let build = || -> Result<bool> {
        let contents = staging.join("Contents");
        std::fs::create_dir_all(contents.join("MacOS"))?;
        std::fs::create_dir_all(contents.join("Resources"))?;
        let icon = {
            let resources = contents.join("Resources");
            // 快捷方式说的图标取不出来（文件没了、格式不认得）就用程序自己的
            t.icon_from.is_some_and(|from| make_icon(from, t.icon_index, &resources).is_ok())
                || make_icon(&mac, 0, &resources).is_ok()
        };
        std::fs::write(contents.join("Info.plist"), info_plist(&name, t, icon))?;
        let script = contents.join("MacOS/launch");
        std::fs::write(&script, launch_script(home, t, keainie))?;
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        if update {
            if app.exists() {
                if read_marker(&app).is_none() {
                    bail!(tr!("launcher.app_exists", app.display()));
                }
                std::fs::remove_dir_all(&app).with_context(|| tr!("launcher.replace_failed", app.display()))?;
            }
        } else {
            std::fs::create_dir(&app).with_context(|| tr!("launcher.exclusive_create_failed", app.display()))?;
        }
        if let Err(e) = std::fs::rename(&staging, &app) {
            if !update {
                let _ = std::fs::remove_dir(&app);
            }
            return Err(e.into());
        }
        Ok(icon)
    };
    let icon = build().inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&staging);
    })?;
    // 让启动台、聚焦搜索马上看到（失败不要紧，系统过一会儿也会发现）
    if !cfg!(test) {
        let _ = Command::new(LSREGISTER).arg("-f").arg(&app).output();
    }
    Ok(Launcher {
        name,
        env: env.to_string(),
        program: program.to_string(),
        args: t.args.to_vec(),
        steam_app: t.steam_app,
        shortcut: t.shortcut.map(str::to_string),
        folder: t.folder.map(str::to_string),
        app,
        icon,
    })
}

/// 文件夹里 Keainie 建的启动器。
pub fn list(folder: &Path) -> Vec<Launcher> {
    // 内部逐个查找仍保留能读到的那些。显式列清单和更新才要求读全。
    let Ok(rd) = std::fs::read_dir(folder) else { return Vec::new() };
    launchers(rd.flatten())
}

/// ADR 0395：只有还没建过目录才算空。给人看的清单和更新命令都要区分读失败。
pub fn try_list(folder: &Path) -> Result<Vec<Launcher>> {
    use std::io::ErrorKind::NotFound;
    let rd = match std::fs::read_dir(folder) {
        Ok(rd) => rd,
        Err(e) if e.kind() == NotFound && folder.symlink_metadata().is_err_and(|err| err.kind() == NotFound) => {
            return Ok(Vec::new())
        }
        Err(e) => return Err(e).with_context(|| folder.display().to_string()),
    };
    let entries = rd.collect::<std::io::Result<Vec<_>>>().with_context(|| folder.display().to_string())?;
    Ok(launchers(entries.into_iter()))
}

fn launchers(entries: impl Iterator<Item = std::fs::DirEntry>) -> Vec<Launcher> {
    let mut out: Vec<Launcher> = entries
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .filter_map(|app| {
            let m = read_marker(&app)?;
            let name = app.file_stem()?.to_string_lossy().into_owned();
            let icon = app.join("Contents/Resources/icon.icns").is_file();
            Some(Launcher {
                name,
                env: m.env,
                program: m.program,
                args: m.args,
                steam_app: m.steam_app,
                shortcut: m.shortcut,
                folder: m.folder,
                app,
                icon,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// 重写文件夹里每个 Keainie 建的启动器的脚本：换成现在这个 keainie 的位置、加上新功能（比如按住 Option 先看设置，
/// ADR 0077）。Info.plist、图标、名字都不动，别的 App 不碰。安装或更新 Keainie 后运行（scripts/install.sh）。
/// 返回更新了的启动器名字。
pub fn update(home: &Home, folder: &Path, keainie: &Path) -> Result<Vec<String>> {
    let mut done = Vec::new();
    for l in try_list(folder)? {
        // 更新从旧 App 的标记取环境名，沿用新建启动器时的校验。
        if keainie_core::paths::validate_name(&l.env).is_err() {
            continue;
        }
        let folder = l.folder.as_deref();
        let t = Target { args: &l.args, steam_app: l.steam_app, folder, ..Target::program(&l.env, &l.program) };
        let script = l.app.join("Contents/MacOS/launch");
        // 先写到旁边再换上去，写到一半出错不会留下半个脚本
        let tmp = l.app.join("Contents/MacOS/.launch.new");
        std::fs::write(&tmp, launch_script(home, &t, keainie))?;
        std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        std::fs::rename(&tmp, &script).with_context(|| tr!("launcher.update_failed", script.display()))?;
        done.push(l.name);
    }
    Ok(done)
}

/// 把启动器移到废纸篓（只动 Keainie 建的）。返回它在废纸篓里的位置。
/// 用系统自带的 `/usr/bin/trash`（和 `env delete` 一样，ADR 0024）：重名由系统处理，访达里能「放回原处」；
/// 没有「完全磁盘访问权限」时也能用（实测，ADR 0056）。
pub fn delete(folder: &Path, name: &str) -> Result<PathBuf> {
    if !is_there(folder, name) {
        check_name(name)?;
    }
    let app = folder.join(format!("{name}.app"));
    keainie_core::paths::check_managed_path(folder, &app.join("Contents/Info.plist"))?;
    if !app.exists() {
        bail!(tr!("launcher.not_found", name));
    }
    if read_marker(&app).is_none() {
        bail!(tr!("launcher.not_removed", app.display()));
    }
    // 单元测试不碰用户的废纸篓：直接删掉临时目录里的测试 App
    if cfg!(test) {
        std::fs::remove_dir_all(&app)?;
        return Ok(app);
    }
    // 先取消登记：移走以后原来的路径就不存在了，再取消不起作用
    let _ = Command::new(LSREGISTER).arg("-u").arg(&app).output();
    let out = Command::new("/usr/bin/trash")
        .arg("-v")
        .arg(&app)
        .output()
        .with_context(|| tr!("launcher.trash_run_failed"))?;
    if !out.status.success() {
        bail!(tr!("launcher.trash_failed", app.display(), out.status, String::from_utf8_lossy(&out.stderr).trim()));
    }
    let home = std::env::var_os("HOME").with_context(|| tr!("launcher.no_home"))?;
    Ok(trash_dest(&String::from_utf8_lossy(&out.stdout))
        .unwrap_or_else(|| PathBuf::from(home).join(".Trash").join(format!("{name}.app"))))
}

/// 环境要移走了：它里面程序坞的壳（底座摆的，`dock-1/<程序>/<名字>.app`）也从系统的登记里撤掉，
/// 不然「打开方式」、聚焦搜索里会留着点不开的。要在移走以前，移走以后原来的路径认不出来
pub fn forget_shells(prefix: &Path) {
    let shells = shells_in(prefix);
    if !shells.is_empty() {
        let _ = Command::new(LSREGISTER).arg("-u").args(shells).output();
    }
}

fn shells_in(prefix: &Path) -> Vec<PathBuf> {
    let inside = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let shells = inside(prefix.join("dock-1")).flat_map(inside);
    shells.filter(|path| path.extension().is_some_and(|kind| kind == "app") && path.is_dir()).collect()
}

/// `trash -v` 的输出 `# Moved "<原路径>" to "<废纸篓里的路径>"` 里的后一个路径。
fn trash_dest(stdout: &str) -> Option<PathBuf> {
    let line = stdout.lines().rev().find(|l| l.contains(" to \""))?;
    let (_, rest) = line.rsplit_once(" to \"")?;
    Some(PathBuf::from(rest.trim_end().strip_suffix('"')?))
}

/// 启动器的名字：程序的产品名，没有就用文件名。
fn default_name(program: &Path) -> String {
    let product = keainie_core::pe::read(program).ok().and_then(|e| match e {
        keainie_core::pe::Exe::Pe(p) => p.product().map(str::to_string),
        _ => None,
    });
    product
        .filter(|p| check_name(p).is_ok())
        .or_else(|| program.file_stem().map(|s| s.to_string_lossy().into_owned()))
        // 启动器的文件名，不跟着换语言改名
        .unwrap_or_else(|| "Windows 程序".into()) // 不是界面文字
}

/// 把游戏名之类改成能用的启动器名字：「A: B」写成「A - B」，/ 和 : 换成全角，去掉控制字符和开头的点，最长 64 个字。
pub fn safe_name(s: &str) -> String {
    let s = s.replace(": ", " - ").replace('/', "／").replace(':', "：");
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    let s: String = s.trim().trim_start_matches('.').trim().chars().take(64).collect();
    if s.is_empty() {
        "Windows 程序".into() // 不是界面文字
    } else {
        s
    }
}

/// 文件夹里有我们建的叫这个的：用户在访达里改成了什么名字都认（访达里写的斜杠，盘上是冒号，[`check_name`] 不让新起的名字里有）
fn is_there(folder: &Path, name: &str) -> bool {
    list(folder).iter().any(|launcher| launcher.name == name)
}

/// 名字会变成文件名：不能有 / 和 :，不能以 . 开头，不能太长，不能有控制字符。
pub fn check_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.starts_with('.')
        || name.chars().count() > 64
        || name.chars().any(|c| c == '/' || c == ':' || c.is_control())
    {
        bail!(tr!("launcher.invalid_name", name));
    }
    Ok(())
}

struct Marker {
    env: String,
    program: String,
    args: Vec<String>,
    steam_app: Option<u32>,
    shortcut: Option<String>,
    folder: Option<String>,
}

/// Info.plist 里的环境、程序和参数（我们建的启动器才有）。
fn read_marker(app: &Path) -> Option<Marker> {
    let text = std::fs::read_to_string(app.join("Contents/Info.plist")).ok()?;
    let after = |key: &str| text.split(&format!("<key>{key}</key>")).nth(1);
    let value = |key: &str| {
        let v = after(key)?.split("<string>").nth(1)?.split("</string>").next()?;
        Some(xml_unescape(v))
    };
    let args = after("KeainieArgs")
        .and_then(|a| a.split("</array>").next())
        .map(|a| a.split("<string>").skip(1).filter_map(|s| s.split("</string>").next()).map(xml_unescape).collect())
        .unwrap_or_default();
    Some(Marker {
        env: value(MARKER)?,
        program: value("KeainieProgram")?,
        args,
        steam_app: value("KeainieSteamApp").and_then(|v| v.parse().ok()),
        shortcut: value("KeainieShortcut"),
        folder: value("KeainieFolder"),
    })
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}

fn info_plist(name: &str, t: &Target, icon: bool) -> String {
    let (env, program) = (t.env, t.program);
    // 包 ID 只能用字母、数字、- 和 .；同一个环境里不同程序（和参数，比如不同的 Steam 游戏）用哈希区分。
    // 没有参数时和以前一样，已经建好的启动器包 ID 不变。
    let mut key = format!("{env}\n{program}");
    for a in t.args {
        key.push('\n');
        key.push_str(a);
    }
    let id = format!("io.github.lexzeon.keainie.launcher.{}.{:016x}", env.replace('_', "-"), fnv1a(key.as_bytes()));
    let icon_key = if icon { "\t<key>CFBundleIconFile</key>\n\t<string>icon</string>\n" } else { "" };
    let mut extra = String::new();
    if !t.args.is_empty() {
        extra.push_str("\t<key>KeainieArgs</key>\n\t<array>\n");
        for a in t.args {
            extra.push_str(&format!("\t\t<string>{}</string>\n", xml_escape(a)));
        }
        extra.push_str("\t</array>\n");
    }
    if let Some(id) = t.steam_app {
        extra.push_str(&format!("\t<key>KeainieSteamApp</key>\n\t<string>{id}</string>\n"));
    }
    for (key, value) in [("KeainieShortcut", t.shortcut), ("KeainieFolder", t.folder)] {
        if let Some(value) = value {
            extra.push_str(&format!("\t<key>{key}</key>\n\t<string>{}</string>\n", xml_escape(value)));
        }
    }
    // 访达「显示简介」里的说明：生成、更新时用当时的语言，换语言不重写已有的
    let about = if t.steam_app.is_some() { tr!("launcher.info_steam", env) } else { tr!("launcher.info", env) };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleIdentifier</key>
	<string>{id}</string>
	<key>CFBundleName</key>
	<string>{name}</string>
	<key>CFBundleDisplayName</key>
	<string>{name}</string>
	<key>CFBundleExecutable</key>
	<string>launch</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>1.0</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>LSMinimumSystemVersion</key>
	<string>15.0</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.games</string>
	<!-- 脚本启动 keainie 后马上退出，程序的窗口和 Dock 图标由 Wine 显示：这个 App 自己不在 Dock 里占位置 -->
	<key>LSUIElement</key>
	<true/>
{icon_key}	<key>NSHumanReadableCopyright</key>
	<string>{about}</string>
	<key>{MARKER}</key>
	<string>{env_x}</string>
	<key>KeainieProgram</key>
	<string>{program_x}</string>
{extra}</dict>
</plist>
"#,
        name = xml_escape(name),
        env_x = xml_escape(env),
        program_x = xml_escape(program),
        about = xml_escape(&about),
    )
}

/// 单引号包起来给 sh 用（里面的单引号写成 '\''）。
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn launch_script(home: &Home, t: &Target, keainie: &Path) -> String {
    let (env, program) = (t.env, t.program);
    let log = home.logs().join(format!("launcher-{env}.log"));
    // 程序的参数放在 -- 后面，原样交给程序（ADR 0078）
    let mut args: String = t.args.iter().map(|a| format!(" {}", sh_quote(a))).collect();
    if !args.is_empty() {
        args.insert_str(0, " --");
    }
    // 弹窗的字：生成、更新时用当时的语言。每句单独用单引号包起来，译文里有什么字都不会被 sh 当成别的；
    // 日志路径那一句拆成路径前、后两段，中间接上 "$log"
    const AT: &str = "\u{1}log\u{1}";
    let log_line = tr!("launcher.log_path", AT);
    let (log_before, log_after) = log_line.split_once(AT).unwrap_or((&log_line, ""));
    format!(
        r#"#!/bin/sh
# Keainie 生成的启动器（ADR 0055）
# 删掉这个 App 不影响环境和程序。
export KEAINIE_HOME={home}
K={keainie}
[ -x "$K" ] || K="$HOME/Applications/Keainie.app/Contents/Helpers/keainie"
[ -x "$K" ] || K=/Applications/Keainie.app/Contents/Helpers/keainie
alert() {{
    /usr/bin/osascript -e 'use scripting additions
    on run argv
        set doneTitle to item 3 of argv
        set copyTitle to item 4 of argv
        set reportLine to item 5 of argv
        set helpTitle to item 6 of argv
        if reportLine is "" or copyTitle is doneTitle then
            if helpTitle is doneTitle then
                display alert (item 1 of argv) message (item 2 of argv) as critical buttons {{doneTitle}} default button 1
            else
                set answer to display alert (item 1 of argv) message (item 2 of argv) as critical buttons {{helpTitle, doneTitle}} default button 2
                if button returned of answer is helpTitle then open location "https://github.com/LexZeon/keainie#readme"
            end if
        else
            set answer to display alert (item 1 of argv) message (item 2 of argv) as critical buttons {{copyTitle, doneTitle}} default button 2
            if button returned of answer is copyTitle then set the clipboard to reportLine
        end if
    end run' "$1" "$2" {close} {copy} "${{3:-}}" {help} >/dev/null 2>&1 ||
        /usr/bin/osascript -e 'on run argv' -e 'display alert (item 1 of argv) message (item 2 of argv) as critical' -e 'end run' "$1" "$2" >/dev/null 2>&1
}}
if [ ! -x "$K" ]; then
    alert {cli_missing} {cli_missing_info}
    exit 1
fi
# 按住 Option 双击：先请 Keainie.app 打开这个启动器的启动设置，用户点「启动」后它再打开这个启动器（ADR 0077）。
# 旧版 keainie 没有这个命令、没装 Keainie.app 时照常启动
app=${{0%/Contents/MacOS/*}}
if "$K" launcher option-held 2>/dev/null; then
    /usr/bin/open -b io.github.lexzeon.keainie "$app" && exit 0
fi
log={log}
# 日志都写不了就不会启动，不拿上回的错误或诊断来显示。
if ! mkdir -p "$KEAINIE_HOME/logs" || ! ( : >>"$log" ); then
    alert {launch_failed} {check}
    exit 1
fi
# 后台作业单独一个进程组：这个脚本退出以后，程序不跟着被结束
set -m
( "$K" run --from-icon{folder} {env_q} {program_q}{args} >"$log" 2>&1 || {{
    # ADR 0395：只接受本次构建的固定前缀和短退出码，不复制日志正文。
    prefix={prefix}
    line=$(tail -c 160 "$log" | tail -n 1)
    summary=
    case "$line" in
        "$prefix"-|"$prefix"[0-9]|"$prefix"[0-9][0-9]|"$prefix"1[0-9][0-9]|"$prefix"2[0-4][0-9]|"$prefix"25[0-5]) summary=$line ;;
    esac
    alert {launch_failed} "$(tail -c 4096 "$log" | tail -n 2)

"{log_before}"$log"{log_after} "$summary"
}} ) </dev/null >/dev/null 2>&1 &
exit 0
"#,
        home = sh_quote(&home.root().to_string_lossy()),
        keainie = sh_quote(&keainie.to_string_lossy()),
        log = sh_quote(&log.to_string_lossy()),
        folder = t.folder.map(|f| format!(" --in {}", sh_quote(f))).unwrap_or_default(),
        env_q = sh_quote(env),
        program_q = sh_quote(program),
        cli_missing = sh_quote(&tr!("launcher.cli_missing")),
        cli_missing_info = sh_quote(&tr!("launcher.cli_missing_info")),
        check = sh_quote(&tr!("recovery.check")),
        help = sh_quote(&tr!("recovery.help")),
        close = sh_quote(&tr!("recovery.close")),
        copy = sh_quote(&tr!("recovery.copy")),
        prefix = sh_quote(&crate::recovery::summary_prefix()),
        launch_failed = sh_quote(&tr!("launcher.launch_failed")),
        log_before = sh_quote(log_before),
        log_after = sh_quote(log_after),
    )
}

/// `program`（exe、dll、.ico）的第 `index` 个图标做成 `icon.icns`：从里面取 .ico，用系统自带的 sips 转成 256×256 的 PNG，再转成 icns。
fn make_icon(program: &Path, index: i32, resources: &Path) -> Result<()> {
    let ico = keainie_core::pe::icon_at(program, index)?.with_context(|| tr!("launcher.no_icon"))?;
    let (ico_path, png, icns) = (resources.join("icon.ico"), resources.join("icon.png"), resources.join("icon.icns"));
    std::fs::write(&ico_path, ico)?;
    // sips 出错时退出码有时也是 0：每一步都看输出文件在不在
    let sips = |args: &[&std::ffi::OsStr], out: &Path| -> Result<()> {
        let r = Command::new("/usr/bin/sips").args(args).output().with_context(|| tr!("launcher.sips_run_failed"))?;
        if !r.status.success() || !out.is_file() {
            bail!(tr!("launcher.sips_failed", String::from_utf8_lossy(&r.stderr).trim()));
        }
        Ok(())
    };
    let os = |s: &'static str| std::ffi::OsStr::new(s);
    let r = sips(&[os("-s"), os("format"), os("png"), ico_path.as_os_str(), os("--out"), png.as_os_str()], &png)
        .and_then(|_| sips(&[os("-z"), os("256"), os("256"), png.as_os_str()], &png))
        .and_then(|_| {
            sips(&[os("-s"), os("format"), os("icns"), png.as_os_str(), os("--out"), icns.as_os_str()], &icns)
        });
    let _ = std::fs::remove_file(&ico_path);
    let _ = std::fs::remove_file(&png);
    r
}

/// FNV-1a 64 位哈希（只用来给包 ID 起个稳定的后缀）。
fn fnv1a(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| (h ^ u64::from(x)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_shells_of_an_environment_are_found() {
        let prefix = std::env::temp_dir().join(format!("keainie-shells-in-{}", std::process::id()));
        assert!(shells_in(&prefix).is_empty(), "没有壳的环境");
        let shell = prefix.join("dock-1/0123456789abcdef/PuTTY.app");
        std::fs::create_dir_all(shell.join("Contents")).unwrap();
        std::fs::create_dir_all(prefix.join("dock-1/0123456789abcdef/1-2-3/PuTTY.app")).unwrap();
        std::fs::write(prefix.join("dock-1/lock"), b"").unwrap();
        std::os::unix::fs::symlink("/nowhere", prefix.join("dock-1/runtime")).unwrap();
        assert_eq!(shells_in(&prefix), [shell]);
        std::fs::remove_dir_all(&prefix).unwrap();
    }

    #[test]
    fn names_and_quoting() {
        for ok in ["Steam（Windows）", "Portal 2", "原神", "a.b"] {
            check_name(ok).unwrap();
        }
        for bad in ["", ".hidden", "a/b", "a:b", "a\nb", &"x".repeat(65)] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(sh_quote(r"C:\Program Files\it's.exe"), r"'C:\Program Files\it'\''s.exe'");
        assert_eq!(xml_unescape(&xml_escape(r#"a & <b> "c""#)), r#"a & <b> "c""#);
        assert_eq!(
            trash_dest("# Moved \"/Users/a/Applications/Keainie/X to Y.app\" to \"/Users/a/.Trash/X to Y 2.app\"\n"),
            Some(PathBuf::from("/Users/a/.Trash/X to Y 2.app"))
        );
        assert_eq!(trash_dest(""), None);
        assert_eq!(safe_name("Half-Life 2: Episode One"), "Half-Life 2 - Episode One");
        assert_eq!(safe_name(" .A/B:C\n"), "A／B：C");
        assert_eq!(safe_name("..."), "Windows 程序");
        for n in ["Half-Life 2: Episode One", " .A/B:C\n", &"长".repeat(80)] {
            check_name(&safe_name(n)).unwrap();
        }
    }

    #[test]
    fn cleanup_refuses_redirected_launcher() {
        let folder = std::env::temp_dir().join(format!("keainie-delete-launcher-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink("missing", folder.join("Demo.app")).unwrap();
        assert!(delete(&folder, "Demo").unwrap_err().to_string().contains("符号链接"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn generated_script_keeps_metadata_out_of_comments() {
        let t = Target::program("game", "Sample Name.exe");
        let script = launch_script(&Home::at("/temporary"), &t, Path::new("/tool"));
        assert!(script.lines().filter(|line| line.starts_with('#')).all(|line| !line.contains(t.program)));
    }

    #[test]
    fn updating_an_invalid_environment_keeps_the_previous_script() {
        let tmp = std::env::temp_dir().join(format!("keainie-update-name-{}", std::process::id()));
        let contents = tmp.join("演示.app/Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        let script = contents.join("MacOS/launch");
        std::fs::write(&script, "old").unwrap();
        let marker = info_plist("演示", &Target::program("two words", "sample.exe"), false);
        std::fs::write(contents.join("Info.plist"), marker).unwrap();
        assert!(update(&Home::at(tmp.join("data")), &tmp, Path::new("/tool")).unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(script).unwrap(), "old");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn generated_script_passes_literal_arguments() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};

        let tmp = std::env::temp_dir().join(format!("keainie-literal-{}", std::process::id()));
        std::fs::create_dir(&tmp).unwrap();
        let home = Home::at(tmp.join("目录 ' \" ($)"));
        let k = tmp.join("工具 ' \" $");
        let app = tmp.join("演示 ' \" $.app/Contents/MacOS");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(
            &k,
            r#"#!/bin/sh
[ "$1" = run ] || exit 1
printf '%s\0' "$KEAINIE_HOME" "$@" > "$KEAINIE_HOME/result.tmp" &&
    mv "$KEAINIE_HOME/result.tmp" "$KEAINIE_HOME/result"
"#,
        )
        .unwrap();
        std::fs::set_permissions(&k, std::fs::Permissions::from_mode(0o700)).unwrap();
        let args = vec!["".into(), "两 行\n之间".into(), "单'双\"括号() $ 和反引号\u{60}".into()];
        let target = Target { args: &args, ..Target::program("sample", r#"C:\演示 ' " ($)\Game.exe"#) };
        let script = app.join("launch");
        std::fs::write(&script, launch_script(&home, &target, &k)).unwrap();
        let shell = || {
            let mut sh = Command::new("/bin/sh");
            sh.env_clear().env("HOME", &tmp).env("PATH", "/bin:/usr/bin");
            sh
        };
        assert!(shell().arg("-n").arg(&script).status().unwrap().success());
        assert!(shell().arg(&script).status().unwrap().success());
        // 启动器在后台调用接收程序，由它原子地写完结果。
        let result = home.root().join("result");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !result.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let bytes = std::fs::read(result).unwrap();
        let mut expected = vec![home.root().to_str().unwrap(), "run", "--from-icon", target.env, target.program, "--"];
        expected.extend(args.iter().map(String::as_str));
        assert_eq!(bytes, (expected.join("\0") + "\0").as_bytes());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    /// 启动失败的弹窗：标题、日志路径那一句照当前语言，路径接在译文中间也不会被 sh 当成别的（弹窗换成写文件）
    #[test]
    fn failure_alert_uses_the_language_file() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};

        let tmp = std::env::temp_dir().join(format!("keainie-alert-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir(&tmp).unwrap();
        let home = Home::at(tmp.join("数据 ' \" $"));
        let k = tmp.join("keainie");
        std::fs::write(&k, "#!/bin/sh\necho boom\nexit 3\n").unwrap();
        std::fs::set_permissions(&k, std::fs::Permissions::from_mode(0o700)).unwrap();
        let target = Target::program("sample", "Game.exe");
        let real = launch_script(&home, &target, &k);
        let (_, after) = real.split_once("alert() {").unwrap();
        let (shown, _) = after.split_once("\n}").unwrap();
        assert!(shown.contains("set the clipboard to reportLine"));
        assert_eq!(shown.matches("/usr/bin/osascript").count(), 2);
        let script = tmp.join("launch");
        // 不调系统服务。用文件记录交给弹窗和剪贴板的三个参数。
        let replacement = r#"
    printf '%s\0' "$1" "$2" "${3:-}" > "$KEAINIE_HOME/alert.tmp"
    mv "$KEAINIE_HOME/alert.tmp" "$KEAINIE_HOME/alert""#;
        let simulated = real.replace(shown, replacement);
        assert!(!simulated.contains("/usr/bin/osascript"));
        std::fs::write(&script, simulated).unwrap();
        let mut sh = Command::new("/bin/sh");
        sh.env_clear().env("HOME", &tmp).env("PATH", "/bin:/usr/bin");
        sh.arg(&script);
        let alert = home.root().join("alert");
        let line = format!("{}78", crate::recovery::summary_prefix());
        let fake = format!("{line} /Users/秘密");
        for (output, copied) in [("boom", ""), (&line, line.as_str()), (&fake, "")] {
            std::fs::write(&k, format!("#!/bin/sh\necho '{}'\nexit 3\n", output)).unwrap();
            assert!(sh.status().unwrap().success());
            let deadline = Instant::now() + Duration::from_secs(5);
            while !alert.exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            let log = home.logs().join("launcher-sample.log");
            let want = format!(
                "{}\0{output}\n\n{}\0{copied}\0",
                tr!("launcher.launch_failed"),
                tr!("launcher.log_path", log.display())
            );
            assert_eq!(std::fs::read_to_string(&alert).unwrap(), want);
            std::fs::remove_file(&alert).unwrap();
        }
        let plist = info_plist("演示", &Target { steam_app: Some(1), ..target }, false);
        assert!(plist.contains(&format!("<string>{}</string>", xml_escape(&tr!("launcher.info_steam", "sample")))));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn create_list_and_delete() {
        let root = std::env::temp_dir().join(format!("keainie-launcher-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = Home::at(root.join("home"));
        // 一个最小的环境：配置文件和程序
        let env_dir = home.env_dir("game").unwrap();
        std::fs::create_dir_all(&env_dir).unwrap();
        keainie_core::EnvConfig::new("game", "rt").unwrap().save(&env_dir).unwrap();
        let prefix = EnvConfig::prefix_dir(&env_dir);
        std::fs::create_dir_all(prefix.join("drive_c/G & G")).unwrap();
        std::fs::create_dir_all(prefix.join("dosdevices")).unwrap();
        std::os::unix::fs::symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
        std::fs::write(prefix.join("drive_c/G & G/game.exe"), b"MZ not really").unwrap();
        let folder = root.join("Applications/Keainie");
        let k = Path::new("/opt/keainie");

        let existing = folder.join(".My <Game>.app.new");
        std::fs::create_dir_all(&existing).unwrap();
        std::fs::write(existing.join("keep"), b"keep").unwrap();
        let t = |env, program| Target::program(env, program);
        assert!(create(&home, &folder, &t("game", r"C:\G & G\missing.exe"), None, k).is_err());
        assert!(create(&home, &folder, &t("nope", r"C:\G & G\game.exe"), None, k).is_err());
        let l = create(&home, &folder, &t("game", r"C:\G & G\game.exe"), Some("My <Game>"), k).unwrap();
        assert_eq!(l.app, folder.join("My <Game>.app"));
        assert!(!l.icon);
        assert_eq!(std::fs::read(existing.join("keep")).unwrap(), b"keep");
        let script = std::fs::read_to_string(l.app.join("Contents/MacOS/launch")).unwrap();
        assert!(script.contains(r#""$K" run --from-icon 'game' 'C:\G & G\game.exe'"#), "{script}");
        assert!(script.contains("K='/opt/keainie'"));
        // 按住 Option 双击：先请 Keainie.app 打开启动设置（ADR 0077）；旧版 keainie 没有这个命令就照常启动
        assert!(script.contains(r#"if "$K" launcher option-held 2>/dev/null; then"#), "{script}");
        assert!(script.contains(r#"/usr/bin/open -b io.github.lexzeon.keainie "$app" && exit 0"#), "{script}");
        // 能读回来；再建一次是更新
        let found = list(&folder);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].name.as_str(), found[0].env.as_str(), found[0].program.as_str()),
            ("My <Game>", "game", r"C:\G & G\game.exe")
        );
        create(&home, &folder, &t("game", r"C:\G & G\game.exe"), Some("My <Game>"), k).unwrap();
        assert_eq!(list(&folder).len(), 1);
        // 带参数、Steam appid 的启动器：参数写进脚本（加引号），能读回来；包 ID 和不带参数的不同
        let args = vec!["steam://rungameid/70".to_string(), "it's".to_string()];
        let steam = Target { args: &args, steam_app: Some(70), ..t("game", r"C:\G & G\game.exe") };
        let s = create(&home, &folder, &steam, Some("Half-Life"), k).unwrap();
        let script = std::fs::read_to_string(s.app.join("Contents/MacOS/launch")).unwrap();
        assert!(
            script.contains(r#""$K" run --from-icon 'game' 'C:\G & G\game.exe' -- 'steam://rungameid/70' 'it'\''s' >"#),
            "{script}"
        );
        let found = list(&folder);
        let hl = found.iter().find(|l| l.name == "Half-Life").unwrap();
        assert_eq!((hl.args.clone(), hl.steam_app), (args.clone(), Some(70)));
        let plist = |n: &str| std::fs::read_to_string(folder.join(format!("{n}.app/Contents/Info.plist"))).unwrap();
        let id = |p: String| p.split("<string>").nth(1).unwrap().split('<').next().unwrap().to_string();
        assert_ne!(id(plist("Half-Life")), id(plist("My <Game>")));
        assert!(plist("Half-Life").contains("通过 Windows 版 Steam 运行"));
        assert!(found.iter().find(|l| l.name == "My <Game>").unwrap().steam_app.is_none());
        // 不是我们建的同名 App 不覆盖、不删
        std::fs::create_dir_all(folder.join("Other.app/Contents")).unwrap();
        std::fs::write(folder.join("Other.app/Contents/Info.plist"), "<plist/>").unwrap();
        assert!(create(&home, &folder, &t("game", r"C:\G & G\game.exe"), Some("Other"), k).is_err());
        assert!(delete(&folder, "Other").is_err());
        assert_eq!(list(&folder).len(), 2);
        // 更新：只重写我们建的启动器的脚本（换成新的 keainie 位置、新的功能），Info.plist 和别的 App 不动
        let half = folder.join("Half-Life.app/Contents/MacOS/launch");
        std::fs::write(&half, "#!/bin/sh\nold\n").unwrap();
        let before = plist("Half-Life");
        let updated = update(&home, &folder, Path::new("/Applications/Keainie.app/Contents/Helpers/keainie")).unwrap();
        assert_eq!(updated, vec!["Half-Life".to_string(), "My <Game>".to_string()]);
        let script = std::fs::read_to_string(&half).unwrap();
        assert!(script.contains("K='/Applications/Keainie.app/Contents/Helpers/keainie'"), "{script}");
        assert!(script.contains("-- 'steam://rungameid/70' 'it'\\''s'") && script.contains("option-held"), "{script}");
        assert_eq!(plist("Half-Life"), before);
        assert_eq!(std::fs::read_to_string(folder.join("Other.app/Contents/Info.plist")).unwrap(), "<plist/>");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
