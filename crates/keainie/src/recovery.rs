//! ADR 0395：按失败位置和错误类型选下一步，不能靠匹配译文、文件名或程序输出。
//! 保留原错误链给本机看。可复制的一行只取构建常量、固定类别和子进程退出码。
use std::io::{ErrorKind, IsTerminal};

use crate::{event_line, post_install::Exited, Parsed};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Advice {
    Download,
    Verify,
    Rosetta,
    Space,
    Install,
    Exit,
    Component,
    File,
    Arch,
    Environment,
    Update,
    Launcher,
    List,
    Check,
}

#[derive(Debug)]
pub struct Reason(Advice, String);

impl std::fmt::Display for Reason {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

impl Advice {
    pub fn reason(self, detail: String) -> Reason {
        Reason(self, detail)
    }

    /// 已经有完整本地化说明的错误，只加类别。保留原来的具体原因（尤其是环境格式和版本）。
    pub fn described(self, error: anyhow::Error) -> anyhow::Error {
        anyhow::Error::msg(self.reason(crate::texts::error_text(&error)))
    }

    pub fn message(self) -> String {
        match self {
            Self::Verify => tr!("recovery.verify"),
            Self::Rosetta => tr!("recovery.rosetta"),
            Self::Download => tr!("recovery.download"),
            Self::Space => tr!("recovery.space"),
            Self::Install => tr!("recovery.install"),
            Self::Exit => tr!("recovery.exit"),
            Self::Component => tr!("recovery.component"),
            Self::File => tr!("recovery.file"),
            Self::Arch => tr!("recovery.arch"),
            Self::Environment => tr!("recovery.environment"),
            Self::Update => tr!("recovery.update"),
            Self::Launcher => tr!("recovery.launcher"),
            Self::List => tr!("recovery.list"),
            Self::Check => tr!("recovery.check"),
        }
    }
}

fn classify(error: &anyhow::Error, command: &[&str]) -> Option<Advice> {
    use Advice::*;
    if error.chain().any(|e| {
        e.downcast_ref::<std::io::Error>()
            .is_some_and(|io| matches!(io.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded))
    }) {
        return Some(Space);
    }
    use keainie_wine::download::Failure;
    if let Some(failure) = error.downcast_ref::<Failure>() {
        return Some(match failure {
            Failure::Interrupted(_) => Download,
            Failure::Verification(_) => Verify,
        });
    }
    if error.is::<Exited>() {
        return Some(Exit);
    }
    if let Some(reason) = error.downcast_ref::<Reason>() {
        return Some(reason.0);
    }
    if error.is::<keainie_core::pe::PeError>() || error.is::<keainie_core::lnk::LnkError>() {
        return Some(File);
    }
    match command {
        ["inspect", _] => Some(File),
        ["launcher", "update"] => Some(Update),
        ["launcher", "list"] => Some(List),
        ["runtime" | "component", "install" | "addons", ..] => Some(Install),
        ["run" | "open" | "runtime" | "component" | "env" | "launcher" | "diagnose" | "cache" | "steam", ..] => {
            Some(Check)
        }
        _ => None,
    }
}

fn status(error: &anyhow::Error) -> Option<u8> {
    // ADR 0103：Mac 上取到的只是低八位。没有就留空，不能拿 CLI 自己的 1 来填。
    error.downcast_ref::<Exited>()?.code?.try_into().ok()
}

pub fn summary_prefix() -> String {
    format!("Keainie {} {} exit=", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH)
}

fn summary(code: Option<u8>) -> String {
    let code = code.map_or_else(|| "-".to_owned(), |n| n.to_string());
    format!("{}{code}", summary_prefix())
}

pub fn report(error: &anyhow::Error, args: &Parsed<'_>) {
    let Some(advice) = classify(error, &args.pos) else {
        if !args.json && std::io::stderr().is_terminal() {
            let help = "keainie help\nhttps://github.com/LexZeon/keainie#readme";
            eprintln!("{help}");
        }
        return;
    };
    // 预览成功时 stdout 只有原来的计划。两种开关一起用的预览失败时把分类另起一行送 stderr。
    if args.json && args.events && args.pos.first() == Some(&"open") && args.pos.contains(&"--dry-run") {
        eprintln!("{}", event_line("recovery", serde_json::json!({"kind": advice})));
        return;
    }
    let events = args.events && !args.json && matches!(args.pos.first(), Some(&"open" | &"run"));
    show(advice, status(error), events, !args.json && std::io::stderr().is_terminal());
}

/// 图标已建却异常退出，或者安装成功却没建成图标：退出码沿用 ADR 0320，警告也得送到窗口。
pub fn warning(advice: Advice, error: &anyhow::Error, events: bool) {
    show(advice, status(error), events, std::io::stderr().is_terminal());
}

fn show(advice: Advice, code: Option<u8>, events: bool, terminal: bool) {
    eprintln!("{}", advice.message());
    if advice == Advice::Rosetta {
        eprintln!("softwareupdate --install-rosetta"); // 不是界面文字
    }
    if advice == Advice::Exit {
        eprintln!("{}", summary(code));
    }
    if events {
        let fields = serde_json::json!({"kind": advice, "code": code});
        println!("{}", event_line("recovery", fields));
    } else if terminal {
        // 终端识别的网址可直接点。管道、机器接口和启动器的日志不加链接。
        let section = match advice {
            Advice::Download | Advice::Verify | Advice::Space | Advice::Install | Advice::Update => "install",
            Advice::Arch | Advice::Component | Advice::Rosetta | Advice::File => "prepare",
            Advice::Environment | Advice::List => "environment",
            Advice::Exit | Advice::Launcher | Advice::Check => "run",
        };
        let page = format!("https://github.com/LexZeon/keainie/blob/main/docs/research/appux.md#{section}");
        eprintln!("{page}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_errors_and_private_exit() {
        let e = anyhow::Error::new(std::io::Error::from(ErrorKind::StorageFull))
            .context(Advice::Install.reason("install".into()));
        assert_eq!(classify(&e, &["open"]), Some(Advice::Space));
        let interrupted =
            anyhow::Error::msg(keainie_wine::download::Failure::Interrupted("broken".into())).context("mono");
        assert_eq!(classify(&interrupted, &["run"]), Some(Advice::Download));
        let bad =
            anyhow::anyhow!("invalid length").context(keainie_wine::download::Failure::Verification("bad".into()));
        assert_eq!(classify(&bad, &["runtime", "install"]), Some(Advice::Verify));
        let exit = anyhow::Error::new(Exited { code: Some(78), said: "/Users/秘密/log".into() });
        assert_eq!(classify(&exit, &["open"]), Some(Advice::Exit));
        assert_eq!(
            summary(status(&exit)),
            format!("Keainie {} {} exit=78", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH)
        );
        assert_eq!(classify(&anyhow::anyhow!("exit=9"), &["launcher", "update"]), Some(Advice::Update));
        assert_eq!(status(&anyhow::anyhow!("exit=9")), None);
    }
}
