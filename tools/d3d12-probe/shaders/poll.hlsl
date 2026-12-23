// SPDX-License-Identifier: MIT
// 两组来回传球：轮到自己就把二十格都加一下，轮不到就等到对方加过，一共二十下；每回最多看两百万眼，全等到了在 said 的头一个数里记一下。
// 读要是读到的一直是旧数（被编译器挪到循环外面，或者一直读自己那颗核心缓存里的），头几次等就过不去：对方要先看到我加的才会加。
// 只在 native.mm 里跑：两组是不是同时在跑，真 Windows 不保证。用老编译器 fxc 编（cs_5_0、-Od）：优化开着的话，圈里没有写的，它自己先把读挪出去了。
// 数是经另一个寄存器加的：等的那一个上自己没做过原子。
// 平常的一直看同一格；EACH 是里圈挨个看八格，取最小的，外圈等着；RING 是转着看八格，每圈换一格；QUEUE 是第几下就看第几格，等到了才换。
// 后两样一共只有一层圈：外面再套一层的话，外层每圈都从头看起，光凭那一层就该隔了
RWByteAddressBuffer said : register(u0);
globallycoherent RWTexture2D<uint> page : register(u1);
globallycoherent RWByteAddressBuffer raw : register(u2);
RWTexture2D<uint> page_too : register(u3); // 和 u1 是同一张
RWByteAddressBuffer raw_too : register(u4); // 和 u2 是同一块
#ifdef PAGE
#define COUNT(i) InterlockedAdd(page_too[uint2(i, 0)], 1)
#define SEEN(i) page[uint2(i, 0)]
#else
#define COUNT(i) raw_too.InterlockedAdd(4 * (i), 1)
#define SEEN(i) raw.Load(4 * (i))
#endif
[numthreads(1, 1, 1)]
void cs_poll(uint group : SV_GroupID)
{
    uint n = 0, turn = 0, i;
#if defined(RING) || defined(QUEUE)
#ifdef RING
#define WHERE (n % 8)
#else
#define WHERE turn
#endif
    [loop] for (; turn < 20 && n < 2000000; n++) {
        if (turn % 2 == group) {
            [loop] for (i = 0; i < 20; i++) COUNT(i);
            turn++;
        } else if (SEEN(WHERE) > turn) turn++;
    }
#else
    [loop] for (; turn < 20 && n < 2000000; turn++) {
        if (turn % 2 == group) {
            [loop] for (i = 0; i < 20; i++) COUNT(i);
        } else {
#ifdef EACH
            [loop] for (n = 0; n < 2000000; n += 8) {
                uint least = ~0u;
                [loop] for (i = 0; i < 8; i++) least = min(least, SEEN(i));
                if (least > turn) break;
            }
#else
            [loop] for (n = 0; n < 2000000; n++)
                if (SEEN(0) > turn) break;
#endif
        }
    }
#endif
    said.InterlockedAdd(0, n < 2000000);
}
