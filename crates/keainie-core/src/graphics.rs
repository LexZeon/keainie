//! 图形后端：把游戏的 Direct3D 调用翻译到 Mac 的 Metal 上。
//!
//! 每个后端是哪个开源项目、什么许可证、支持哪几代 D3D，以核实过的 docs/research 为准，
//! 这里只放选择用的枚举。别人写的后端都由用户从官方渠道安装到自己的机器上，仓库不打包；
//! 自己写的（`base/d3d12`）跟着应用一起发。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GraphicsBackend {
    /// 按游戏用到的 D3D 版本和已安装的后端自动选。
    Auto,
    /// DXMT：D3D10/11 直接翻译到 Metal。
    Dxmt,
    /// DXVK（macOS 分支）+ MoltenVK：D3D 先到 Vulkan，再到 Metal。
    DxvkMoltenvk,
    /// Wine 自带的 wined3d：D3D 到 OpenGL。兼容性兜底，性能最低。
    Wined3d,
    /// 我们自己写的 D3D12 → Metal（`base/d3d12`，试验），D3D10/11 仍走 DXMT。
    KeainieD3d12,
    /// 用户自己安装的 Apple D3DMetal。它不开源，Keainie 只使用用户指定的那份，不打包、不下载。
    D3dmetalUser,
}

impl GraphicsBackend {
    pub const ALL: [GraphicsBackend; 6] =
        [Self::Auto, Self::Dxmt, Self::DxvkMoltenvk, Self::Wined3d, Self::KeainieD3d12, Self::D3dmetalUser];

    pub fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dxmt => "dxmt",
            Self::DxvkMoltenvk => "dxvk-moltenvk",
            Self::Wined3d => "wined3d",
            Self::KeainieD3d12 => "keainie-d3d12",
            Self::D3dmetalUser => "d3dmetal-user",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.id() == s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_roundtrip() {
        for b in GraphicsBackend::ALL {
            assert_eq!(GraphicsBackend::parse(b.id()), Some(b));
            let json = serde_json::to_string(&b).unwrap();
            assert_eq!(json, format!("\"{}\"", b.id()));
        }
    }
}
