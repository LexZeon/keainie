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

#[test]
fn link_parser_skips_urls_and_anchors() {
    let links = relative_links("[a](README.md) [b](https://x.y) [c](#top) [d](docs/adr/README.md#x) [e](mailto:a@b)");
    assert_eq!(links, ["README.md", "docs/adr/README.md"]);
}
