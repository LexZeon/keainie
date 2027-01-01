//! 显卡画的图层透不透出底下的窗口。
//!
//! 文档「DwmEnableBlurBehindWindow」「DwmExtendFrameIntoClientArea」：整扇窗口照像素的透明度混。OpenGL、老式的交换链
//! （DXGI_SWAP_EFFECT_DISCARD、SEQUENTIAL）、Direct3D 9 换上来的画面进窗口自己的那一张，也照着混；翻页的交换链
//! （FLIP_*）自己一张，一直不透明（真 Windows 2022、2025，tools/nt-answers/twenty/glasspaint.c）。
//!
//! 图层归谁画、窗口是不是玻璃，两头各自知道一半，都记在图层上（Core Animation Programming Guide
//! 「Key-Value Coding Extensions」：CALayer 收随便什么键），哪头后到都合得上：
//! - [`CLEAR`]：窗口这会儿是不是玻璃。底座记，[`tell`]
//! - [`KEEPS`]：画进来的像素带着自己的透明度。底座的 OpenGL 用 [`keep`] 记；DXMT 的老式交换链自己记（patches/dxmt/0031）

use super::*;

const CLEAR: &str = "keainieClear";
const KEEPS: &str = "keainieKeepsAlpha";

/// 安全：`layer` 是还在的 CALayer
unsafe fn mark(runtime: &Runtime, layer: Id, key: &str, on: bool) {
    let number = send::<extern "C" fn(Id, Id, bool) -> Id>(runtime);
    let number = number(class(runtime, c"NSNumber"), sel(runtime, c"numberWithBool:"), on);
    let set = send::<extern "C" fn(Id, Id, Id, Id)>(runtime);
    set(layer, sel(runtime, c"setValue:forKey:"), number, pasteboard::string(runtime, key));
}

/// 没记过的答 false。安全：同 [`mark`]
unsafe fn marked(runtime: &Runtime, layer: Id, key: &str) -> bool {
    let number = with_object(runtime, layer, c"valueForKey:", pasteboard::string(runtime, key));
    !number.is_null() && answer_bool(runtime, number, c"boolValue")
}

/// 图层所在的窗口是玻璃（或者不是了）
///
/// 安全：`layer` 是还在的 CALayer；外面有自动释放池
pub(super) unsafe fn tell(runtime: &Runtime, layer: Id, clear: bool) {
    mark(runtime, layer, CLEAR, clear);
    if marked(runtime, layer, KEEPS) {
        with_bool(runtime, layer, c"setOpaque:", !clear);
    }
}

/// 画进这个图层的像素带着自己的透明度
///
/// 安全：同 [`tell`]
pub(super) unsafe fn keep(runtime: &Runtime, layer: Id) {
    mark(runtime, layer, KEEPS, true);
    with_bool(runtime, layer, c"setOpaque:", !marked(runtime, layer, CLEAR));
}

/// 视图 `view` 里挂着的那些图层都告诉一遍
///
/// 安全：在主线程上；`view` 是还在的 NSView
pub(super) unsafe fn tell_all(runtime: &Runtime, view: Id, clear: bool) {
    let views = object(runtime, view, c"subviews");
    let count = send::<extern "C" fn(Id, Id) -> u64>(runtime)(views, sel(runtime, c"count"));
    for i in 0..count {
        let at = send::<extern "C" fn(Id, Id, u64) -> Id>(runtime);
        let layer = object(runtime, at(views, sel(runtime, c"objectAtIndex:"), i), c"layer");
        if !layer.is_null() && is_metal(runtime, layer) {
            tell(runtime, layer, clear);
        }
    }
}

/// 是不是 CAMetalLayer。安全：`layer` 是还在的对象
unsafe fn is_metal(runtime: &Runtime, layer: Id) -> bool {
    let kind = send::<extern "C" fn(Id, Id, Id) -> u8>(runtime);
    kind(layer, sel(runtime, c"isKindOfClass:"), class(runtime, c"CAMetalLayer")) != 0
}
