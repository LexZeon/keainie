//! 只认有上下文的固定报错。识别结果只是排查线索，程序也能自行打印同样的文字。

fn without_wine_ids(mut line: &str) -> &str {
    // +timestamp 在进程号和线程号之前输出秒和三位毫秒。
    if let Some((stamp, rest)) = line.split_once(':') {
        if let Some((secs, ms)) = stamp.split_once('.') {
            if !secs.is_empty()
                && secs.bytes().all(|c| c.is_ascii_digit())
                && ms.len() == 3
                && ms.bytes().all(|c| c.is_ascii_digit())
            {
                line = rest;
            }
        }
    }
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

/// 只取 Wine 加载器固定消息的状态字段，保留所报的第一个库加载错误。
fn load_status(line: &str) -> Option<&str> {
    if let Some(detail) = line.strip_prefix("err:module:import_dll loading library ") {
        let (_, cause) = detail.split_once(" (which is needed by ")?;
        return cause.rsplit_once(") failed (error ")?.1.strip_suffix(").");
    }
    if let Some(detail) = line.strip_prefix("err:module:loader_init ") {
        let subject =
            detail.strip_prefix("importing dlls for ").or_else(|| detail.strip_prefix("initializing dlls for "))?;
        return subject.rsplit_once(" failed, status ").map(|(_, status)| status);
    }
    if let Some(detail) = line.strip_prefix("wine: failed to create main module for ") {
        return detail.rsplit_once(", status ").map(|(_, status)| status);
    }
    if let Some(detail) = line.strip_prefix("wine: failed to start ") {
        return detail.rsplit_once(": ").map(|(_, status)| status);
    }
    line.strip_prefix("wine: could not load kernel32.dll, status ")
        .or_else(|| line.strip_prefix("wine: failed to load start.exe: "))
}

pub(super) fn hint(line: &str) -> Option<String> {
    let text = line.trim().to_ascii_lowercase();
    let line = without_wine_ids(&text);
    if let Some(details) = line.strip_prefix("err:module:import_dll library ") {
        let (library, owner) = details.split_once(" (which is needed by ")?;
        return (!library.is_empty() && !owner.strip_suffix(") not found")?.is_empty())
            .then(|| tr!("diagnose.hint.missing_import"));
    }
    if let Some(status) = load_status(line) {
        return match status.strip_prefix("0x").unwrap_or(status) {
            "c0000135" => Some(tr!("diagnose.hint.dependency_load")),
            "c000007b" => Some(tr!("diagnose.hint.image_format")),
            "c0000139" => Some(tr!("diagnose.hint.entry_point")),
            "c0000142" => Some(tr!("diagnose.hint.library_init")),
            _ => None,
        };
    }
    if line == "initdriver failed: error [4,1114,0]" {
        return Some(tr!("diagnose.hint.driver_init"));
    }
    if let Some(driver) = line.strip_prefix("err:ntoskrnl:zwloaddriver failed to create driver ") {
        let (path, status) = driver.strip_prefix("l\"")?.split_once("\": ")?;
        if status.len() != 8 || !status.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        if path.rsplit('\\').filter(|p| !p.is_empty()).take(2).eq(["winebth", "services"]) {
            return Some(tr!("diagnose.hint.bluetooth"));
        }
    }
    if (line.starts_with("wine: call from ")
        && line.contains(" to unimplemented function ")
        && line.ends_with(", aborting"))
        || (line.starts_with("wine: unimplemented function ") && line.contains(" called at address "))
    {
        return Some(tr!("diagnose.hint.unimplemented"));
    }
    if line.starts_with("wine: unhandled page fault ") {
        return Some(tr!("diagnose.hint.page_fault"));
    }
    if line.starts_with("err:winediag:nodrv_createwindow ") && line.contains("no driver could be loaded") {
        return Some(tr!("diagnose.hint.display_driver"));
    }
    if line.starts_with("err:ole:com_get_class_object class ") && line.ends_with(" not registered") {
        return Some(tr!("diagnose.hint.com_registration"));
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
    case!(bad_image, "wine: failed to start demo.exe: c000007b", "映像格式");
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
    fn wine_loader_messages_keep_the_first_error_and_its_context() {
        let detailed = r#"0124:err:module:import_dll Loading library example.dll (which is needed by L"demo.exe") failed (error c000007b)."#;
        assert!(hint(detailed).is_some_and(|h| h.contains("映像格式")));
        assert_eq!(hint(&format!("  1.023:0008:{detailed}")), hint(detailed));
        let summary = r#"0124:err:module:loader_init Importing dlls for L"demo.exe" failed, status c0000135"#;
        assert!(hint(summary).is_some_and(|h| h.contains("先前的加载错误")));
        assert!(hint("wine: failed to start L\"demo.exe\": c000007b").is_some());
        assert_eq!(hint("wine: unrelated operation failed c000007b"), None);
        assert_eq!(hint("wine: failed to open demo.exe: c000007b"), None);
        assert_eq!(hint("err:module:import_dll Library example.dll notes: not found"), None);
    }

    #[test]
    fn debug_output_reports_observations_without_inventing_a_cause() {
        assert!(hint("wine: Unimplemented function example.dll.Draw called at address 00000000 (thread 0124), starting debugger...").is_some());
        assert!(hint("wine: Unhandled page fault at address 00000000 (thread 0004), starting debugger...")
            .is_some_and(|h| !h.contains("异常退出")));
        assert!(hint("initDriver Failed: Error [4,1114,0]").is_some_and(|h| h.contains("程序日志")));
        assert!(hint("err:ole:com_get_class_object class {00000000-0000-0000-0000-000000000001} not registered")
            .is_some_and(|h| h.contains("本次查询")));
    }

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
