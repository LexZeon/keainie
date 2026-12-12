//! 接手用的文档（B65）：llms.txt、docs/ai-loop.md 里的相对链接都要指向真实存在的文件，PR 模板和 AGENTS.md
//! 都指向同一个一键检查 scripts/check.sh，免得文档说的和仓库里有的对不上。

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("读不到 {rel}：{e}"))
}

/// Markdown 里 `[文字](目标)` 的目标；跳过网址、页内锚点和邮件地址，去掉 `#锚点`
fn relative_links(text: &str) -> Vec<String> {
    text.split("](")
        .skip(1)
        .filter_map(|rest| rest.split(')').next())
        .filter(|t| !t.is_empty() && !t.starts_with("http") && !t.starts_with('#') && !t.starts_with("mailto:"))
        .map(|t| t.split('#').next().unwrap_or(t).to_string())
        .collect()
}

fn assert_links_exist(rel: &str) {
    let text = read(rel);
    let base = root().join(rel).parent().expect("文件在某个目录里").to_path_buf();
    let links = relative_links(&text);
    assert!(!links.is_empty(), "{rel} 里没有一个相对链接");
    for link in links {
        assert!(base.join(&link).exists(), "{rel} 里的链接 {link} 指向的文件不存在");
    }
}

#[test]
fn llms_txt_follows_the_format_and_its_links_exist() {
    let text = read("llms.txt");
    assert!(text.starts_with("# Keainie"), "llms.txt 第一行要是 `# Keainie`");
    assert!(text.lines().any(|l| l.starts_with("> ")), "llms.txt 要有一行 `> ` 开头的一句话介绍");
    assert!(text.contains("\n## "), "llms.txt 要按 `## ` 分节列出文件");
    assert_links_exist("llms.txt");
}

#[test]
fn ai_loop_links_exist() {
    assert_links_exist("docs/ai-loop.md");
}

#[test]
fn one_check_command_everywhere() {
    let script = root().join("scripts/check.sh");
    let mode = std::fs::metadata(&script).unwrap_or_else(|e| panic!("没有 scripts/check.sh：{e}")).permissions();
    use std::os::unix::fs::PermissionsExt;
    assert!(mode.mode() & 0o111 != 0, "scripts/check.sh 要能直接运行（chmod +x）");
    for rel in [".github/pull_request_template.md", "AGENTS.md", "docs/ai-loop.md"] {
        assert!(read(rel).contains("scripts/check.sh"), "{rel} 要写提交前跑 scripts/check.sh");
    }
}

/// 文档里写的「默认 kN」和下载链接要跟着 pins::DEFAULT 走，换默认时漏改一处就失败（B72）
#[test]
fn docs_name_the_current_default_runtime() {
    let id = keainie_wine::pins::DEFAULT;
    let version = id.strip_prefix("keainie-wine-").unwrap_or_else(|| panic!("默认运行时不是自建的：{id}"));
    let (_, build) = version.rsplit_once('-').expect("版本号形如 cx26.3.0-k6");
    for rel in ["README.md", "AGENTS.md"] {
        let text = read(rel);
        let named: Vec<String> = text
            .split("默认 k")
            .skip(1)
            .map(|rest| format!("k{}", rest.chars().take_while(char::is_ascii_digit).collect::<String>()))
            .collect();
        assert!(!named.is_empty(), "{rel} 没写现在默认哪个 Keainie Wine");
        assert!(named.iter().all(|n| n == build), "{rel} 写的默认是 {named:?}，代码里是 {build}");
    }
    assert!(
        read("README.md").contains(&format!("releases/tag/wine-{version})")),
        "README.md 要链接到默认运行时 {version} 的发布页"
    );
}

/// 试过的路（成的、没成的）都要能从索引找到，免得后来的人重走一遍（ADR 0117）
#[test]
fn every_research_note_is_in_the_index() {
    assert_links_exist("docs/research/README.md");
    let listed = relative_links(&read("docs/research/README.md"));
    let mut missing: Vec<String> = std::fs::read_dir(root().join("docs/research"))
        .expect("读不到 docs/research")
        .map(|e| e.expect("读目录出错").file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".md") && n != "README.md" && !listed.contains(n))
        .collect();
    missing.sort();
    assert!(missing.is_empty(), "docs/research/README.md 没列出：{missing:?}");
}

#[test]
fn link_parser_skips_urls_and_anchors() {
    let links = relative_links("[a](README.md) [b](https://x.y) [c](#top) [d](docs/adr/README.md#x) [e](mailto:a@b)");
    assert_eq!(links, ["README.md", "docs/adr/README.md"]);
}
