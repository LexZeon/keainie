//! 自检报告的格式。`keainie doctor --json` 原样输出它，agent 按这个结构判断下一步。
//!
//! 约定：
//! - `available` 只看 `required` 级别的项：全部通过才是 true。
//! - 每个没通过的项都带 `fix`，`by` 说明该谁来做：`agent` 可以直接执行 `command`；
//!   `user` 表示需要用户本人处理（接受许可协议、输入密码、合法购买的游戏等），agent 应停下来告诉用户。

use serde::Serialize;

use crate::HostInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Required,
    Recommended,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixBy {
    User,
    Agent,
}

#[derive(Debug, Clone, Serialize)]
pub struct Fix {
    pub by: FixBy,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub level: Level,
    pub ok: bool,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<Fix>,
}

impl Check {
    pub fn pass(id: &'static str, level: Level, summary: impl Into<String>) -> Self {
        Self { id, level, ok: true, summary: summary.into(), fix: None }
    }

    pub fn fail(id: &'static str, level: Level, summary: impl Into<String>, fix: Fix) -> Self {
        Self { id, level, ok: false, summary: summary.into(), fix: Some(fix) }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub available: bool,
    pub host: HostInfo,
    pub checks: Vec<Check>,
}

impl Report {
    pub fn new(host: HostInfo, checks: Vec<Check>) -> Self {
        let available = checks.iter().filter(|c| c.level == Level::Required).all(|c| c.ok);
        Self { available, host, checks }
    }
}
