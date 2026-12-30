// SPDX-License-Identifier: LGPL-2.1-or-later
//! 依据 Apple「SCDynamicStoreCopyProxies」和微软「INTERNET_PER_CONN_OPTION」。
//! 只在读代理或监听 Internet Settings 时取 Mac 的设置（ADR 0347）。

use base_nt::registry::Key;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, OnceLock, Weak};

#[derive(Default)]
struct Dictionary {
    fields: HashMap<&'static str, String>,
    exceptions: Vec<String>,
}

#[derive(Clone, Default, PartialEq)]
struct Proxy {
    server: String,
    bypass: String,
    pac: String,
    detect: bool,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

// 微软「WinHttpOpen」的代理列表和 <local>。仅接受主机名和 IP，拒绝用户信息、路径和分隔符。
fn host(s: &str) -> Option<String> {
    if let Ok(ip) = s.parse::<std::net::Ipv6Addr>() {
        return Some(format!("[{ip}]"));
    }
    if s.starts_with('[') && s.ends_with(']') {
        return s.get(1..s.len() - 1)?.parse::<std::net::Ipv6Addr>().ok().map(|ip| format!("[{ip}]"));
    }
    (!s.is_empty() && s.len() <= 253 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b)))
        .then(|| s.to_owned())
}

fn port(s: &str) -> Option<u16> {
    s.parse().ok().filter(|&p| p != 0)
}

// 微软「WinHttpGetProxyForUrl」只支持 HTTP 和 HTTPS 的 PAC 地址。拒绝带凭证、控制字符的地址。
fn pac_url(s: &str) -> Option<String> {
    let (scheme, rest) = s.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
        || s.contains(['@', '\\'])
        || s.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.ends_with(']') {
        host(authority)?;
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        host(h)?;
        port(p)?;
    } else {
        host(authority)?;
    }
    Some(s.into())
}

// Apple ExceptionsList 和微软 WinHttpOpen：CIDR 按 RFC 4632 拆成完整的十进制段。
// 例如 /12 拆成 16 个 /16，不把相邻网段放进例外。只接受网络地址。
fn network(s: &str, bypass: &mut Vec<String>) -> Option<()> {
    let (addr, prefix) = s.split_once('/')?;
    let decimal = |n: &str| {
        if (n.len() > 1 && n.starts_with('0')) || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        n.parse::<u8>().ok()
    };
    let bits = decimal(prefix)?;
    if !(1..=32).contains(&bits) {
        return None;
    }
    let bytes = bits.div_ceil(8);
    let mut octets = [0u8; 4];
    let mut count = 0;
    for part in addr.split('.') {
        *octets.get_mut(count)? = decimal(part)?;
        count += 1;
    }
    let base = u32::from_be_bytes(octets);
    if count < usize::from(bytes) || base.trailing_zeros() < u32::from(32 - bits) {
        return None;
    }
    for offset in 0..(1u32 << (bytes * 8 - bits)) {
        let [a, b, c, d] = (base | (offset << (32 - bytes * 8))).to_be_bytes();
        bypass.push(match bytes {
            1 => format!("{a}.*"),
            2 => format!("{a}.{b}.*"),
            3 => format!("{a}.{b}.{c}.*"),
            _ => format!("{a}.{b}.{c}.{d}"),
        });
    }
    Some(())
}

fn convert(d: Dictionary) -> Proxy {
    let get = |k: &str| d.fields.get(k).map_or("", String::as_str);
    let mut servers = Vec::new();
    for (scheme, key) in [("http", "HTTP"), ("https", "HTTPS"), ("socks", "SOCKS")] {
        if get(&format!("{key}Enable")) != "1" {
            continue;
        }
        if let (Some(h), Some(p)) = (host(get(&format!("{key}Proxy"))), port(get(&format!("{key}Port")))) {
            servers.push(format!("{scheme}={h}:{p}"));
        }
    }
    let mut bypass = Vec::new();
    for e in &d.exceptions {
        let item = match e.as_str() {
            x if x.contains('/') => {
                network(x, &mut bypass);
                continue;
            }
            "*" => "*".to_owned(),
            x if x.starts_with("*.") && host(&x[2..]).is_some() => x.into(),
            x => match host(x) {
                Some(h) => h,
                None => continue,
            },
        };
        bypass.push(item);
    }
    if get("ExcludeSimpleHostnames") == "1" {
        bypass.push("<local>".into());
    }
    let pac = if get("ProxyAutoConfigEnable") == "1" { pac_url(get("ProxyAutoConfigURLString")) } else { None };
    Proxy {
        server: servers.join(";"),
        bypass: bypass.join(";"),
        pac: pac.unwrap_or_default(),
        detect: get("ProxyAutoDiscoveryEnable") == "1",
    }
}

const SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";
fn path(user: impl std::fmt::Display) -> String {
    format!(r"\Registry\User\{user}\{SETTINGS}")
}

// 注册表查不到的值都会经过这里。不相干的名字不分配内存，也不找父键。
fn setting(name: &[u16]) -> Option<&'static str> {
    ["proxyenable", "proxyserver", "proxyoverride", "autoconfigurl", "autodetect", "keainieproxydefault"]
        .into_iter()
        .find(|s| {
            s.len() == name.len()
                && s.bytes().zip(name).all(|(a, &b)| b == u16::from(a) || b == u16::from(a.to_ascii_uppercase()))
        })
}

fn fallback(key: &Key, name: &[u16], read: impl FnOnce() -> Option<Proxy>) -> Option<(u32, Vec<u8>)> {
    let name = setting(name)?;
    if key.has_proxy_settings() {
        return None;
    }
    let p = read()?;
    if key.has_proxy_settings() {
        return None;
    }
    let flag = |v: bool| Some((4, u32::from(v).to_le_bytes().to_vec()));
    let s = match name {
        "proxyenable" => return flag(!p.server.is_empty()),
        "autodetect" => return flag(p.detect),
        "keainieproxydefault" => return flag(true),
        "proxyserver" => p.server,
        "proxyoverride" => p.bypass,
        _ => p.pac,
    };
    (!s.is_empty()).then(|| (1, s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()))
}

// ADR 0347：只在实际值缺失时提供答案，不混入注册表的流水账或种子。
pub(crate) fn value(key: &Key, name: &[u16], user: &base_nt::token::Sid) -> Option<(u32, Vec<u8>)> {
    setting(name)?;
    if !key.is_at(&path(user)) {
        return None;
    }
    fallback(key, name, sample)
}

fn refresh(key: &Key, old: Option<&Proxy>, new: Option<&Proxy>) {
    if old != new && !key.has_proxy_settings() {
        key.defaults_changed();
    }
}

// 微软「RegNotifyChangeKeyValue」：只在有人登记后才听，读字典和触发事件时不持锁。
// 底座每个进程只有一个当前用户。直接查询不等下一轮。
pub(crate) fn watch(key: &Arc<Key>, registry: &base_nt::registry::Registry, user: &base_nt::token::Sid) {
    static WATCH: OnceLock<()> = OnceLock::new();
    if WATCH.get().is_some() || (!cfg!(test) && crate::cocoa::headless()) {
        return;
    }
    let path = path(user);
    let target = if key.is_at(&path) {
        key.clone()
    } else if key.is_at(&format!(r"{path}\Connections")) {
        let Ok(parent) = registry.open(None, &wide(&path), 0) else { return };
        parent
    } else {
        return;
    };
    let last = if target.has_proxy_settings() { None } else { sample() };
    let weak = Arc::downgrade(&target);
    WATCH.get_or_init(|| {
        let _ = std::thread::Builder::new().name("proxy".into()).spawn(move || {
            #[cfg(not(test))]
            let signals = mac::subscribe();
            #[cfg(test)]
            let signals = None;
            follow(weak, last, signals, sample);
        });
    });
}

// Apple SCDynamicStoreSetDispatchQueue：挂好队列后补读一次，免得漏掉登记期间的变化。
// 只有登记失败才按 ADR 0347 原来的间隔重读。等待时不保活注册表键。
fn follow(
    weak: Weak<Key>,
    mut last: Option<Proxy>,
    signals: Option<mpsc::Receiver<()>>,
    mut read: impl FnMut() -> Option<Proxy>,
) {
    while let Some(key) = weak.upgrade() {
        if key.has_proxy_settings() {
            last = None;
        } else {
            // ADR 0347：字典读不到时查询也不再提供默认值。通知客户丢掉旧代理。
            let next = read();
            refresh(&key, last.as_ref(), next.as_ref());
            last = next;
        }
        drop(key);
        if let Some(rx) = &signals {
            if rx.recv().is_err() {
                break;
            }
        } else {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}

#[cfg(test)]
fn sample() -> Option<Proxy> {
    Some(convert(tests::fake()))
}

#[cfg(not(test))]
fn sample() -> Option<Proxy> {
    // 不开窗口的跑法是测试：结果不能跟着这台 Mac 的代理变，也不去读用户的设置
    if crate::cocoa::headless() {
        return Some(Proxy::default());
    }
    mac::read().map(convert)
}

#[cfg(not(test))]
mod mac;

#[cfg(test)]
mod tests {
    use super::*;
    use base_nt::registry::{OpenKey, Registry, REG_NOTIFY_CHANGE_LAST_SET};
    use std::time::Duration;

    #[test]
    fn idle_and_disconnect() -> Result<(), base_nt::Status> {
        let sid = base_nt::token::Sid::new(5, &[21, 1]);
        let r = Registry::new(&sid.to_string());
        let mut key = r.open(None, &wide(&format!(r"\Registry\User\{sid}\Software")), 0)?;
        for part in r"Microsoft\Windows\CurrentVersion\Internet Settings".split('\\') {
            key = r.create(Some(&key), &wide(part), &[], 0, 0)?.0;
        }
        let event = Arc::new(base_nt::Event::new(true, false));
        let open = OpenKey::new(key.clone(), 0);
        open.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone())?;
        let weak = Arc::downgrade(&key);
        let (tx, rx) = mpsc::sync_channel(1);
        let (count, seen) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut first = true;
            follow(weak, sample(), Some(rx), || {
                let _ = count.send(());
                if std::mem::take(&mut first) {
                    sample()
                } else {
                    Some(Proxy::default())
                }
            });
        });
        assert!(seen.recv_timeout(Duration::from_secs(3)).is_ok());
        std::thread::sleep(Duration::from_millis(2100));
        let idle = seen.try_iter().count();
        println!("闲置 2.1 秒读取次数 {idle}");
        assert_eq!(idle, 0);
        assert!(!event.take());
        assert!(tx.try_send(()).is_ok());
        drop(tx);
        assert!(worker.join().is_ok());
        assert!(event.take());
        Ok(())
    }

    #[test]
    fn notification_read_failed() -> Result<(), base_nt::Status> {
        let r = Registry::new("test");
        let key = r.open(None, &wide(r"\Registry\User\test\Software"), 0)?;
        let event = Arc::new(base_nt::Event::new(true, false));
        let open = OpenKey::new(key.clone(), 0);
        open.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone())?;
        let (tx, rx) = mpsc::sync_channel(1);
        assert!(tx.try_send(()).is_ok());
        drop(tx);
        let mut first = sample();
        follow(Arc::downgrade(&key), sample(), Some(rx), || first.take());
        assert!(event.take());
        Ok(())
    }

    #[test]
    fn no_notifications_polls() -> Result<(), base_nt::Status> {
        let r = Registry::new("test");
        let key = r.open(None, &wide(r"\Registry\User\test\Software"), 0)?;
        let weak = Arc::downgrade(&key);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            follow(weak, sample(), None, || {
                let _ = tx.send(());
                sample()
            })
        });
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok());
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_ok());
        Ok(())
    }

    pub(super) fn fake() -> Dictionary {
        let mut d = Dictionary::default();
        for (k, v) in [
            ("HTTPEnable", "1"),
            ("HTTPProxy", "plain.invalid"),
            ("HTTPPort", "8000"),
            ("HTTPSEnable", "1"),
            ("HTTPSProxy", "secure.invalid"),
            ("HTTPSPort", "9443"),
            ("SOCKSEnable", "1"),
            ("SOCKSProxy", "::1"),
            ("SOCKSPort", "1080"),
            ("ProxyAutoConfigEnable", "1"),
            ("ProxyAutoConfigURLString", "https://pac.invalid/p"),
            ("ProxyAutoDiscoveryEnable", "1"),
            ("ExcludeSimpleHostnames", "1"),
        ] {
            d.fields.insert(k, v.to_owned());
        }
        d.exceptions = vec!["*.local".into(), "169.254/16".into()];
        d
    }

    #[test]
    fn proxy_dictionary() {
        let p = convert(fake());
        assert_eq!(p.server, "http=plain.invalid:8000;https=secure.invalid:9443;socks=[::1]:1080");
        assert_eq!(p.bypass, "*.local;169.254.*;<local>");
        assert_eq!(p.pac, "https://pac.invalid/p");
        assert!(p.detect);
    }

    #[test]
    fn private_networks() {
        let d = Dictionary {
            exceptions: [
                "10/8",
                "172.16.0.0/12",
                "192.168.0.0/16",
                "192.0.2.0/24",
                "10.0.0.2/32",
                "bad/8",
                "999/8",
                "10/16",
                "10.1.0.0/8",
                "10.2.3.4/33",
            ]
            .map(String::from)
            .into(),
            ..Dictionary::default()
        };
        let p = convert(d);
        let mut expected = vec!["10.*".to_owned()];
        expected.extend((16..32).map(|i| format!("172.{i}.*")));
        expected.extend(["192.168.*", "192.0.2.*", "10.0.0.2"].map(String::from));
        assert_eq!(p.bypass, expected.join(";"));
    }

    #[test]
    fn proxy_private() {
        let mut d = fake();
        for (k, v) in [
            ("HTTPProxy", "a:b@proxy"),
            ("HTTPSPort", "65536"),
            ("SOCKSEnable", "0"),
            ("ProxyAutoConfigURLString", "http://a:b@p/pac"),
            ("HTTPUser", "a"),
            ("HTTPPassword", "b"),
        ] {
            d.fields.insert(k, v.into());
        }
        d.exceptions.push("bad;*".into());
        let p = convert(d);
        assert!(p.server.is_empty() && p.pac.is_empty());
        assert_eq!(p.bypass, "*.local;169.254.*;<local>");
    }

    #[test]
    fn proxy_scoped_to_user() -> Result<(), base_nt::Status> {
        let sid = base_nt::token::Sid::new(5, &[21, 1]);
        let r = Registry::new(&sid.to_string());
        let mut key = r.open(None, &wide(&format!(r"\Registry\User\{sid}\Software")), 0)?;
        for part in r"Microsoft\Windows\CurrentVersion\Internet Settings".split('\\') {
            key = r.create(Some(&key), &wide(part), &[], 0, 0)?.0;
        }
        let before = r.to_seed();
        let other = base_nt::token::Sid::new(5, &[21, 2]);
        for (name, kind) in [
            ("ProxyEnable", 4),
            ("ProxyServer", 1),
            ("ProxyOverride", 1),
            ("AutoConfigURL", 1),
            ("AutoDetect", 4),
            ("KeainieProxyDefault", 4),
        ] {
            let name = wide(name);
            let (got, data) = value(&key, &name, &sid).ok_or(base_nt::Status::OBJECT_NAME_NOT_FOUND)?;
            assert_eq!(got, kind);
            assert_eq!(Key::default_answer(&name, got, data.clone(), 2)?.bytes.get(12..), Some(data.as_slice()));
            assert!(value(&key, &name, &other).is_none());
        }
        assert_eq!(r.to_seed(), before);
        // 显式写入和投影相同的数也取得所有权。
        r.set_value(&key, &wide("ProxyEnable"), 4, &1u32.to_le_bytes())?;
        assert!(value(&key, &wide("ProxyServer"), &sid).is_none());
        Ok(())
    }

    #[test]
    fn proxy_windows_wins() -> Result<(), base_nt::Status> {
        let r = Registry::new("test");
        let mut key = r.open(None, &wide(r"\Registry\User\test\Software"), 0)?;
        for part in r"Microsoft\Windows\CurrentVersion\Internet Settings".split('\\') {
            key = r.create(Some(&key), &wide(part), &[], 0, 0)?.0;
        }
        let event = Arc::new(base_nt::Event::new(true, false));
        let open = OpenKey::new(key.clone(), 0);
        open.watch(None, REG_NOTIFY_CHANGE_LAST_SET, false, event.clone())?;
        let p = convert(fake());
        let name = wide("pRoXyEnAbLe");
        assert_eq!(fallback(&key, &name, || Some(p.clone())), Some((4, 1u32.to_le_bytes().to_vec())));
        assert!(key.value(&name).is_err());
        refresh(&key, Some(&p), Some(&p));
        assert!(!event.take());
        refresh(&key, Some(&p), Some(&Proxy::default()));
        assert!(event.take());
        r.set_value(&key, &name, 4, &0u32.to_le_bytes())?;
        assert!(fallback(&key, &wide("ProxyServer"), || Some(p.clone())).is_none());
        r.delete_value(&key, &name)?;
        let child = r.create(Some(&key), &wide("Connections"), &[], 0, 0)?.0;
        r.set_value(&child, &wide("DefaultConnectionSettings"), 3, &[0])?;
        assert!(fallback(&key, &name, || Some(p)).is_none());
        Ok(())
    }
}
