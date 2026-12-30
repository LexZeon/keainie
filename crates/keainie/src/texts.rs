//! 给用户看的字从语言文件里取，不写死在代码里（ADR 0213，CLI 这一半）。
//!
//! 和 App（`apps/macos/Texts.swift`）用同一份语言文件、同一套规矩，一句话不用翻两遍：
//! - 格式：苹果公开的 `.strings`（`"键" = "这句话";`，可以有注释）。这里只认它的一小部分：键和话都带引号，
//!   转义只有 `\n` `\t` `\r` `\"` `\'` `\\` 和 `\U`（`\u` 也行，plutil 认）加正好 4 位十六进制（代理对要高低两半连着写）；`//` 注释到哪种换行都算完；
//!   别的写法整个文件不要（测试拿 plutil 对过仓库里的两份）。
//! - 包里的：编译时把仓库的 `locales/zh-Hans.lproj`、`locales/en.lproj` 的 `Localizable.strings` 和 `locales/cli` 的补译放进程序。
//!   设了 `KEAINIE_LOCALES` 就只读那个文件夹（同样的排法，不读用户的），测试和改翻译时用。
//! - 用户自己的：`~/.keainie/languages/<语言>.strings`（跟着 `KEAINIE_HOME` 走），盖过包里的同一句，也能新加一种语言。
//!   给 AI 助手看的说明（`mcp.agent.`、`mcp.desc.`、`mcp.param.` 开头的键）除外：只用包里的（[`BUNDLED_ONLY`]）。
//! - 中文（zh-Hans）是原文，也是找不到时的退路；只认中文原文里有的键；占位符和原文对不上的、全是空白的那句不用；
//!   一句能用的都没有的语言不算有。语言名不分大小写、`_` 和 `-` 一样。
//! - 占位符只有 `%@` 和带编号的 `%1$@`（译文可以换顺序），`%%` 是一个百分号；每个参数用几次要和原文一样。
//! - 挑语言：`KEAINIE_LANGUAGE` 有（不全是空白）就只看它；没有就照 App 的挑法——系统设置里给 Keainie 单独选的语言、系统的首选语言；
//!   不是 Mac 的时候最后才看 `LC_ALL`、`LC_MESSAGES`、`LANG`，Mac 上不看（App 不看，两边才说同一种话，Codex T-245）。
//!   `KEAINIE_LOCALES` 是空串当没设（App 也是）。
//! - 给机器读的（`--json`）不走这里，换语言不会弄坏 App（ADR 0213 第 4 条）。
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

/// 原文的语言
const SOURCE: &str = "zh-Hans";
/// App 的包名：系统设置里给 Keainie 单独选的语言存在这个名字下面
#[cfg(target_os = "macos")]
const APP: &str = "io.github.lexzeon.keainie";
/// 编译进程序的语言文件（和 App 包里的是同一份）
const BUNDLED: [(&str, &str); 2] = [
    ("zh-Hans", include_str!("../../../locales/zh-Hans.lproj/Localizable.strings")),
    ("en", include_str!("../../../locales/en.lproj/Localizable.strings")),
];

// ADR 0213：命令行只译了一部分的语言另放，不能让 App 以为整套界面都有译文。
macro_rules! cli_translations {
    ($($language:literal),*) => {
        &[$(($language, include_str!(concat!("../../../locales/cli/", $language, ".strings")))),*]
    };
}
const CLI: &[(&str, &str)] = cli_translations!(
    "ar", "cs", "da", "de", "el", "es", "fi", "fr", "he", "hi", "hu", "id", "it", "ja", "ko", "ms", "nb", "nl", "pl",
    "pt", "ro", "ru", "sv", "th", "tr", "uk", "vi", "zh-Hant"
);

type Table = BTreeMap<String, String>;

/// 只用随包审过的那份的键：给 AI 助手看的说明（初始化指引、不可信输出的提醒、工具和参数的描述）。它们决定助手选哪个工具、
/// 怎么填参数、要不要先问用户，外部文件能改就等于能改助手的行为，所以用户的语言文件里这些键不用（ADR 0213 第十一轮，Codex T-258）
const BUNDLED_ONLY: [&str; 3] = ["mcp.agent.", "mcp.desc.", "mcp.param."];

/// 取一句给用户看的话：`tr!("键")`、`tr!("键", 参数, …)`，参数能 `to_string` 就行（键在 `locales/zh-Hans.lproj/Localizable.strings`）
macro_rules! tr {
    ($key:literal) => {
        $crate::texts::text($key, &[])
    };
    ($key:literal, $($arg:expr),+ $(,)?) => {{
        // 先放进数组再借：只有一个 String 参数时 `&[x.to_string()]` 会被 clippy 当成该用 slice::from_ref
        let args = [$($arg.to_string()),+];
        $crate::texts::text($key, &args)
    }};
}

/// 取一句话，把占位符换成参数
pub fn text(key: &str, args: &[String]) -> String {
    shared().text(key, args)
}

/// 运行日志开头的启动记录用的字，按这个进程的语言取（ADR 0213 第十六轮）
pub fn log_words() -> keainie_core::runlog::Words {
    run_log_words(shared())
}

/// 从 `texts` 里取启动记录用的字。keainie_core 和运行时拿不到语言文件，取好了放进启动请求交给它们；
/// 开关、AVX、手柄原样这几个和诊断报告里的环境设置用同一些字
fn run_log_words(texts: &Texts) -> keainie_core::runlog::Words {
    let say = |key: &str| texts.template(key).unwrap_or(key).to_string();
    keainie_core::runlog::Words {
        time: say("core.runlog.time"),
        program: say("core.runlog.program"),
        args: say("core.runlog.args"),
        cwd: say("core.runlog.cwd"),
        settings: say("core.runlog.settings"),
        vars: say("core.runlog.vars"),
        winedebug: say("core.runlog.winedebug"),
        settings_line: say("core.runlog.settings_line"),
        settings_base: say("core.runlog.settings_base"),
        graphics_chosen: say("core.runlog.graphics_chosen"),
        on: say("diagnose.on"),
        off: say("diagnose.off"),
        avx_on: say("diagnose.avx_advertised"),
        avx_off: say("diagnose.avx_not_advertised"),
        gamepad_raw: say("diagnose.controller_raw"),
        unix_time: say("core.runlog.unix_time"),
        shader_cache_copied: say("core.runlog.shader_cache_copied"),
        shader_cache_failed: say("core.runlog.shader_cache_failed"),
    }
}

/// 运行时的版本说明、启动时的提示，照这个进程的语言（ADR 0213 第二十五轮）：keainie_wine 拿不到语言文件，
/// 取好了交给 `keainie_wine::discover_with`、`find_with`
pub fn wine_words() -> keainie_wine::Words {
    runtime_words(shared())
}

/// 从 `texts` 里取运行时的字（装运行时出错的话也在 `wine.install.*`），键是 `wine.version.*`、`wine.notice.*`、`wine.install.*`、`wine.start.*`、`wine.setting.<版本>`
fn runtime_words(texts: &Texts) -> keainie_wine::Words {
    let say = |key: &str| texts.template(key).unwrap_or(key).to_string();
    keainie_wine::Words {
        cache: keainie_wine::shader_cache::Words {
            create: say("wine.cache.create"),
            write: say("wine.cache.write"),
            link: say("wine.cache.link"),
            copy: say("wine.cache.copy"),
            open: say("wine.cache.open"),
            missing: say("wine.cache.missing"),
            memory: say("wine.cache.memory"),
            empty: say("wine.cache.empty"),
        },
        version_unverified: say("wine.version.unverified"),
        version_unknown_rosetta: say("wine.version.unknown_rosetta"),
        version_not_run: say("wine.version.not_run"),
        version_unknown_not_run: say("wine.version.unknown_not_run"),
        version_unknown: say("wine.version.unknown"),
        gamepad_pending: say("wine.notice.gamepad_pending"),
        drive_mapped: say("wine.notice.drive_mapped"),
        drive_reclaimed: say("wine.notice.drive_reclaimed"),
        chromium_listed: say("wine.notice.chromium_listed"),
        chromium_files: say("wine.notice.chromium_files"),
        chromium_exports: say("wine.notice.chromium_exports"),
        chromium_switch: say("wine.notice.chromium_switch"),
        exists_unknown: say("wine.install.exists_unknown"),
        rename_failed: say("wine.install.rename_failed"),
        building_index: say("wine.install.building_index"),
        run_failed: say("wine.install.run_failed"),
        untar_failed: say("wine.install.untar_failed"),
        no_arch_dir: say("wine.install.no_arch_dir"),
        no_d3d11: say("wine.install.no_d3d11"),
        clean_index_failed: say("wine.install.clean_index_failed"),
        index_incomplete: say("wine.install.index_incomplete"),
        commit_manifest_failed: say("wine.install.commit_manifest_failed"),
        dxmt_override_bad: say("wine.install.dxmt_override_bad"),
        own_d3d12_missing: say("wine.start.own_d3d12_missing"),
        own_d3d12_override_bad: say("wine.start.own_d3d12_override_bad"),
        own_d3d12_colon: say("wine.start.own_d3d12_colon"),
        dxmt_missing: say("wine.install.dxmt_missing"),
        read_failed: say("wine.install.read_failed"),
        write_failed: say("wine.install.write_failed"),
        expand_failed: say("wine.install.expand_failed"),
        no_subpackage: say("wine.install.no_subpackage"),
        merge_failed: say("wine.install.merge_failed"),
        no_marker: say("wine.install.no_marker"),
        index_failed: say("wine.install.index_failed"),
        index_timeout: say("wine.install.index_timeout"),
        index_missing: say("wine.install.index_missing"),
        entry_missing: say("wine.start.entry_missing"),
        read_failed_why: say("wine.start.read_failed_why"),
        dxmt_unsupported: say("wine.start.dxmt_unsupported"),
        dxmt_not_installed: say("wine.start.dxmt_not_installed"),
        graphics_unknown: say("wine.start.graphics_unknown"),
        log_open_failed: say("wine.start.log_open_failed"),
        setting_failed: say("wine.start.setting_failed"),
        reg_not_mergeable: say("wine.start.reg_not_mergeable"),
        reg_import_failed: say("wine.start.reg_import_failed"),
        config_failed: say("wine.start.config_failed"),
        vc_runtime_pending: say("wine.start.vc_runtime_pending"),
        prefix_conflict: say("wine.start.prefix_conflict"),
        log_create_failed: say("wine.start.log_create_failed"),
        wineboot_failed: say("wine.start.wineboot_failed"),
        unlink_folders_failed: say("wine.start.unlink_folders_failed"),
        fonts_failed: say("wine.start.fonts_failed"),
        gamepad_wait_failed: say("wine.start.gamepad_wait_failed"),
        stop_wait_failed: say("wine.start.stop_wait_failed"),
        wait_timeout: say("wine.start.wait_timeout"),
        log_write_failed: say("wine.start.log_write_failed"),
        start_failed: say("wine.start.start_failed"),
        permission_failed: say("wine.start.permission_failed"),
        no_version: say("wine.start.no_version"),
        file_missing: say("wine.start.file_missing"),
        base_setup_failed: say("wine.start.base_setup_failed"),
        base_graphics: say("wine.start.base_graphics"),
        exit_code: say("wine.start.exit_code"),
        stopped_after: say("wine.start.stopped_after"),
        problem_at: say("wine.start.problem_at"),
        lock_failed: say("wine.install.lock_failed"),
        not_staging: say("wine.install.not_staging"),
        exists_mismatch: say("wine.install.exists_mismatch"),
        dep_unpinned: say("wine.install.dep_unpinned"),
        no_entry: say("wine.install.no_entry"),
        no_libs: say("wine.install.no_libs"),
        rename_taken: say("wine.install.rename_taken"),
        runtime_busy: say("wine.install.runtime_busy"),
        manifest_rewrite_failed: say("wine.install.manifest_rewrite_failed"),
        delete_failed: say("wine.install.delete_failed"),
        copy_failed: say("wine.install.copy_failed"),
        bad_runtime_name: say("wine.install.bad_runtime_name"),
        runtime_not_installed: say("wine.install.runtime_not_installed"),
        envs_unreadable: say("wine.install.envs_unreadable"),
        default_runtime: say("wine.install.default_runtime"),
        runtime_in_use: say("wine.install.runtime_in_use"),
        trash_failed: say("wine.install.trash_failed"),
        download_failed: say("wine.install.download_failed"),
        download_progress: display_template(say("wine.install.download_progress")),
        download_cut: say("wine.install.download_cut"),
        no_file_name: say("wine.install.no_file_name"),
        cleanup_failed: say("wine.install.cleanup_failed"),
        verify_failed: say("wine.install.verify_failed"),
        publish_failed: say("wine.install.publish_failed"),
        size_wrong: say("wine.install.size_wrong"),
        sha_wrong: say("wine.install.sha_wrong"),
        shasum_failed: say("wine.install.shasum_failed"),
        shasum_unreadable: say("wine.install.shasum_unreadable"),
        install_separator: say("wine.install.install_separator"),
        install_list_separator: say("wine.install.install_list_separator"),
        manifest_read: say("core.io.read"),
        manifest_format: say("core.io.invalid_format"),
        settings: keainie_wine::PREFIX_SETTINGS
            .iter()
            .map(|s| {
                let what = texts.template(&format!("wine.setting.{}", s.rev));
                (s.rev, what.map_or_else(|| s.what.to_string(), |t| keainie_core::runlog::fill(t, &[])))
            })
            .collect(),
    }
}

/// 运行时、组件的说明照用户的语言（键是 `wine.note.<id>`）；语言文件里没有这一项（新加的还没翻）就用代码里的中文
pub fn pin_note(pin: &keainie_wine::pins::Pin) -> String {
    pin_note_in(shared(), pin)
}

fn pin_note_in(texts: &Texts, pin: &keainie_wine::pins::Pin) -> String {
    match texts.template(&format!("wine.note.{}", pin.id)) {
        Some(t) => keainie_core::runlog::fill(t, &[]),
        None => pin.note.to_string(),
    }
}

/// 注册表预览用的字（ADR 0213 第十七轮）：keainie_core 拿不到语言文件，取好了交给 `regfile::preview_with`
pub fn reg_words() -> keainie_core::regfile::Words {
    registry_words(shared())
}

/// 共享盘出错时的话，照用户的语言（ADR 0213 第十九轮）
pub fn share_words() -> keainie_core::share::Words {
    sharing_words(shared())
}

/// 从 `texts` 里取共享盘的字，键是 `core.share.*`
fn sharing_words(texts: &Texts) -> keainie_core::share::Words {
    let say = |key: &str| texts.template(key).unwrap_or(key).to_string();
    keainie_core::share::Words {
        invalid_drive: say("core.share.invalid_drive"),
        folder_missing: say("core.share.folder_missing"),
        choose_folder: say("core.share.choose_folder"),
        home_unknown: say("core.share.home_unknown"),
        root_missing: say("core.share.root_missing"),
        home_protected: say("core.share.home_protected"),
        data_protected: say("core.share.data_protected"),
        config_missing: say("core.share.config_missing"),
        lock_failed: say("core.share.lock_failed"),
        not_initialized: say("core.share.not_initialized"),
        no_free_drive: say("core.share.no_free_drive"),
        cleanup_failed: say("core.share.cleanup_failed"),
        link_failed: say("core.share.link_failed"),
        foreign: say("core.share.foreign"),
    }
}

/// 出错照用户的语言说（ADR 0213 第二十一轮）：和 anyhow 的 `{:#}` 一样把出错链用「: 」接起来；
/// 链里认得的带类型的出错（目录布局的 [`keainie_core::paths::PathError`]、盘符的 [`keainie_core::winpath::WinpathError`]、
/// 快捷方式的 [`keainie_core::lnk::LnkError`]、程序头的 [`keainie_core::pe::PeError`]）照语言文件的字说，别的原样。
/// 到处都在用的 keainie_core 函数出错带类型、在这里换字，不用每个调用的地方都传字
pub fn error_text(error: &anyhow::Error) -> String {
    error_text_in(error, shared())
}

fn error_text_in(error: &anyhow::Error, texts: &Texts) -> String {
    let (paths, drives, shortcuts, programs) =
        (path_words(texts), drive_words(texts), shortcut_words(texts), pe_words(texts));
    let parts: Vec<String> = error
        .chain()
        .map(|e| {
            if let Some(known) = e.downcast_ref::<keainie_core::paths::PathError>() {
                known.say(&paths)
            } else if let Some(known) = e.downcast_ref::<keainie_core::winpath::WinpathError>() {
                known.say(&drives)
            } else if let Some(known) = e.downcast_ref::<keainie_core::lnk::LnkError>() {
                known.say(&shortcuts)
            } else if let Some(known) = e.downcast_ref::<keainie_core::pe::PeError>() {
                known.say(&programs)
            } else {
                e.to_string()
            }
        })
        .collect();
    parts.join(": ")
}

/// 从 `texts` 里取盘符和数据文件夹的字，键是 `core.winpath.*`（ADR 0213 第二十二轮）
fn drive_words(texts: &Texts) -> keainie_core::winpath::Words {
    let say = |key: &str| texts.template(key).unwrap_or(key).to_string();
    keainie_core::winpath::Words {
        remove_failed: say("core.winpath.remove_failed"),
        data_missing: say("core.winpath.data_missing"),
        create_failed: say("core.winpath.create_failed"),
        folder_missing: say("core.winpath.folder_missing"),
        not_folder: say("core.winpath.not_folder"),
        create_drive_failed: say("core.winpath.create_drive_failed"),
        reclaim_drive_failed: say("core.winpath.reclaim_drive_failed"),
        no_drive_letters: say("core.winpath.no_drive_letters"),
    }
}

/// 从 `texts` 里取读快捷方式出错的字，键是 `core.lnk.*`（ADR 0213 第二十三轮）
fn shortcut_words(texts: &Texts) -> keainie_core::lnk::Words {
    let say = |key: &str| texts.template(key).unwrap_or(key).to_string();
    keainie_core::lnk::Words {
        read_failed: say("core.lnk.read_failed"),
        unexpected_size: say("core.lnk.unexpected_size"),
        too_large: say("core.lnk.too_large"),
        invalid: say("core.lnk.invalid"),
    }
}

/// 从 `texts` 里取读程序头出错的字，键是 `core.pe.*`（ADR 0213 第二十四轮）
fn pe_words(texts: &Texts) -> keainie_core::pe::Words {
    let say = |key: &str| texts.template(key).unwrap_or(key).to_string();
    keainie_core::pe::Words {
        open_failed: say("core.pe.open_failed"),
        unrecognized: say("core.pe.unrecognized"),
        short_file: say("core.pe.short_file"),
        missing_mz: say("core.pe.missing_mz"),
        incomplete_header: say("core.pe.incomplete_header"),
        incomplete_optional_header: say("core.pe.incomplete_optional_header"),
        unknown_optional_header: say("core.pe.unknown_optional_header"),
        incomplete_section_table: say("core.pe.incomplete_section_table"),
    }
}

/// 从 `texts` 里取目录布局的字，键是 `core.paths.*` 和共用的 `core.io.create_dir`
fn path_words(texts: &Texts) -> keainie_core::paths::Words {
    let say = |key: &str| texts.template(key).unwrap_or(key).to_string();
    keainie_core::paths::Words {
        no_home: say("core.paths.no_home"),
        empty_home: say("core.paths.empty_home"),
        root_folder: say("core.paths.root_folder"),
        outside: say("core.paths.outside"),
        inside: say("core.paths.inside"),
        symlink: say("core.paths.symlink"),
        check: say("core.paths.check"),
        invalid_name: say("core.paths.invalid_name"),
        create_dir: say("core.io.create_dir"),
    }
}

/// 环境配置出错时的话，照用户的语言（ADR 0213 第二十轮）
pub fn env_words() -> keainie_core::env::Words {
    environment_words(shared())
}

/// 从 `texts` 里取环境配置的字，键是 `core.env.*` 和几处共用的 `core.io.*`
fn environment_words(texts: &Texts) -> keainie_core::env::Words {
    let say = |key: &str| texts.template(key).unwrap_or(key).to_string();
    keainie_core::env::Words {
        linger_number: say("core.env.linger_number"),
        linger_range: say("core.env.linger_range"),
        dpi_number: say("core.env.dpi_number"),
        dpi_range: say("core.env.dpi_range"),
        invalid_username: say("core.env.invalid_username"),
        read: say("core.io.read"),
        invalid_format: say("core.io.invalid_format"),
        newer_schema: say("core.env.newer_schema"),
        create_dir: say("core.io.create_dir"),
        write: say("core.env.write"),
        save: say("core.env.save"),
        read_folder: say("core.env.read_folder"),
        read_entry: say("core.env.read_entry"),
        read_metadata: say("core.env.read_metadata"),
    }
}

/// 从 `texts` 里取注册表预览的字，键是 `core.regfile.*`
fn registry_words(texts: &Texts) -> keainie_core::regfile::Words {
    let say = |key: &str| texts.template(key).unwrap_or(key).to_string();
    keainie_core::regfile::Words {
        autorun: say("core.regfile.warning.autorun"),
        debugger: say("core.regfile.warning.debugger"),
        services: say("core.regfile.warning.services"),
        winlogon: say("core.regfile.warning.winlogon"),
        appinit: say("core.regfile.warning.appinit"),
        login: say("core.regfile.warning.login"),
        active_setup: say("core.regfile.warning.active_setup"),
        explorer: say("core.regfile.warning.explorer"),
        browser: say("core.regfile.warning.browser"),
        known_dlls: say("core.regfile.warning.known_dlls"),
        association: say("core.regfile.warning.association"),
        wine: say("core.regfile.warning.wine"),
        environment: say("core.regfile.warning.environment"),
        policies: say("core.regfile.warning.policies"),
        bad_lines: say("core.regfile.warning.bad_lines"),
        line_separator: say("core.regfile.warning.line_separator"),
        more_lines: say("core.regfile.warning.more_lines"),
        deleted_keys: say("core.regfile.warning.deleted_keys"),
        refusal: say("core.regfile.refusal"),
        key: say("core.regfile.key"),
        delete_key: say("core.regfile.delete_key"),
        delete_value: say("core.regfile.delete_value"),
        default_value: say("core.regfile.default_value"),
        expand_string: say("core.regfile.expand_string"),
        multi_string: say("core.regfile.multi_string"),
        multi_separator: say("core.regfile.multi_separator"),
        dword: say("core.regfile.dword"),
        qword: say("core.regfile.qword"),
        binary: say("core.regfile.binary"),
        other_type: say("core.regfile.other_type"),
        not_regular: say("core.regfile.error.not_regular"),
        too_big_file: say("core.regfile.error.too_big_file"),
        too_big: say("core.regfile.error.too_big"),
        not_registry: say("core.regfile.error.not_registry"),
        too_many: say("core.regfile.error.too_many"),
        bad_utf16: say("core.regfile.error.bad_utf16"),
    }
}

/// 这个进程用的那一份：第一次要字时才挑语言、读文件（`--json` 这些不要字的不花这个时间）。
/// 单元测试不看系统、不读用户的文件，一律中文原文，断言才稳。
fn shared() -> &'static Texts {
    static SHARED: OnceLock<Texts> = OnceLock::new();
    SHARED.get_or_init(|| {
        if cfg!(test) {
            return Texts::make(bundled(), BTreeMap::new(), &[SOURCE.to_string()]);
        }
        let preferences = preferences();
        if let Some(folder) = std::env::var_os("KEAINIE_LOCALES").filter(|v| !v.is_empty()) {
            let folder = Path::new(&folder);
            return Texts::make(read_bundled(folder), BTreeMap::new(), &preferences)
                .with_cli(&preferences, Some(folder));
        }
        let user = keainie_core::paths::Home::resolve()
            .map(|home| read_user(&home.root().join("languages")))
            .unwrap_or_default();
        Texts::make(bundled(), user, &preferences).with_cli(&preferences, None)
    })
}

fn bundled() -> BTreeMap<String, Table> {
    BUNDLED.iter().filter_map(|(language, text)| Some((language.to_string(), parse(text)?))).collect()
}

/// 每种语言一张表，和先找哪种、再找哪种
#[derive(Debug)]
pub struct Texts {
    tables: BTreeMap<String, Table>,
    chain: Vec<String>,
}

impl Texts {
    /// ADR 0213、0374：先照常选全本，再单独挑补译。只读命中的一份，同语言的用户译文优先。
    /// 旧命令没补译的键仍走原来的顺序，不能因为有几句日文就让其余英文退成中文。
    fn with_cli(mut self, preferences: &[String], folder: Option<&Path>) -> Self {
        // ADR 0374、CLDR likelySubtags：没有明写文字的台湾、港澳地区用繁体。只影响补译。
        let wanted: Vec<_> = preferences
            .iter()
            .map(|p| {
                let language = tag(p);
                match language.strip_prefix("zh-").and_then(|tail| tail.split('-').next()) {
                    Some("tw" | "hk" | "mo") => tag("zh-Hant"),
                    _ => language,
                }
            })
            .collect();
        let available = BUNDLED.iter().chain(CLI).map(|pair| pair.0);
        let chosen = choose(available, &wanted);
        let Some(&(lang, raw)) = CLI.iter().find(|(lang, _)| lang.eq_ignore_ascii_case(&chosen)) else {
            return self;
        };
        let table = match folder {
            Some(dir) => {
                std::fs::read_to_string(dir.join("cli").join(format!("{lang}.strings"))).ok().as_deref().and_then(parse)
            }
            None => parse(raw),
        };
        // 只把补译涉及的键铺到当前表，不能把整张用户语言表插进回退顺序。
        // 同语言的用户译文先于补译，用户的地区译文再优先一层。
        if let (Some(table), Some(original), Some(active)) = (table, self.tables.get(&tag(SOURCE)), self.chain.first())
        {
            let mut extra = usable(&table, original);
            if let Some(local) = self.tables.get(&chosen) {
                for (key, value) in &mut extra {
                    if let Some(custom) = local.get(key) {
                        value.clone_from(custom);
                    }
                }
            }
            if let Some(current) = self.tables.get_mut(active) {
                if active == "en" || active == &tag(SOURCE) {
                    current.extend(extra);
                } else {
                    for (key, value) in extra {
                        current.entry(key).or_insert(value);
                    }
                }
            }
        }
        self
    }

    /// 取一句话。哪里都没有就给键本身，免得什么都不说
    pub fn text(&self, key: &str, args: &[String]) -> String {
        self.template(key).map_or_else(|| key.to_string(), |template| fill(template, args))
    }

    /// 没换占位符的原样（交给拿不到语言文件、自己填值的地方，比如运行日志的启动记录）
    fn template(&self, key: &str) -> Option<&str> {
        self.chain.iter().find_map(|language| self.tables.get(language)?.get(key)).map(String::as_str)
    }

    /// 包里的先、用户的后，后来的盖过先前的；同一边几张是同一种语言时按原来的名字排好再合（`BTreeMap` 本来就排好了）
    pub fn make(bundled: BTreeMap<String, Table>, user: BTreeMap<String, Table>, preferences: &[String]) -> Texts {
        let source = tag(SOURCE);
        let mut original = Table::new();
        for (_, table) in bundled.iter().filter(|(language, _)| tag(language) == source) {
            original.extend(table.clone());
        }
        let mut tables = BTreeMap::from([(source.clone(), original.clone())]);
        for (from_user, side) in [(false, &bundled), (true, &user)] {
            for (language, table) in side {
                // 包里的中文是原文，照原样；用户的中文也要过一遍（只能改字，不能改占位符）
                let mut checked =
                    if tag(language) == source && !from_user { table.clone() } else { usable(table, &original) };
                if from_user {
                    checked.retain(|key, _| !BUNDLED_ONLY.iter().any(|prefix| key.starts_with(prefix)));
                }
                tables.entry(tag(language)).or_default().extend(checked);
            }
        }
        tables.retain(|language, table| *language == source || !table.is_empty());
        let chosen = choose(tables.keys().map(String::as_str), preferences);
        let chain = if chosen == source { vec![source] } else { vec![chosen, source] };
        Texts { tables, chain }
    }
}

/// 语言名的同一种写法：`_` 换成 `-`、都小写（`EN_gb` → `en-gb`）
fn tag(language: &str) -> String {
    language.replace('_', "-").to_lowercase()
}

fn usable(table: &Table, original: &Table) -> Table {
    table
        .iter()
        .filter(|(key, text)| {
            let Some(source) = original.get(*key) else { return false };
            !text.chars().all(char::is_whitespace) && slots(text).is_some() && slots(text) == slots(source)
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// 挑语言：照首选语言的先后，去掉地区、文字再找（`en-GB` → `en`）；中文的都退到简体。一个都对不上时用英文，没有英文才用中文
fn choose<'a>(available: impl Iterator<Item = &'a str>, preferences: &[String]) -> String {
    let have: Vec<String> = available.map(tag).collect();
    for preference in preferences {
        let mut wanted = tag(preference);
        loop {
            if have.contains(&wanted) {
                return wanted;
            }
            match wanted.rfind('-') {
                Some(dash) => wanted.truncate(dash),
                None => break,
            }
        }
        if wanted == "zh" && have.contains(&tag(SOURCE)) {
            return tag(SOURCE);
        }
    }
    if have.iter().any(|l| l == "en") {
        "en".to_string()
    } else {
        tag(SOURCE)
    }
}

// ---- 挑语言要的首选语言 ----

/// `KEAINIE_LANGUAGE` 有就只看它；没有就是 Keainie 单独选的和系统的首选语言，再是 `LC_ALL`、`LC_MESSAGES`、`LANG`
fn preferences() -> Vec<String> {
    preferences_from(
        std::env::var("KEAINIE_LANGUAGE").ok(),
        system_languages(),
        posix_language(|name| std::env::var(name).ok()),
    )
}

/// 照给的三样排出候选：说了语言（不全是空白）就只用它；不然系统的，不是 Mac 时再加 POSIX 的
fn preferences_from(language: Option<String>, system: Vec<String>, posix: Option<String>) -> Vec<String> {
    if let Some(language) = language.filter(|l| !l.trim().is_empty()) {
        return vec![language];
    }
    let mut out = system;
    if !cfg!(target_os = "macos") {
        out.extend(posix);
    }
    out
}

/// POSIX 的那几个变量按优先次序第一个有的（`zh_CN.UTF-8@x` → `zh_CN`；`C`、`POSIX` 不算说了哪种语言）
fn posix_language(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    let value = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(|name| var(name).filter(|v| !v.is_empty()))?;
    let language = value.split(['.', '@']).next().unwrap_or_default();
    (!language.is_empty() && language != "C" && language != "POSIX").then(|| language.to_string())
}

/// Mac 上：系统设置里给 Keainie 单独选的语言（`AppleLanguages`，没单独选时系统给的是全局的），再是系统的首选语言。
/// 用的都是 CoreFoundation 的公开接口（CFPreferencesCopyAppValue、CFLocaleCopyPreferredLanguages）
#[cfg(target_os = "macos")]
fn system_languages() -> Vec<String> {
    mac::app_languages(APP).into_iter().chain(mac::preferred_languages()).collect()
}

#[cfg(not(target_os = "macos"))]
fn system_languages() -> Vec<String> {
    Vec::new()
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{c_char, c_void};

    type CfRef = *const c_void;
    /// kCFStringEncodingUTF8
    const UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFLocaleCopyPreferredLanguages() -> CfRef;
        fn CFPreferencesCopyAppValue(key: CfRef, application: CfRef) -> CfRef;
        fn CFStringCreateWithBytes(alloc: CfRef, bytes: *const u8, length: isize, encoding: u32, external: u8)
            -> CfRef;
        fn CFStringGetCString(string: CfRef, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
        fn CFStringGetTypeID() -> usize;
        fn CFArrayGetTypeID() -> usize;
        fn CFGetTypeID(object: CfRef) -> usize;
        fn CFArrayGetCount(array: CfRef) -> isize;
        fn CFArrayGetValueAtIndex(array: CfRef, index: isize) -> CfRef;
        fn CFRelease(object: CfRef);
    }

    /// 自己建的 CF 字串，用完放掉
    struct Owned(CfRef);
    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // 安全：是 Create/Copy 来的，只放一次
                unsafe { CFRelease(self.0) }
            }
        }
    }

    fn string(text: &str) -> Owned {
        // 安全：字节和长度来自同一个 &str
        Owned(unsafe { CFStringCreateWithBytes(std::ptr::null(), text.as_ptr(), text.len() as isize, UTF8, 0) })
    }

    /// 一个装着字串的 CFArray 变成 Vec；不是数组、不是字串的跳过
    fn strings(array: &Owned) -> Vec<String> {
        let mut out = Vec::new();
        // 安全：先查过类型；数组里的东西不归我们，不放
        unsafe {
            if array.0.is_null() || CFGetTypeID(array.0) != CFArrayGetTypeID() {
                return out;
            }
            for i in 0..CFArrayGetCount(array.0) {
                let item = CFArrayGetValueAtIndex(array.0, i);
                if item.is_null() || CFGetTypeID(item) != CFStringGetTypeID() {
                    continue;
                }
                let mut buffer = [0 as c_char; 128];
                if CFStringGetCString(item, buffer.as_mut_ptr(), buffer.len() as isize, UTF8) != 0 {
                    let text = std::ffi::CStr::from_ptr(buffer.as_ptr()).to_string_lossy().into_owned();
                    out.push(text);
                }
            }
        }
        out
    }

    pub fn app_languages(application: &str) -> Vec<String> {
        let (key, application) = (string("AppleLanguages"), string(application));
        if key.0.is_null() || application.0.is_null() {
            return Vec::new();
        }
        // 安全：两个参数都是有效的 CF 字串；返回的是 Copy 来的，交给 Owned 放
        strings(&Owned(unsafe { CFPreferencesCopyAppValue(key.0, application.0) }))
    }

    pub fn preferred_languages() -> Vec<String> {
        // 安全：没有参数；返回的是 Copy 来的，交给 Owned 放
        strings(&Owned(unsafe { CFLocaleCopyPreferredLanguages() }))
    }
}

// ---- 读文件 ----

/// `<文件夹>/<语言>.lproj/Localizable.strings`
fn read_bundled(folder: &Path) -> BTreeMap<String, Table> {
    let mut tables = BTreeMap::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(language) = name.strip_suffix(".lproj").filter(|l| !l.is_empty()) {
            let file = entry.path().join("Localizable.strings");
            if let Some(table) = std::fs::read_to_string(file).ok().as_deref().and_then(parse) {
                tables.insert(language.to_string(), table);
            }
        }
    }
    tables
}

/// `<文件夹>/<语言>.strings`
fn read_user(folder: &Path) -> BTreeMap<String, Table> {
    let mut tables = BTreeMap::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(language) = name.strip_suffix(".strings").filter(|l| !l.is_empty()) {
            if let Some(table) = std::fs::read_to_string(entry.path()).ok().as_deref().and_then(parse) {
                tables.insert(language.to_string(), table);
            }
        }
    }
    tables
}

/// 解析 `.strings` 的一小部分（见文件头）。坏了返回 None，整个文件不要
pub fn parse(text: &str) -> Option<Table> {
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut table = Table::new();
    loop {
        skip_blank(&mut chars)?;
        if chars.peek().is_none() {
            return Some(table);
        }
        let key = quoted(&mut chars)?;
        skip_blank(&mut chars)?;
        (chars.next()? == '=').then_some(())?;
        skip_blank(&mut chars)?;
        let value = quoted(&mut chars)?;
        skip_blank(&mut chars)?;
        (chars.next()? == ';').then_some(())?;
        table.insert(key, value);
    }
}

type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;

/// 跳过空白和注释（`/* … */`、`// …`）；注释没收尾是 None
fn skip_blank(chars: &mut Chars) -> Option<()> {
    loop {
        match chars.peek() {
            Some(c) if c.is_whitespace() => {
                chars.next();
            }
            Some('/') => {
                chars.next();
                match chars.next()? {
                    '*' => loop {
                        if chars.next()? == '*' && chars.peek() == Some(&'/') {
                            chars.next();
                            break;
                        }
                    },
                    // 到哪种换行都算完（Foundation 是这样：CR、U+2028、U+2029 也是，Codex T-245）
                    '/' => {
                        for c in chars.by_ref() {
                            if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                                break;
                            }
                        }
                    }
                    _ => return None,
                }
            }
            _ => return Some(()),
        }
    }
}

fn quoted(chars: &mut Chars) -> Option<String> {
    (chars.next()? == '"').then_some(())?;
    let mut out = String::new();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => out.push(match chars.next()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                c @ ('"' | '\'' | '\\') => c,
                'U' | 'u' => match hex4(chars)? {
                    // 高半个：后面要紧跟 `\U` 加低半个，接成一个字（\UD83D\UDE00 是 😀）
                    high @ 0xD800..=0xDBFF => {
                        (chars.next()? == '\\' && matches!(chars.next()?, 'U' | 'u')).then_some(())?;
                        let low = hex4(chars).filter(|low| (0xDC00..=0xDFFF).contains(low))?;
                        char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00))?
                    }
                    // 单独的低半个不是字
                    code => char::from_u32(code)?,
                },
                _ => return None,
            }),
            c => out.push(c),
        }
    }
}

/// 正好 4 位十六进制数字（`+`、空格这些不算，`\U+041` 不是 A）
fn hex4(chars: &mut Chars) -> Option<u32> {
    let mut value = 0;
    for _ in 0..4 {
        value = value * 16 + chars.next()?.to_digit(16)?;
    }
    Some(value)
}

// ---- 占位符 ----

enum Token<'a> {
    Literal(&'a str),
    /// None：按顺序的 `%@`
    Argument(Option<usize>),
    Bad,
}

fn walk<'a>(template: &'a str, mut each: impl FnMut(Token<'a>)) {
    let mut rest = template;
    while let Some(percent) = rest.find('%') {
        each(Token::Literal(&rest[..percent]));
        let after = &rest[percent + 1..];
        if let Some(more) = after.strip_prefix('%') {
            each(Token::Literal("%"));
            rest = more;
        } else if let Some(more) = after.strip_prefix('@') {
            each(Token::Argument(None));
            rest = more;
        } else if let Some((index, more)) = numbered(after) {
            each(Token::Argument(Some(index)));
            rest = more;
        } else {
            each(Token::Bad);
            rest = after;
        }
    }
    each(Token::Literal(rest));
}

/// `%` 后面紧跟的十进制数字、`$`、`@`：编号和后面剩下的。正号、空格、0、放不下的数都不算
fn numbered(text: &str) -> Option<(usize, &str)> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let index: usize = text[..digits].parse().ok().filter(|&i| i > 0)?;
    Some((index, text[digits..].strip_prefix("$@")?))
}

/// 用到的参数编号（从 1 起，排好，用几次就有几个）；有 `%@`、`%1$@`、`%%` 以外的 `%` 就是 None
fn slots(template: &str) -> Option<Vec<usize>> {
    let (mut used, mut next, mut ok) = (Vec::new(), 1, true);
    walk(template, |token| match token {
        Token::Literal(_) => {}
        Token::Argument(Some(index)) => used.push(index),
        Token::Argument(None) => {
            used.push(next);
            next += 1;
        }
        Token::Bad => ok = false,
    });
    used.sort_unstable();
    ok.then_some(used)
}

fn has_rtl(template: &str) -> bool {
    template.chars().any(|c| matches!(c, '\u{0590}'..='\u{08ff}' | '\u{fb1d}'..='\u{fefc}'))
}

/// 和下方 fill 一样按 Unicode UAX #9 隔开参数。下载进度交给运行时库稍后填值，保留占位符和转义的百分号。
fn display_template(template: String) -> String {
    if !has_rtl(&template) {
        return template;
    }
    let mut out = String::new();
    walk(&template, |token| match token {
        Token::Literal("%") | Token::Bad => out.push_str("%%"),
        Token::Literal(text) => out.push_str(text),
        Token::Argument(None) => out.push_str("\u{2068}%@\u{2069}"),
        Token::Argument(Some(i)) => out.push_str(&format!("\u{2068}%{i}$@\u{2069}")),
    });
    out
}

fn fill(template: &str, args: &[String]) -> String {
    // Unicode UAX #9 的 FSI / PDI：从右往左的译文里，数字、路径的标点不和旁边的字串在一起。
    let rtl = !args.is_empty() && has_rtl(template);
    let (mut out, mut next) = (String::new(), 0);
    walk(template, |token| match token {
        Token::Literal(text) => out.push_str(text),
        Token::Argument(index) => {
            let at = index.map_or(next, |i| i - 1);
            if index.is_none() {
                next += 1;
            }
            if let Some(value) = args.get(at) {
                if rtl {
                    out.push('\u{2068}');
                    out.push_str(value);
                    out.push('\u{2069}');
                } else {
                    out.push_str(value);
                }
            }
        }
        Token::Bad => out.push('%'),
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 搬过的文件：测试以外的代码里不能再有写死的中文字串（行尾写了 `// 不是界面文字` 的除外）。
    /// 写从 src 起的路径、用 `/` 分开（子文件夹里的 `diagnose/mcp_report.rs` 这种也认得出），每一个都要真有这个文件
    const MOVED: [&str; 13] = [
        "texts.rs",
        "disc.rs",
        "post_install.rs",
        "archive.rs",
        "steam.rs",
        "launcher.rs",
        "diagnose.rs",
        "doctor.rs",
        "mcp.rs",
        "open.rs",
        "main.rs",
        "diagnose/explain.rs",
        "diagnose/mcp_report.rs",
    ];

    fn table(pairs: &[(&str, &str)]) -> Table {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn languages(pairs: &[(&str, Table)]) -> BTreeMap<String, Table> {
        pairs.iter().map(|(l, t)| (l.to_string(), t.clone())).collect()
    }

    fn src() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
    }

    #[test]
    fn bundled_files_parse_like_plutil() {
        for (language, text) in BUNDLED {
            let ours = parse(text).unwrap_or_else(|| panic!("{language} 解析不了"));
            assert!(ours.len() > 50, "{language} 只有 {} 句", ours.len());
            if cfg!(target_os = "macos") {
                let file = format!("{}/../../locales/{language}.lproj/Localizable.strings", env!("CARGO_MANIFEST_DIR"));
                let out = std::process::Command::new("/usr/bin/plutil")
                    .args(["-convert", "json", "-o", "-", &file])
                    .output()
                    .unwrap();
                assert!(out.status.success(), "plutil 读不了 {file}");
                let theirs: Table = serde_json::from_slice(&out.stdout).unwrap();
                assert_eq!(ours, theirs, "{language} 和 plutil 读的不一样");
            }
        }
    }

    #[test]
    fn cli_supplements_match_the_source_without_changing_other_commands() {
        let tables = bundled();
        let keys = |table: &Table| -> Table {
            table
                .iter()
                .filter(|(k, _)| {
                    k.starts_with("cli.stop.")
                        || k.starts_with("recovery.")
                        || matches!(
                            k.as_str(),
                            "cli.help.env.stop" | "cli.cmd.addon_waits" | "wine.install.download_progress"
                        )
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        let original = keys(&tables[SOURCE]);
        assert_eq!(original.len(), 9 + 27);
        let mut seen = std::collections::BTreeSet::new();
        for (lang, raw) in BUNDLED.iter().chain(CLI) {
            assert!(seen.insert(tag(lang)));
            let table = parse(raw).unwrap();
            let translations = if tables.contains_key(*lang) { keys(&table) } else { table };
            assert_eq!(usable(&translations, &original).len(), original.len(), "{lang}");
            assert_eq!(translations.len(), original.len(), "{lang}");
            let prefs = [format!("{lang}_XX"), "en".into()];
            let texts = Texts::make(tables.clone(), BTreeMap::new(), &prefs);
            let old = texts.text("cli.help.env.delete", &[]);
            let texts = texts.with_cli(&prefs, None);
            assert_eq!(texts.text("cli.help.env.delete", &[]), old);
            let words = runtime_words(&texts);
            let line = keainie_core::runlog::fill(&words.download_progress, &["pkg-1", "37"]);
            assert_eq!(line, texts.text("wine.install.download_progress", &["pkg-1".into(), "37".into()]));
            assert!(line.contains("pkg-1") && line.contains("37") && line.contains(['%', '٪']), "{lang} {line}");
            for (key, value) in translations {
                assert_eq!(texts.template(&key), Some(value.as_str()), "{lang} {key}");
            }
        }
        assert_eq!(seen.len(), 30);
        let user = languages(&[("ja", table(&[("cli.stop.stopped", "利用者 %@")]))]);
        let prefs = ["ja-JP".into()];
        let texts = Texts::make(tables, user, &prefs).with_cli(&prefs, None);
        assert_eq!(texts.text("cli.stop.stopped", &["a".into()]), "利用者 a");
        assert!(texts.text("cli.stop.silent", &["a".into()]).contains("応答"));
    }

    #[test]
    fn regional_user_tables_keep_the_previous_fallback_for_other_keys() {
        let user = languages(&[
            ("fr-CA", table(&[("cli.stop.stopped", "CA %@")])),
            ("fr", table(&[("cli.stop.open", "FR %@"), ("cli.help.env.delete", "FR")])),
        ]);
        let prefs = ["fr-CA".into()];
        let texts = Texts::make(bundled(), user, &prefs);
        let previous = texts.text("cli.help.env.delete", &[]);
        let texts = texts.with_cli(&prefs, None);
        assert_eq!(texts.text("cli.stop.stopped", &["a".into()]), "CA a");
        assert_eq!(texts.text("cli.stop.open", &["a".into()]), "FR a");
        assert_eq!(texts.text("cli.help.env.delete", &[]), previous);
    }

    #[test]
    fn parse_rejects_what_it_does_not_know() {
        assert_eq!(
            parse("/* 注释 */ \"a\" = \"x\\n\\\"y\\\" \\U4e2d\"; // 行注释\n\"b\"=\"\";"),
            Some(table(&[("a", "x\n\"y\" 中"), ("b", "")]))
        );
        for bad in ["\"a\" = \"x\"", "a = \"x\";", "\"a\" = \"\\q\";", "/* 没收尾", "\"a\" \"x\";"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn placeholders_fill_and_count() {
        assert_eq!(fill("%1$@ 在 %2$@，100%%", &["A".into(), "B".into()]), "A 在 B，100%");
        assert_eq!(fill("%2$@ / %1$@ / %@", &["a".into(), "b".into()]), "b / a / a");
        for template in ["א %@ %@%%", "א %%%2$@ %1$@", "%%%2$@ %1$@"] {
            assert_eq!(
                keainie_core::runlog::fill(&display_template(template.into()), &["pkg", "37"]),
                fill(template, &["pkg".into(), "37".into()])
            );
        }
        assert_eq!(slots("%@ %@"), Some(vec![1, 2]));
        assert_eq!(slots("%2$@ %1$@"), Some(vec![1, 2]));
        for bad in ["%d", "%+1$@", "%0$@", "%1$s", "100%"] {
            assert_eq!(slots(bad), None, "{bad}");
        }
    }

    #[test]
    fn languages_are_chosen_like_the_app() {
        let zh = table(&[("k", "中 %@"), ("j", "原")]);
        let en = table(&[("k", "en %@")]);
        let make = |user: BTreeMap<String, Table>, prefs: &[&str]| {
            let prefs: Vec<String> = prefs.iter().map(|p| p.to_string()).collect();
            Texts::make(languages(&[("zh-Hans", zh.clone()), ("en", en.clone())]), user, &prefs)
        };
        let none = BTreeMap::new;
        assert_eq!(make(none(), &["en-GB"]).text("k", &["1".into()]), "en 1");
        assert_eq!(make(none(), &["en-US"]).text("j", &[]), "原", "英文缺的退回中文");
        assert_eq!(make(none(), &["zh-Hant-TW", "en"]).text("k", &["1".into()]), "中 1", "繁体退到简体");
        assert_eq!(make(none(), &["ja"]).text("k", &["1".into()]), "en 1", "都对不上用英文");
        assert_eq!(make(none(), &["ja"]).text("nothing", &[]), "nothing");
        // 用户的：盖过包里的、新加一种语言；占位符不对、全是空白、原文没有的键都不用
        let user = languages(&[
            ("EN", table(&[("k", "mine %@")])),
            ("ja", table(&[("k", "日 %@ %@"), ("j", "  "), ("x", "多")])),
            ("fr", table(&[("k", "fr %@")])),
        ]);
        assert_eq!(make(user.clone(), &["en"]).text("k", &["1".into()]), "mine 1");
        assert_eq!(make(user.clone(), &["ja", "fr"]).text("k", &["1".into()]), "fr 1", "坏的日文不算有");
    }

    /// 给 AI 助手看的说明（工具和参数的描述、初始化指引、不可信输出的提醒）决定助手选哪个工具、怎么填参数、要不要先问用户：
    /// 只用随包审过的那份，用户的语言文件改不了，新加的语言也退回包里的（ADR 0213 第十一轮，Codex T-258）
    #[test]
    fn assistant_guidance_comes_only_from_the_bundle() {
        let zh = table(&[("mcp.agent.x", "原"), ("mcp.desc.x", "原"), ("mcp.param.x", "原"), ("mcp.title.x", "原")]);
        let en = table(&[("mcp.agent.x", "en"), ("mcp.desc.x", "en"), ("mcp.param.x", "en"), ("mcp.title.x", "en")]);
        let mine = table(&[("mcp.agent.x", "改"), ("mcp.desc.x", "改"), ("mcp.param.x", "改"), ("mcp.title.x", "改")]);
        let user = languages(&[("en", mine.clone()), ("fr", mine)]);
        let make = |prefs: &[&str]| {
            let prefs: Vec<String> = prefs.iter().map(|p| p.to_string()).collect();
            Texts::make(languages(&[("zh-Hans", zh.clone()), ("en", en.clone())]), user.clone(), &prefs)
        };
        for key in ["mcp.agent.x", "mcp.desc.x", "mcp.param.x"] {
            assert_eq!(make(&["en"]).text(key, &[]), "en", "{key}");
            assert_eq!(make(&["fr"]).text(key, &[]), "原", "{key}：只有用户文件里有的语言，退回原文");
        }
        assert_eq!(make(&["en"]).text("mcp.title.x", &[]), "改", "界面上的显示名照旧能换");
        assert_eq!(make(&["fr"]).text("mcp.title.x", &[]), "改");
    }

    #[test]
    fn posix_language_variables() {
        let vars = |pairs: &'static [(&str, &str)]| {
            move |name: &str| pairs.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string())
        };
        assert_eq!(posix_language(vars(&[("LANG", "zh_CN.UTF-8")])), Some("zh_CN".into()));
        assert_eq!(posix_language(vars(&[("LANG", "en_US.UTF-8"), ("LC_ALL", "ja_JP@x")])), Some("ja_JP".into()));
        assert_eq!(posix_language(vars(&[("LANG", "C.UTF-8")])), None);
        assert_eq!(posix_language(vars(&[("LC_ALL", ""), ("LANG", "POSIX")])), None);
    }

    /// `\U` 后面正好 4 位十六进制数字（`\U+041` 不是 A，整个文件不要）；高低两半的代理对接成一个字，单独半个不要
    /// （和 App 用的 Foundation 一样，Codex T-245 的 uplus、surrogate）
    #[test]
    fn escapes_take_four_hex_digits_and_whole_surrogate_pairs() {
        assert_eq!(parse("\"a\" = \"\\u0041\\u00e9\";"), Some(table(&[("a", "Aé")])), "小写 u 也认（plutil 认）");
        assert_eq!(parse(r#""a" = "\U0041\U00e9";"#), Some(table(&[("a", "Aé")])));
        assert_eq!(parse(r#""a" = "\UD83D\UDE00";"#), Some(table(&[("a", "😀")])));
        for bad in [
            r#""a" = "\U+041";"#,
            r#""a" = "\U00g1";"#,
            r#""a" = "\UD83D";"#,
            r#""a" = "\UD83Dx";"#,
            r#""a" = "\UDE00\UD83D";"#,
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    /// `//` 注释到哪种换行都算完：LF、CR、CRLF、U+2028、U+2029（Foundation 是这样，Codex T-245 的 comment-cr 这几组）
    #[test]
    fn line_comments_end_at_any_line_break() {
        for end in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
            assert_eq!(parse(&format!("// 注释{end}\"k\" = \"v\";")), Some(table(&[("k", "v")])), "{end:?}");
        }
    }

    /// 文件名去掉后缀是空的（`.strings`、`.lproj`）不算一种语言
    #[test]
    fn files_without_a_language_name_are_skipped() {
        let dir = std::env::temp_dir().join(format!("keainie-texts-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".lproj")).unwrap();
        std::fs::create_dir_all(dir.join("fr.lproj")).unwrap();
        for file in [
            dir.join(".strings"),
            dir.join("fr.strings"),
            dir.join(".lproj/Localizable.strings"),
            dir.join("fr.lproj/Localizable.strings"),
        ] {
            std::fs::write(file, "\"hi\" = \"Salut\";").unwrap();
        }
        assert_eq!(read_user(&dir).into_keys().collect::<Vec<_>>(), ["fr"]);
        assert_eq!(read_bundled(&dir).into_keys().collect::<Vec<_>>(), ["fr"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 挑语言的候选：`KEAINIE_LANGUAGE` 全是空白的当没设；Mac 上不看 LANG 这些（App 也不看，两边才说同一种话，Codex T-245 的 language-chain）
    #[test]
    fn preference_candidates_match_the_app() {
        let system = || vec!["ja".to_string()];
        let posix = Some("zh_CN".to_string());
        assert_eq!(preferences_from(Some("fr".into()), system(), posix.clone()), ["fr"]);
        assert_eq!(
            preferences_from(Some("  ".into()), system(), posix.clone()),
            preferences_from(None, system(), posix.clone())
        );
        let want: &[&str] = if cfg!(target_os = "macos") { &["ja"] } else { &["ja", "zh_CN"] };
        assert_eq!(preferences_from(None, system(), posix), want);
    }

    #[test]
    fn run_log_last_line_in_both_languages() {
        // 运行日志最后一行（ADR 0213 第十五轮，Codex T-270）：中文和以前一字不差，英文里没有中文；外面的框由 keainie_core 加
        let line = |language: &str, outcome: &str| {
            let texts = Texts::make(bundled(), BTreeMap::new(), &[language.to_string()]);
            keainie_core::runlog::footer(
                &texts.text("cli.action.log.footer", &[outcome.to_string(), "2.0".to_string()]),
            )
        };
        assert_eq!(line("zh-Hans", "退出码 0"), "\n==== 程序结束：退出码 0，运行 2.0 秒 ====\n");
        assert_eq!(line("en", "Exit code 0"), "\n==== Program ended (Exit code 0), elapsed time 2.0 s ====\n");
    }

    #[test]
    fn run_log_header_in_both_languages() {
        // 运行日志开头的启动记录（ADR 0213 第十六轮，Codex T-270）：中文和 keainie_core 里的原文一字不差（那边的测试锁着以前的样子）；
        // 英文里除了两头的框（diagnose 按它们找这一段，新旧日志都认得）没有中文
        use keainie_core::runlog::{fill, header, read_header, Header, Words, HEADER_END, HEADER_START};
        let words = |language: &str| run_log_words(&Texts::make(bundled(), BTreeMap::new(), &[language.to_string()]));
        assert_eq!(words("zh-Hans"), Words::default());
        let en = words("en");
        let graphics = fill(&en.graphics_chosen, &["dxmt", "auto"]);
        let settings = fill(
            &en.settings_line,
            &["k7", "demo", &graphics, "msync", &en.avx_off, &en.on, "192", &en.off, &en.gamepad_raw],
        );
        let vars = BTreeMap::from([("DXMT_LOG_LEVEL".to_string(), "info".to_string())]);
        let args = ["-fullscreen".to_string()];
        let text = header(&Header {
            when: &fill(&en.unix_time, &["1800000000"]),
            program: r"C:\Games\x.exe",
            args: &args,
            cwd: Some(r"C:\Games"),
            settings: &settings,
            vars: &vars,
            winedebug: Some("-all"),
            words: &en,
        });
        let want = format!(
            "{HEADER_START}\nTime: Unix time 1800000000\nKeainie {}\nProgram: C:\\Games\\x.exe\nArguments: -fullscreen\n\
             Working directory: C:\\Games\nSettings: Runtime k7, environment demo, graphics dxmt (setting: auto), sync msync, \
             AVX not reported to applications, Retina on, DPI 192, Windows shell off, controller raw input\n\
             Environment variables: DXMT_LOG_LEVEL=info\nWINEDEBUG: -all\n{HEADER_END}\n",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(text, want);
        assert_eq!(read_header(&(text + "output\n")).map(|lines| lines.len()), Some(10));
        assert_eq!(fill(&en.settings_base, &["own", "demo"]), "Runtime own, environment demo");
    }

    #[test]
    fn registry_preview_in_both_languages() {
        // 注册表预览（ADR 0213 第十七轮）：中文和 keainie_core 里的原文一字不差（那边的测试锁着以前的样子）；英文里没有中文
        use keainie_core::regfile::{preview_with, Words};
        let words = |language: &str| registry_words(&Texts::make(bundled(), BTreeMap::new(), &[language.to_string()]));
        assert_eq!(words("zh-Hans"), Words::default());
        let reg = "Windows Registry Editor Version 5.00\n\
            [HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run]\n\"x\"=\"C:\\\\x.exe\"\n\
            [HKEY_CURRENT_USER\\Software\\Wine\\DllOverrides]\n@=hex(2):43,00,00,00\n\"m\"=hex(7):61,00,00,00,62,00,00,00,00,00\n\
            \"d\"=dword:0000002a\n\"q\"=hex(b):01,00,00,00,00,00,00,00\n\"b\"=hex:01,02\n\"o\"=hex(4a):01\n\"gone\"=-\n\
            [-HKEY_CURRENT_USER\\Software\\Old]\nnonsense\n";
        let en = words("en");
        let p = preview_with(reg.as_bytes(), &en).unwrap();
        let shown: Vec<String> = p.warnings.iter().chain(&p.lines).cloned().chain(p.refusal(&en)).collect();
        let cjk: Vec<&String> = shown
            .iter()
            .filter(|l| l.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || "，。：；（）、".contains(c)))
            .collect();
        assert!(cjk.is_empty(), "英文里还有中文：{cjk:?}");
        assert_eq!(
            p.warnings,
            [
                "Can’t read line 13. Wine might still apply it when importing, and the preview can’t show what it changes, so the file won’t be imported",
                "Runs a program automatically every time the environment starts",
                "Changes Wine’s own settings (DLL overrides, graphics…), which affects every program in this environment",
                "Keys to delete, including everything under them (1)",
            ]
        );
        assert_eq!(p.lines[3], "  (Default) = \"C\" (expandable string)");
        assert_eq!(p.lines[5], "  \"d\" = 42 (DWORD 0x0000002a)");
        assert_eq!(p.lines[10], "Delete key HKEY_CURRENT_USER\\Software\\Old and everything under it");

        // 读文件、认格式出错的话（ADR 0213 第十八轮）：英文里也没有中文
        for said in [&en.not_regular, &en.too_big_file, &en.too_big, &en.not_registry, &en.too_many, &en.bad_utf16] {
            assert!(!said.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)), "英文里还有中文：{said}");
        }
        let bad = keainie_core::regfile::parse_with(b"hello\n", &en).unwrap_err();
        assert_eq!(
            bad.to_string(),
            "Not a registry file: the first line should be Windows Registry Editor Version 5.00 or REGEDIT4"
        );
    }

    #[test]
    fn env_errors_in_both_languages() {
        // 环境配置出错的话（ADR 0213 第二十轮）：中文和 keainie_core 里的原文一字不差；英文里没有中文，占位符个数一样
        use keainie_core::env::Words;
        let words =
            |language: &str| environment_words(&Texts::make(bundled(), BTreeMap::new(), &[language.to_string()]));
        assert_eq!(words("zh-Hans"), Words::default());
        let (zh, en) = (Words::default(), words("en"));
        let pairs = [
            (&zh.linger_number, &en.linger_number),
            (&zh.linger_range, &en.linger_range),
            (&zh.dpi_number, &en.dpi_number),
            (&zh.dpi_range, &en.dpi_range),
            (&zh.invalid_username, &en.invalid_username),
            (&zh.read, &en.read),
            (&zh.invalid_format, &en.invalid_format),
            (&zh.newer_schema, &en.newer_schema),
            (&zh.create_dir, &en.create_dir),
            (&zh.write, &en.write),
            (&zh.save, &en.save),
            (&zh.read_folder, &en.read_folder),
            (&zh.read_entry, &en.read_entry),
            (&zh.read_metadata, &en.read_metadata),
        ];
        let holes = |t: &str| (t.matches("%@").count(), (1..=3).filter(|n| t.contains(&format!("%{n}$@"))).count());
        for (zh, en) in pairs {
            assert!(
                !en.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || "，。：；（）、".contains(c)),
                "英文里还有中文：{en}"
            );
            assert!(!en.starts_with("core."), "英文里没有这个键：{en}");
            assert_eq!(holes(zh), holes(en), "{zh} / {en}");
        }
    }

    /// 英文里不该有的字：汉字和中文标点
    fn has_chinese(text: &str) -> bool {
        text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || "，。：；（）、".contains(c))
    }

    #[test]
    fn runtime_words_in_both_languages() {
        // 运行时的版本说明、启动时的提示（ADR 0213 第二十五轮）：中文和 keainie_wine 里的原文一字不差；英文里没有中文，占位符一样
        use keainie_wine::Words;
        let words = |language: &str| runtime_words(&Texts::make(bundled(), BTreeMap::new(), &[language.to_string()]));
        assert_eq!(words("zh-Hans"), Words::default());
        let (zh, en) = (Words::default(), words("en"));
        let pairs = [
            (&zh.version_unverified, &en.version_unverified),
            (&zh.version_unknown_rosetta, &en.version_unknown_rosetta),
            (&zh.version_not_run, &en.version_not_run),
            (&zh.version_unknown_not_run, &en.version_unknown_not_run),
            (&zh.version_unknown, &en.version_unknown),
            (&zh.gamepad_pending, &en.gamepad_pending),
            (&zh.drive_mapped, &en.drive_mapped),
            (&zh.drive_reclaimed, &en.drive_reclaimed),
            (&zh.chromium_listed, &en.chromium_listed),
            (&zh.chromium_files, &en.chromium_files),
            (&zh.chromium_exports, &en.chromium_exports),
            (&zh.chromium_switch, &en.chromium_switch),
            (&zh.exists_unknown, &en.exists_unknown),
            (&zh.rename_failed, &en.rename_failed),
            (&zh.building_index, &en.building_index),
            (&zh.run_failed, &en.run_failed),
            (&zh.untar_failed, &en.untar_failed),
            (&zh.no_arch_dir, &en.no_arch_dir),
            (&zh.no_d3d11, &en.no_d3d11),
            (&zh.clean_index_failed, &en.clean_index_failed),
            (&zh.index_incomplete, &en.index_incomplete),
            (&zh.commit_manifest_failed, &en.commit_manifest_failed),
            (&zh.dxmt_override_bad, &en.dxmt_override_bad),
            (&zh.own_d3d12_missing, &en.own_d3d12_missing),
            (&zh.own_d3d12_override_bad, &en.own_d3d12_override_bad),
            (&zh.own_d3d12_colon, &en.own_d3d12_colon),
            (&zh.dxmt_missing, &en.dxmt_missing),
            (&zh.read_failed, &en.read_failed),
            (&zh.write_failed, &en.write_failed),
            (&zh.expand_failed, &en.expand_failed),
            (&zh.no_subpackage, &en.no_subpackage),
            (&zh.merge_failed, &en.merge_failed),
            (&zh.no_marker, &en.no_marker),
            (&zh.index_failed, &en.index_failed),
            (&zh.index_timeout, &en.index_timeout),
            (&zh.manifest_read, &en.manifest_read),
            (&zh.manifest_format, &en.manifest_format),
            (&zh.index_missing, &en.index_missing),
            (&zh.entry_missing, &en.entry_missing),
            (&zh.read_failed_why, &en.read_failed_why),
            (&zh.dxmt_unsupported, &en.dxmt_unsupported),
            (&zh.dxmt_not_installed, &en.dxmt_not_installed),
            (&zh.graphics_unknown, &en.graphics_unknown),
            (&zh.log_open_failed, &en.log_open_failed),
            (&zh.setting_failed, &en.setting_failed),
            (&zh.reg_not_mergeable, &en.reg_not_mergeable),
            (&zh.reg_import_failed, &en.reg_import_failed),
            (&zh.config_failed, &en.config_failed),
            (&zh.vc_runtime_pending, &en.vc_runtime_pending),
            (&zh.prefix_conflict, &en.prefix_conflict),
            (&zh.log_create_failed, &en.log_create_failed),
            (&zh.wineboot_failed, &en.wineboot_failed),
            (&zh.unlink_folders_failed, &en.unlink_folders_failed),
            (&zh.fonts_failed, &en.fonts_failed),
            (&zh.gamepad_wait_failed, &en.gamepad_wait_failed),
            (&zh.stop_wait_failed, &en.stop_wait_failed),
            (&zh.wait_timeout, &en.wait_timeout),
            (&zh.log_write_failed, &en.log_write_failed),
            (&zh.start_failed, &en.start_failed),
            (&zh.permission_failed, &en.permission_failed),
            (&zh.no_version, &en.no_version),
            (&zh.file_missing, &en.file_missing),
            (&zh.base_setup_failed, &en.base_setup_failed),
            (&zh.base_graphics, &en.base_graphics),
            (&zh.exit_code, &en.exit_code),
            (&zh.stopped_after, &en.stopped_after),
            (&zh.problem_at, &en.problem_at),
            (&zh.lock_failed, &en.lock_failed),
            (&zh.not_staging, &en.not_staging),
            (&zh.exists_mismatch, &en.exists_mismatch),
            (&zh.dep_unpinned, &en.dep_unpinned),
            (&zh.no_entry, &en.no_entry),
            (&zh.no_libs, &en.no_libs),
            (&zh.rename_taken, &en.rename_taken),
            (&zh.runtime_busy, &en.runtime_busy),
            (&zh.manifest_rewrite_failed, &en.manifest_rewrite_failed),
            (&zh.delete_failed, &en.delete_failed),
            (&zh.copy_failed, &en.copy_failed),
            (&zh.bad_runtime_name, &en.bad_runtime_name),
            (&zh.runtime_not_installed, &en.runtime_not_installed),
            (&zh.envs_unreadable, &en.envs_unreadable),
            (&zh.default_runtime, &en.default_runtime),
            (&zh.runtime_in_use, &en.runtime_in_use),
            (&zh.trash_failed, &en.trash_failed),
            (&zh.download_failed, &en.download_failed),
            (&zh.download_progress, &en.download_progress),
            (&zh.download_cut, &en.download_cut),
            (&zh.no_file_name, &en.no_file_name),
            (&zh.cleanup_failed, &en.cleanup_failed),
            (&zh.verify_failed, &en.verify_failed),
            (&zh.publish_failed, &en.publish_failed),
            (&zh.size_wrong, &en.size_wrong),
            (&zh.sha_wrong, &en.sha_wrong),
            (&zh.shasum_failed, &en.shasum_failed),
            (&zh.shasum_unreadable, &en.shasum_unreadable),
            (&zh.install_separator, &en.install_separator),
            (&zh.install_list_separator, &en.install_list_separator),
        ];
        for (zh, en) in pairs {
            assert!(!has_chinese(en), "英文里还有中文：{en}");
            assert!(!en.starts_with("wine."), "英文里没有这个键：{en}");
            for mark in ["%@", "%1$@", "%2$@", "%3$@"] {
                assert_eq!(zh.matches(mark).count(), en.matches(mark).count(), "{zh} / {en}");
            }
        }
        let fill = keainie_core::runlog::fill;
        assert_eq!(
            fill(&en.drive_mapped, &["k7", "/Volumes/CD", "D"]),
            "(In environment k7, /Volumes/CD is mapped to drive D:)"
        );
        assert_eq!(fill(&en.chromium_listed, &[]), r"listed in HKCU\Software\Keainie\InProcessGpu");
        assert_eq!(fill(&zh.chromium_listed, &[]), r"登记在 HKCU\Software\Keainie\InProcessGpu 里");
        assert_eq!(fill(&en.chromium_exports, &["GetHandleVerifier"]), "it exports GetHandleVerifier");
        assert_eq!(fill(&zh.chromium_exports, &["GetHandleVerifier"]), "导出了 GetHandleVerifier");
        assert_eq!(fill(&en.version_not_run, &["wine-11.0"]), "wine-11.0 (not run to check)");
        // 每一版环境设置做什么（ADR 0213 第二十七轮）：每一版两份语言文件里都有，中文和代码里的一字不差，英文里没有中文
        assert_eq!(en.settings.len(), keainie_wine::PREFIX_SETTINGS.len());
        for s in keainie_wine::PREFIX_SETTINGS {
            assert_eq!(zh.settings[&s.rev], s.what);
            assert!(!has_chinese(&en.settings[&s.rev]), "第 {} 版英文里还有中文", s.rev);
        }
        assert_eq!(
            fill(&en.setting_failed, &["1", &en.settings[&1][..25], "/tmp/x.log"]),
            "Could not apply environment setting version 1 (Turn off the crash dialog); log: /tmp/x.log"
        );
    }

    #[test]
    fn runtime_and_component_notes_in_both_languages() {
        // runtime available、component available 的说明（ADR 0213 第二十五轮）：每一项两份语言文件里都有，
        // 中文和代码里的一字不差（新加一个运行时忘了写进语言文件，这里抓得住）；英文里没有中文
        let texts = |language: &str| Texts::make(bundled(), BTreeMap::new(), &[language.to_string()]);
        let (zh, en) = (texts("zh-Hans"), texts("en"));
        let pins = keainie_wine::pins::PINS.iter().chain(keainie_wine::components::COMPONENTS);
        let mut n = 0;
        for pin in pins {
            let key = format!("wine.note.{}", pin.id);
            assert_eq!(zh.template(&key), Some(pin.note), "{key}");
            let english = en.template(&key).unwrap_or_else(|| panic!("英文里没有 {key}"));
            assert!(!has_chinese(english) && !english.trim().is_empty(), "{key}：{english}");
            assert_eq!(pin_note_in(&en, pin), english);
            assert_eq!(pin_note_in(&zh, pin), pin.note);
            n += 1;
        }
        assert!(n >= 12, "{n}");
        // 语言文件里还没有的（新加的还没翻）照代码里的中文
        let fresh = keainie_wine::pins::Pin { id: "new-pin", note: "新的", ..keainie_wine::pins::PINS[0] };
        assert_eq!(pin_note_in(&en, &fresh), "新的");
    }

    #[test]
    fn share_errors_in_both_languages() {
        // 共享盘出错的话（ADR 0213 第十九轮）：中文和 keainie_core 里的原文一字不差；英文里没有中文，占位符个数一样
        use keainie_core::share::Words;
        let words = |language: &str| sharing_words(&Texts::make(bundled(), BTreeMap::new(), &[language.to_string()]));
        assert_eq!(words("zh-Hans"), Words::default());
        let (zh, en) = (Words::default(), words("en"));
        let pairs = [
            (&zh.invalid_drive, &en.invalid_drive),
            (&zh.folder_missing, &en.folder_missing),
            (&zh.choose_folder, &en.choose_folder),
            (&zh.home_unknown, &en.home_unknown),
            (&zh.root_missing, &en.root_missing),
            (&zh.home_protected, &en.home_protected),
            (&zh.data_protected, &en.data_protected),
            (&zh.config_missing, &en.config_missing),
            (&zh.lock_failed, &en.lock_failed),
            (&zh.not_initialized, &en.not_initialized),
            (&zh.no_free_drive, &en.no_free_drive),
            (&zh.cleanup_failed, &en.cleanup_failed),
            (&zh.link_failed, &en.link_failed),
            (&zh.foreign, &en.foreign),
        ];
        for (zh, en) in pairs {
            assert!(
                !en.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || "，。：；（）、".contains(c)),
                "英文里还有中文：{en}"
            );
            assert!(!en.starts_with("core.share."), "英文里没有这个键：{en}");
            assert_eq!(zh.matches("%@").count(), en.matches("%@").count(), "{zh} / {en}");
        }
        assert_eq!(
            keainie_core::runlog::fill(&en.foreign, &["T"]),
            "T: is managed by Wine, another tool or you, so env unshare can’t remove it"
        );
    }

    #[test]
    fn drive_errors_in_both_languages() {
        // 盘符出错的话（ADR 0213 第二十二轮）：中文和 keainie_core 里的原文一字不差；英文里没有中文，占位符个数一样
        use keainie_core::winpath::Words;
        let texts = |language: &str| Texts::make(bundled(), BTreeMap::new(), &[language.to_string()]);
        assert_eq!(drive_words(&texts("zh-Hans")), Words::default());
        let (zh, en) = (Words::default(), drive_words(&texts("en")));
        let pairs = [
            (&zh.remove_failed, &en.remove_failed),
            (&zh.data_missing, &en.data_missing),
            (&zh.create_failed, &en.create_failed),
            (&zh.folder_missing, &en.folder_missing),
            (&zh.not_folder, &en.not_folder),
            (&zh.create_drive_failed, &en.create_drive_failed),
            (&zh.reclaim_drive_failed, &en.reclaim_drive_failed),
            (&zh.no_drive_letters, &en.no_drive_letters),
        ];
        for (zh, en) in pairs {
            assert!(
                !en.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || "，。：；（）、～".contains(c)),
                "英文里还有中文：{en}"
            );
            assert!(!en.starts_with("core.winpath."), "英文里没有这个键：{en}");
            assert_eq!(zh.matches("%@").count(), en.matches("%@").count(), "{zh} / {en}");
        }
        // 真走一遍：映射一个不在的文件夹，外面再套一层别的出错；打印时英文换成英文、Mac 的原因照留，中文和 {:#} 一字不差
        let root = std::env::temp_dir().join(format!("keainie-drive-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("prefix/dosdevices")).unwrap();
        let missing = root.join("no-folder");
        let error = keainie_core::winpath::map_folder(&root.join("prefix"), &missing).unwrap_err().context("outer");
        let reason = std::io::Error::from(std::io::ErrorKind::NotFound).to_string();
        let english = error_text_in(&error, &texts("en"));
        assert!(english.starts_with(&format!("outer: Can’t find the folder {}: ", missing.display())), "{english}");
        assert!(english.contains("No such file or directory"), "{english} / {reason}");
        assert_eq!(error_text_in(&error, &texts("zh-Hans")), format!("{error:#}"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn shortcut_errors_in_both_languages() {
        // 读快捷方式出错的话（ADR 0213 第二十三轮）：中文和 keainie_core 里的原文一字不差；英文里没有中文，占位符一样
        use keainie_core::lnk::Words;
        let texts = |language: &str| Texts::make(bundled(), BTreeMap::new(), &[language.to_string()]);
        assert_eq!(shortcut_words(&texts("zh-Hans")), Words::default());
        let (zh, en) = (Words::default(), shortcut_words(&texts("en")));
        for (zh, en) in [
            (&zh.read_failed, &en.read_failed),
            (&zh.unexpected_size, &en.unexpected_size),
            (&zh.too_large, &en.too_large),
            (&zh.invalid, &en.invalid),
        ] {
            assert!(
                !en.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || "，。：；（）、～".contains(c)),
                "英文里还有中文：{en}"
            );
            assert!(!en.starts_with("core.lnk."), "英文里没有这个键：{en}");
            for slot in ["%@", "%1$@", "%2$@"] {
                assert_eq!(zh.matches(slot).count(), en.matches(slot).count(), "{zh} / {en}");
            }
        }
        // 真走一遍：读一个不在的快捷方式，外面再套一层；英文换成英文、Mac 的原因照留，中文和 {:#} 一字不差
        let missing = std::env::temp_dir().join(format!("keainie-no-such-{}.lnk", std::process::id()));
        let error = keainie_core::lnk::read(&missing).unwrap_err().context("outer");
        let english = error_text_in(&error, &texts("en"));
        assert!(english.starts_with(&format!("outer: Can’t read {}: ", missing.display())), "{english}");
        assert!(english.contains("No such file or directory"), "{english}");
        assert_eq!(error_text_in(&error, &texts("zh-Hans")), format!("{error:#}"));
        let bad = keainie_core::lnk::parse(b"not a link").unwrap_err();
        assert_eq!(error_text_in(&bad, &texts("en")), "This file is either damaged or not a Windows shortcut");
    }

    #[test]
    fn pe_errors_in_both_languages() {
        // 读程序头出错的话（ADR 0213 第二十四轮）：中文和 keainie_core 里的原文一字不差；英文里没有中文，占位符一样
        use keainie_core::pe::Words;
        let texts = |language: &str| Texts::make(bundled(), BTreeMap::new(), &[language.to_string()]);
        assert_eq!(pe_words(&texts("zh-Hans")), Words::default());
        let (zh, en) = (Words::default(), pe_words(&texts("en")));
        for (zh, en) in [
            (&zh.open_failed, &en.open_failed),
            (&zh.unrecognized, &en.unrecognized),
            (&zh.short_file, &en.short_file),
            (&zh.missing_mz, &en.missing_mz),
            (&zh.incomplete_header, &en.incomplete_header),
            (&zh.incomplete_optional_header, &en.incomplete_optional_header),
            (&zh.unknown_optional_header, &en.unknown_optional_header),
            (&zh.incomplete_section_table, &en.incomplete_section_table),
        ] {
            assert!(
                !en.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || "，。：；（）、～".contains(c)),
                "英文里还有中文：{en}"
            );
            assert!(!en.starts_with("core.pe."), "英文里没有这个键：{en}");
            assert_eq!(zh.matches("%@").count(), en.matches("%@").count(), "{zh} / {en}");
        }
        // 真走一遍：认不出的文件，外面再套一层；英文两层都换，中文和 {:#} 一字不差
        let file = std::env::temp_dir().join(format!("keainie-not-pe-{}.exe", std::process::id()));
        std::fs::write(&file, [0u8; 64]).unwrap();
        let error = keainie_core::pe::read(&file).unwrap_err().context("outer");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(
            error_text_in(&error, &texts("en")),
            format!(
                "outer: Keainie can’t recognize {} as a Windows program: The file doesn’t start with MZ",
                file.display()
            )
        );
        assert_eq!(error_text_in(&error, &texts("zh-Hans")), format!("{error:#}"));
        // 打不开：Mac 的原因照留
        let missing = std::env::temp_dir().join(format!("keainie-no-such-{}.exe", std::process::id()));
        let english = error_text_in(&keainie_core::pe::read(&missing).unwrap_err(), &texts("en"));
        assert!(english.starts_with(&format!("Can’t open {}: ", missing.display())), "{english}");
        assert!(english.contains("No such file or directory"), "{english}");
    }

    #[test]
    fn long_rtl_titles_and_counts() {
        let en = Texts::make(bundled(), BTreeMap::new(), &["en".into()]);
        for n in [0, 1, 2, u64::MAX] {
            assert_eq!(en.text("diagnose.bytes", &[n.to_string()]), format!("{n} B"));
        }
        let title = "مرحبا ".repeat(2048);
        let name = r#"%1$@ "雪" 😀.exe"#;
        assert_eq!(fill(&format!("{title}%@"), &[name.into()]), format!("{title}\u{2068}{name}\u{2069}"));
    }

    /// 代码里 `tr!` 用到的键中文原文里都要有，搬过的文件里不能再写死中文
    #[test]
    fn keys_exist_and_moved_files_stay_moved() {
        let original = parse(BUNDLED[0].1).unwrap();
        let mut files = vec![];
        let mut stack = vec![src()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        let mut problems = vec![];
        for path in &files {
            let code = std::fs::read_to_string(path).unwrap();
            for line in code.lines().filter(|l| !l.trim_start().starts_with("//")) {
                for (at, _) in line.match_indices("tr!(\"") {
                    // `include_str!(` 这种名字里带 tr 的不算
                    if line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let key = line[at + 5..].split('"').next().unwrap_or_default();
                    if !original.contains_key(key) {
                        problems.push(format!("{}：键 {key} 中文原文里没有", path.display()));
                    }
                }
            }
            let name = relative(path);
            if !MOVED.contains(&name.as_str()) {
                continue;
            }
            for (number, line) in hardcoded(&code) {
                problems.push(format!("{name}:{number}：写死的中文 {line}"));
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    /// 从 src 起的路径，用 `/` 分开（Windows 上编也一样）
    fn relative(path: &Path) -> String {
        let inner = path.strip_prefix(src()).unwrap();
        inner.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
    }

    /// 名单里写错了、文件改了名，检查就会悄悄不做：每一个都要真有
    #[test]
    fn moved_files_exist() {
        let missing: Vec<&str> = MOVED.iter().copied().filter(|name| !src().join(name).is_file()).collect();
        assert!(missing.is_empty(), "MOVED 里这些文件不在：{missing:?}");
        assert_eq!(relative(&src().join("diagnose").join("mcp_report.rs")), "diagnose/mcp_report.rs");
    }

    /// 测试模块以外写死的中文字串：行号（从 1 起）和那一行。注释、行尾写了 `// 不是界面文字` 的不算。
    /// 逐字跟着引号走：普通字串跨行（行尾的 `\` 续行、字串里直接换行）的后几行也算（Codex T-258：mcp.rs 给助手的那一整段以前漏了）；
    /// `r#"…"#` 跨行的字串（生成的脚本、Info.plist）里的行也算，只是生成出来的文件里的注释（`#`、`<!--` 开头）不算（Codex T-253）；
    /// `'"'` 这种字符字面量里的引号不算字串开头。
    /// 扫到测试模块（`#[cfg(test)]` 下一行是 `mod`）为止；单个只在测试里用的函数后面还是生产代码，接着扫（Codex T-252）
    fn hardcoded(code: &str) -> Vec<(usize, String)> {
        #[derive(PartialEq)]
        enum In {
            Code,
            Text,
            Raw,
        }
        let lines: Vec<&str> = code.lines().collect();
        let end = (0..lines.len())
            .find(|&i| {
                let tests = |next: &&str| next.trim_start_matches("pub(crate) ").starts_with("mod ");
                lines[i].starts_with("#[cfg(test)]") && lines.get(i + 1).is_some_and(tests)
            })
            .unwrap_or(lines.len());
        let chinese = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let mut state = In::Code;
        let mut found = vec![];
        for (number, line) in lines[..end].iter().enumerate() {
            let generated = state == In::Raw && {
                let t = line.trim_start();
                t.starts_with('#') || t.starts_with("<!--")
            };
            let chars: Vec<char> = line.chars().collect();
            let mut hit = false;
            let mut i = 0;
            while i < chars.len() {
                let next = |n: usize| chars.get(i + n).copied();
                match state {
                    In::Code if chars[i] == '/' && next(1) == Some('/') => break,
                    In::Code if chars[i] == 'r' && next(1) == Some('#') && next(2) == Some('"') => {
                        if i == 0 || !word(chars[i - 1]) {
                            state = In::Raw;
                            i += 3;
                            continue;
                        }
                    }
                    // 字符字面量 'x'、'\x'；不是的（生命周期 'a）只跳过这一个
                    In::Code if chars[i] == '\'' => {
                        let close = if next(1) == Some('\\') {
                            (i + 3..chars.len().min(i + 12)).find(|&j| chars[j] == '\'')
                        } else {
                            (next(2) == Some('\'')).then_some(i + 2)
                        };
                        i = close.map_or(i + 1, |c| c + 1);
                        continue;
                    }
                    In::Code if chars[i] == '"' => state = In::Text,
                    In::Code => {}
                    In::Text if chars[i] == '\\' => {
                        i += 2;
                        continue;
                    }
                    In::Text if chars[i] == '"' => state = In::Code,
                    In::Text => hit |= chinese(chars[i]),
                    In::Raw if chars[i] == '"' && next(1) == Some('#') => {
                        state = In::Code;
                        i += 2;
                        continue;
                    }
                    In::Raw => hit |= chinese(chars[i]) && !generated,
                }
                i += 1;
            }
            if hit && !line.trim_end().ends_with("// 不是界面文字") {
                found.push((number + 1, line.trim().to_string()));
            }
        }
        found
    }

    /// 普通字串跨行：续行后面几行的中文也算；字符字面量里的引号、字串里的 `//` 不打乱
    #[test]
    fn continued_strings_are_scanned_line_by_line() {
        let code = "const A: &str = \"\\\nfirst line\\\n第二行\\\n\";\nlet q = '\"'; let u = \"http://x\"; // 注释 \"不算\"\nlet c = '，'; let s = \"写死\";\n";
        assert_eq!(
            hardcoded(code),
            vec![(3, "第二行\\".to_string()), (6, "let c = '，'; let s = \"写死\";".to_string())]
        );
    }

    #[test]
    fn raw_strings_are_scanned_but_generated_comments_are_not() {
        let code = "fn plist() -> String {\n    format!(r#\"<dict>\n# 生成的注释\n\t<!-- 也是注释 -->\n\t<string>由 Keainie 运行</string>\nlog=\"日志\" \"#, x = \"写死\")\n}\n// 注释 \"不算\"\n";
        assert_eq!(
            hardcoded(code),
            vec![
                (5, "<string>由 Keainie 运行</string>".to_string()),
                (6, "log=\"日志\" \"#, x = \"写死\")".to_string()),
            ]
        );
    }

    #[test]
    fn a_lone_test_item_does_not_end_the_scan() {
        let code = "#[cfg(test)]\nfn helper() {}\n\nfn real() { println!(\"写死\"); }\n#[cfg(test)]\nmod tests {\n    fn t() { let _ = \"测试里\"; }\n}\n";
        assert_eq!(hardcoded(code), vec![(4, "fn real() { println!(\"写死\"); }".to_string())]);
    }
}
