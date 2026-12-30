// SPDX-License-Identifier: LGPL-2.1-or-later
// 苹果 MTLDrawable.addPresentedHandler:、CAMetalDrawable.texture。取到 drawable 时还没开始画。
// 在提交显示的回调里才交纹理。图层拆掉的不要再交，不强留 drawable 本身。
#import <Metal/MTLTexture.h>
#import <QuartzCore/CAMetalLayer.h>

void keainie_after_present(id<CAMetalDrawable> drawable, void (*done)(void *, void *)) {
    __weak CAMetalLayer *weak = drawable.layer;
    id<MTLTexture> texture = drawable.texture;
    [drawable addPresentedHandler:^(id<MTLDrawable> frame) {
        CAMetalLayer *layer = weak;
        if (layer) done((__bridge void *)layer, (__bridge void *)texture);
    }];
}

// 苹果 MTLTexture.framebufferOnly 为真时不允许用 blit 读回。
bool keainie_can_read(id<MTLTexture> texture) {
    return texture && !texture.framebufferOnly;
}
