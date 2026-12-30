// SPDX-License-Identifier: LGPL-2.1-or-later
//! ADR 0133、0320：从管理器开的第一个程序，只给配置里明写的变量。不按名字回查 Mac 的环境。

pub(crate) const CONFIGURED: &str = "KEAINIE_BASE_ENV_V1";

/// ADR 0320、真 Windows q_env.h 的 env_child_given、env_child_empty：只给首进程读登记项和配置。
/// 子进程即使一项都没给，也只照给定的块做位数转换、补运行时认用户目录用的名字（ADR 0257）。
#[cfg(any(target_arch = "x86_64", test))]
pub(crate) fn environment(
    given: &[String],
    first: bool,
    narrow: bool,
    settings: impl FnOnce() -> (Option<Vec<String>>, Option<String>),
) -> Vec<String> {
    let kept = if first {
        let (registry, packed) = settings();
        packed.as_deref().and_then(|s| overlay(registry.as_deref().unwrap_or(given), s)).or(registry)
    } else {
        None
    };
    let entries = kept.as_deref().unwrap_or(given);
    let adjusted = if narrow { base_nt::wow::environment(entries) } else { base_nt::wow::native_environment(entries) };
    crate::nls::with_locale(base_nt::start::with_user(adjusted), crate::nls::own_locale_name())
}

/// 管理器的 configure 写「UTF-8 字节数:名=值」。微软 CreateProcessW 的环境块以零分项，
/// 名字不能带等号。一项读不全就整份不用，不能只拿前几项覆盖原来的设置。
#[cfg(any(target_arch = "x86_64", test))]
fn overlay(start: &[String], mut packed: &str) -> Option<Vec<String>> {
    // 真 Windows q_env.h 的 env_default_order 按名字排，不分大小写。和登记项一样保留原来的拼法。
    // 这里直接给进程设值，不照 REG_EXPAND_SZ 展开，也不把 Path 接在末尾（ADR 0320）。
    let mut all = std::collections::BTreeMap::new();
    let mut set = |line: &str| {
        let (name, value) = line.split_once('=')?;
        let key = base_nt::names::key(&name.encode_utf16().collect::<Vec<_>>());
        let (_, old) = all.entry(key).or_insert_with(|| (name.to_owned(), String::new()));
        value.clone_into(old);
        Some(())
    };
    for line in start {
        set(line)?;
    }
    while !packed.is_empty() {
        let (size, rest) = packed.split_once(':')?;
        let (line, tail) = rest.split_at_checked(size.parse().ok()?)?;
        let (name, _) = line.split_once('=')?;
        if name.is_empty() || name.to_ascii_uppercase().starts_with("KEAINIE_") || line.contains('\0') {
            return None;
        }
        set(line)?;
        packed = tail;
    }
    Some(all.into_values().map(|(name, value)| format!("{name}={value}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_values_follow_the_registry_and_precede_wow() {
        let initial = vec!["PATH=old".into(), "PROCESSOR_ARCHITECTURE=AMD64".into()];
        let registry = [("Path".into(), 1, "extra".into())];
        let kept = base_nt::start::environment_with(initial, &[], &registry, &[]);
        assert_eq!(kept[0], "PATH=old;extra");
        let packed = "7:Path=x:13:Mode=中文=\n2:V=7:paTh=第二";
        assert!(overlay(&kept, packed).is_none(), "截到汉字里面");
        let packed = "7:Path=x:13:Mode=中文=\n2:V=11:paTh=第二";
        let got = overlay(&kept, packed).unwrap();
        assert_eq!(got, ["Mode=中文=\n", "PATH=第二", "PROCESSOR_ARCHITECTURE=AMD64", "V="]);
        assert_eq!(base_nt::wow::native_environment(&base_nt::wow::environment(&got)), got);
        assert_eq!(kept[0], "PATH=old;extra");
    }

    // ADR 0320：配置断在半项，整份不用，已经从登记项得到的值仍在。
    #[test]
    fn truncated_overlay_preserves_registry_or_defaults() {
        let given = ["Mode=default".into()];
        let broken = || Some("8:Mode=new4:Bad".into());
        let registry = environment(&given, true, false, || (Some(vec!["Mode=registry".into()]), broken()));
        assert_eq!(registry, ["Mode=registry", "KEAINIE_USERNAME=Keainie"]);
        let plain = environment(&given, true, true, || (None, broken()));
        assert_eq!(plain, ["Mode=default", "KEAINIE_USERNAME=Keainie"]);
    }

    #[test]
    fn malformed_settings_never_apply_even_a_prefix() {
        let initial = ["A=old".into()];
        for bad in [
            "3:A=B?",
            "3:A=B3:B",
            "3:A=B0:",
            "3:=C:",
            "3:A=\0",
            "3:A=B3:abc",
            "18:keainie_username=x",
            "18446744073709551616:V=",
        ] {
            assert_eq!(overlay(&initial, bad), None, "{bad:?}");
        }
    }
}
