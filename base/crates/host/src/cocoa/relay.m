// SPDX-License-Identifier: LGPL-2.1-or-later
// 苹果 NSMachBootstrapServer、NSMachPort、mach_msg、IOSurfaceCreateMachPort。
// 只有同一环境的 peer 才拿到本次随机端口名。名字只在接头时用，画面不设成全局可查。
// 同 notifications.m，普通程序启动不装 Foundation。端口由各自一端强持有。
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#import <mach/mach.h>
#import <objc/runtime.h>
#define K(name) ((Class)objc_getClass(#name))

// 这两个 Foundation 类是公开的旧接口。只用本机名字，不用网络端口。
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
void *keainie_frame_port(const char *key, bool listen) {
    @autoreleasepool {
        NSString *name = [K(NSString) stringWithUTF8String:key];
        NSMachBootstrapServer *server = [K(NSMachBootstrapServer) sharedInstance];
        NSMachPort *port;
        if (listen) {
            port = [K(NSMachPort) new];
            if (!port || ![server registerPort:port name:name]) return NULL;
        } else {
            port = (NSMachPort *)[server portForName:name];
        }
        return (__bridge_retained void *)port;
    }
}
void keainie_frame_close(void *ref) {
    @autoreleasepool {
        NSMachPort *port = (__bridge_transfer NSMachPort *)ref;
        [port invalidate];
    }
}
#pragma clang diagnostic pop

typedef struct {
    mach_msg_header_t head;
    mach_msg_body_t body;
    mach_msg_port_descriptor_t frame;
} Packet;

// 用 COPY_SEND，成败都由调用者还掉自己的发送权。对方来不及收时丢帧，不等主线程。
bool keainie_frame_send(void *ref, mach_port_t surface) {
    NSMachPort *port = (__bridge NSMachPort *)ref;
    Packet msg = {
        .head = {.msgh_bits = MACH_MSGH_BITS_COMPLEX | MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0),
                 .msgh_remote_port = port.machPort, .msgh_size = sizeof(Packet), .msgh_id = 352},
        .body.msgh_descriptor_count = 1,
        .frame = {.name = surface, .disposition = MACH_MSG_TYPE_COPY_SEND, .type = MACH_MSG_PORT_DESCRIPTOR}
    };
    mach_msg_return_t result = mach_msg(&msg.head, MACH_SEND_MSG | MACH_SEND_TIMEOUT, sizeof(Packet), 0,
                                        MACH_PORT_NULL, 0, MACH_PORT_NULL);
    mach_port_deallocate(mach_task_self(), surface);
    return result == MACH_MSG_SUCCESS;
}

// 最多等一小会儿，回去看交换链还在不在。收到的权利只有这一个交给调用者。
int keainie_frame_receive(void *ref, mach_port_t *surface) {
    NSMachPort *port = (__bridge NSMachPort *)ref;
    struct { Packet msg; mach_msg_max_trailer_t trailer; } buffer = {0};
    Packet *p = &buffer.msg;
    mach_msg_return_t result = mach_msg(&p->head, MACH_RCV_MSG | MACH_RCV_TIMEOUT, 0, sizeof(buffer),
                                       port.machPort, 100, MACH_PORT_NULL);
    if (result == MACH_RCV_TIMED_OUT) return 0;
    if (result != MACH_MSG_SUCCESS) return -1;
    if (p->head.msgh_size != sizeof(*p) || p->head.msgh_id != 352 || p->head.msgh_remote_port ||
        !(p->head.msgh_bits & MACH_MSGH_BITS_COMPLEX) || p->body.msgh_descriptor_count != 1 ||
        p->frame.type != MACH_MSG_PORT_DESCRIPTOR || p->frame.disposition != MACH_MSG_TYPE_PORT_SEND) {
        mach_msg_destroy(&p->head);
        return -1;
    }
    *surface = p->frame.name;
    return 1;
}

void keainie_frame_release(mach_port_t port) {
    mach_port_deallocate(mach_task_self(), port);
}

// MTLBlitCommandEncoder.copyFromTexture:toTexture: 要求格式和大小相同。
bool keainie_frame_copy(id<MTLCommandQueue> queue, id<MTLTexture> src, id<MTLTexture> dest) {
    if (!src || !dest || src.framebufferOnly || src.device != dest.device ||
        src.pixelFormat != dest.pixelFormat || src.width != dest.width || src.height != dest.height) return false;
    id<MTLCommandBuffer> cmd = [queue commandBuffer];
    id<MTLBlitCommandEncoder> enc = [cmd blitCommandEncoder];
    if (!enc) return false;
    [enc copyFromTexture:src toTexture:dest];
    [enc endEncoding];
    [cmd commit];
    [cmd waitUntilCompleted];
    return cmd.status == MTLCommandBufferStatusCompleted;
}
