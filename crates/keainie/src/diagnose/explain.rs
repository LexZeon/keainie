//! 只认有上下文的固定报错。识别结果只是排查线索，程序也能自行打印同样的文字。

fn without_wine_ids(mut line: &str) -> &str {
    // Wine 可在频道名前印线程号，或者进程号和线程号。
    for _ in 0..2 {
        let Some((id, rest)) = line.split_once(':') else { break };
        if !(4..=8).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            break;
        }
        line = rest;
    }
    line
}

pub(super) fn hint(line: &str) -> Option<&'static str> {
    let text = line.trim().to_ascii_lowercase();
    let line = without_wine_ids(&text);
    if let Some(details) = line.strip_prefix("err:module:import_dll library ") {
        return (details.contains(".dll") && details.ends_with("not found"))
            .then_some("找不到需要的 DLL。请在同一环境中用程序的官方安装器执行修复，并查看前面列出的缺失组件。");
    }
    if line.starts_with("err:module:loader_init ") || line.starts_with("wine: ") {
        // 仅匹配加载失败行末尾的状态码，文件名或普通输出里的相同数字不算。
        if line.contains(" failed") || line.starts_with("wine: could not load ") {
            let code = line.split_ascii_whitespace().next_back()?.trim_end_matches('.').trim_start_matches("0x");
            match code {
                "c0000135" => return Some("加载程序时缺少 DLL（C0000135）。请往前找第一条缺库日志，再修复对应组件。"),
                "c000007b" => {
                    return Some(
                        "程序或依赖库的映像格式不合适（C000007B）。请用 inspect 查看程序架构，并核对安装的组件位数。",
                    )
                }
                "c0000139" => {
                    return Some("库里找不到程序需要的入口点（C0000139）。请核对组件版本，并用程序的官方安装器修复。")
                }
                "c0000142" => return Some("依赖库初始化失败（C0000142）。请先查看这行之前的第一条加载错误。"),
                _ => {}
            }
        }
    }
    if line == "initdriver failed: error [4,1114,0]" {
        return Some("驱动初始化失败（1114）。请核对程序所需驱动是否受 Wine 支持。");
    }
    if let Some(driver) = line.strip_prefix("err:ntoskrnl:zwloaddriver failed to create driver ") {
        let (path, _) = driver.strip_prefix("l\"")?.split_once('"')?;
        if path.rsplit('\\').filter(|p| !p.is_empty()).take(2).eq(["winebth", "services"]) {
            return Some("Wine 的蓝牙驱动没有启动。不需要蓝牙的程序通常可以忽略这一条，继续看后续报错。");
        }
    }
    if line.starts_with("wine: call from ") && line.contains(" to unimplemented function ") {
        return Some("程序调用了当前 Wine 尚未实现的接口。请记下接口名和运行时版本，向维护者反馈兼容性问题。");
    }
    if line.starts_with("wine: unhandled page fault ") {
        return Some("程序访问内存时异常退出。请保留相邻的调用栈和程序版本，供维护者定位。");
    }
    if line.starts_with("err:winediag:nodrv_createwindow ") && line.contains("no driver could be loaded") {
        return Some("Wine 没能加载创建窗口所需的显示驱动。请在 Mac 的图形桌面中启动，并查看 doctor 的运行时检查。");
    }
    if line.starts_with("err:ole:com_get_class_object class ") && line.ends_with(" not registered") {
        return Some("程序需要的 COM 组件尚未注册。请在同一环境用官方安装器修复相应组件。");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! case {
        ($name:ident, $line:literal, $expected:literal) => {
            #[test]
            fn $name() {
                assert!(hint($line).unwrap().contains($expected));
            }
        };
    }
    case!(
        missing_import,
        "00af:0024:err:module:import_dll Library foo.DLL (which is needed by app.exe) not found",
        "找不到需要的 DLL"
    );
    case!(missing_dependency, "wine: could not load kernel32.dll, status c0000135", "缺少 DLL");
    case!(bad_image, "wine: failed to open demo.exe: c000007b", "映像格式");
    case!(
        missing_entry,
        "0024:err:module:loader_init Importing dlls for app.exe failed, status c0000139",
        "找不到程序需要的入口点"
    );
    case!(
        dll_init,
        "0024:err:module:loader_init Initializing dlls for app.exe failed, status c0000142",
        "依赖库初始化失败"
    );
    case!(driver_init, "initDriver Failed: Error [4,1114,0]", "驱动初始化失败");
    case!(
        bluetooth,
        r#"0024:err:ntoskrnl:ZwLoadDriver failed to create driver L"\Registry\Machine\System\CurrentControlSet\Services\winebth": c0000135"#,
        "通常可以忽略"
    );
    case!(
        escaped_bluetooth_path,
        r#"0024:err:ntoskrnl:ZwLoadDriver failed to create driver L"\\Registry\\Machine\\System\\CurrentControlSet\\Services\\winebth": c0000135"#,
        "通常可以忽略"
    );
    case!(
        unimplemented,
        "wine: Call from 00123456 to unimplemented function sample.dll.Example, aborting",
        "尚未实现的接口"
    );
    case!(page_fault, "wine: Unhandled page fault on read access at address 00000000", "访问内存");
    case!(
        no_display,
        "0048:err:winediag:nodrv_CreateWindow Application tried to create a window, but no driver could be loaded.",
        "显示驱动"
    );
    case!(com_class, "0030:err:ole:com_get_class_object class {EXAMPLE} not registered", "COM 组件");

    #[test]
    fn ordinary_mentions_are_not_diagnoses() {
        for line in [
            "程序：C:\\Games\\c0000135.exe",
            "玩家聊天：wine: Unhandled page fault on read access",
            "0024:fixme:module:import_dll Library example.dll not found",
            "frame=1114 winebth",
            "0024:err:module:loader_init starting app.exe code c0000135",
            r#"0024:err:ntoskrnl:ZwLoadDriver failed to create driver L"\Services\winebth_custom": c0000135"#,
        ] {
            assert_eq!(hint(line), None, "{line}");
        }
    }
}
