// SPDX-License-Identifier: MIT
// 曲面细分里那个固定的细分器，写成 Metal 着色语言：一块面按细分数铺出哪些点、怎么连成三角形、领头的是哪个角。
// 依据：公开的 D3D11.3 功能规格第 11 章（细分数怎么夹、16 位小数的定点、每条边对称、带小数时哪几个点在挪），
// 规格没写死的（点取哪个近似值、过渡带按什么次序连、对角线朝哪边）照真 Windows 倒出来的数据推（手册 v5-87），微软公开的参考代码没看。
// 每个三角形、每个点都能单独算出来（不用从头数），一块面才能分给几十条线程、几十个线程组一起做。
// 前面要先有 KDOMAIN（2 等值线、3 三角形、4 四边形）和 KWAY（1 整数、2 二的幂、3 奇数带小数、4 偶数带小数）两个常量；拿 C++ 编也行（测试用）。
#pragma once
namespace kdxil {
static const char TESSELLATOR[] = R"TESS(
constant constexpr uint KONE = 65536u; // 定点的 1
constant constexpr uint KSIDES = KDOMAIN == 3 ? 3u : 4u;
constant constexpr uint KPOINTS = 256u, KTRIANGLES = 512u; // 一个网格线程组最多出几个点、几个三角形（Metal 的上限）
constant constexpr uint KDEEP = 3u; // 分组的时候一组管一条边的几圈：最外三圈 65 + 63 + 61 + 59 个点、126 + 122 + 118 个三角形，正好装得下

// 一条边怎么切：n 段。带小数的，是「少两段的等分」和「多两段的等分」按 fr 掺起来的；s 是新添的那一点插在第几个后面
struct KCut { ushort n, fr, fi, ci, s; };
struct KTess { KCut edge[4], in[2]; }; // 等值线：in[0].n 是几条，edge[0] 是一条怎么切

static inline KCut kcut(uint t) // t 是夹好的细分数，16 位小数
{
    KCut c;
    if (KWAY < 3) {
        const uint n = t >> 16;
        c.n = ushort(n), c.fr = 0, c.ci = 0, c.s = 64;
        c.fi = ushort(min((KONE + n / 2u) / n, 65535u)); // 只切一段的用不到
        return c;
    }
    const bool odd = KWAY == 3;
    const uint h = ((t + 1u) >> 1) + (odd ? KONE / 2u : 0u), fl = h >> 16, fr = h & 65535u;
    const uint f = 2u * fl - (odd ? 1u : 0u), more = f + 2u, halved = odd ? fl - 1u : fl;
    c.n = ushort(fr ? more : f), c.fr = ushort(fr);
    c.fi = ushort(min((KONE + f / 2u) / max(f, 1u), 65535u)), c.ci = ushort((KONE + more / 2u) / more);
    c.s = ushort(!fr ? 64u : halved ? 2u * (halved - (1u << (31u - clz(halved)))) + 1u : 0u);
    return c;
}
static inline uint kcut_at(KCut c, uint i) // 第 i 个点在哪：两头对称
{
    const uint n = c.n, k = min(i, n - i);
    if (2u * i == n) return KONE / 2u;
    const uint v = ((k - (k > c.s ? 1u : 0u)) * c.fi * (KONE - c.fr) + k * c.ci * c.fr + KONE / 2u) >> 16;
    return 2u * i < n ? v : KONE - v;
}
static inline bool knan(float f) { return (as_type<uint>(f) & 0x7fffffffu) > 0x7f800000u; } // 按位看：编译器可能当作没有 NaN
static inline uint kclamp(float f, float low, float high)
{
    const float v = knan(f) ? low : clamp(f, low, high);
    return uint(rint((KWAY < 3 ? ceil(v) : v) * 65536.0f));
}
// 外壳着色器给的细分数 → 每条边怎么切。整块不要的答 false（哪条边的细分数不大于 0 或者是 NaN）
static inline bool ktess(thread const float *edge, thread const float *inside, thread KTess &t)
{
    const float low = KWAY == 4 ? 2.0f : 1.0f, high = KWAY == 3 ? 63.0f : 64.0f;
    const uint edges = KDOMAIN == 2 ? 2u : KSIDES;
    for (uint k = 0; k < edges; k++)
        if (as_type<uint>(edge[k]) - 1u >= 0x7f800000u) return false;
    if (KDOMAIN == 2) {
        for (uint k = 0; k < 4u; k++) t.edge[k] = kcut(kclamp(edge[1], low, high));
        t.in[0] = t.in[1] = t.edge[0];
        t.in[0].n = ushort(ceil(clamp(edge[0], 1.0f, 64.0f)));
        return true;
    }
    uint e[4], i[2], most = 0;
    for (uint k = 0; k < 4u; k++) e[k] = kclamp(edge[k < KSIDES ? k : 0u], low, high), most = max(most, e[k]);
    for (uint k = 0; k < 2u; k++) i[k] = kclamp(inside[KDOMAIN == 4 ? k : 0u], low, high), most = max(most, i[k]);
    // 哪怕只有一条边要切，里头也得有一圈
    if (most > KONE)
        for (uint k = 0; k < 2u; k++) i[k] = max(i[k], KWAY < 3 ? 2u * KONE : KWAY == 3 ? KONE + 1u : i[k]);
    for (uint k = 0; k < 4u; k++) t.edge[k] = kcut(e[k]);
    for (uint k = 0; k < 2u; k++) t.in[k] = kcut(i[k]);
    return true;
}

// 四边形的第 0、2 条边顺着 v，第 1、3 条顺着 u。最外一圈是第 0 圈（照边的细分数切），往里一圈一圈照里头的细分数切，每圈每条边少两段
static inline uint kinner(thread const KTess &t, uint k) { return KDOMAIN == 4 && !(k & 1u) ? t.in[1].n : t.in[0].n; }
static inline uint kleast(thread const KTess &t) { return KDOMAIN == 4 ? min(t.in[0].n, t.in[1].n) : t.in[0].n; }
static inline uint kmost(thread const KTess &t) { return KDOMAIN == 4 ? max(t.in[0].n, t.in[1].n) : t.in[0].n; }
static inline uint kbands(thread const KTess &t) { return kleast(t) / 2u; } // 相邻两圈之间的带子有几圈
static inline uint klength(thread const KTess &t, uint r, uint k) { return r ? kinner(t, k) - 2u * r : t.edge[k].n; }

// 第 r 圈第 k 条边上第 j 个点的坐标
static inline uint3 kplace(thread const KTess &t, uint r, uint k, uint j)
{
    if (KDOMAIN == 2) { // 第 r 条线上第 j 个。隔多远总按整数切，也是两头对称；头一条在 0，最后一条不到 1
        const uint n = t.in[0].n, size = (KONE + n / 2u) / n;
        return uint3(kcut_at(t.edge[0], j), 2u * r == n ? KONE / 2u : 2u * r < n ? r * size : KONE - (n - r) * size, 0u);
    }
    if (KDOMAIN == 4) {
        const KCut along = r ? (k & 1u ? t.in[0] : t.in[1]) : t.edge[k], across = k & 1u ? t.in[1] : t.in[0];
        const uint p = kcut_at(along, r + j), e = r ? kcut_at(across, r) : 0u;
        return k == 0 ? uint3(e, KONE - p, 0u) : k == 1 ? uint3(p, e, 0u) : k == 2 ? uint3(KONE - e, p, 0u) : uint3(KONE - p, KONE - e, 0u);
    }
    if (!r) {
        const uint p = kcut_at(t.edge[k], j), q = KONE - p;
        return k == 0 ? uint3(0u, q, p) : k == 1 ? uint3(p, 0u, q) : uint3(q, p, 0u);
    }
    const uint n = t.in[0].n;
    if (2u * r == n) k = 0u, j = 0u;                   // 正中一个点
    else if (j == n - 2u * r) k = (k + 1u) % 3u, j = 0u; // 角上的归下一条边
    const uint away = (kcut_at(t.in[0], r) * 43690u + KONE / 2u) >> 16, halved = (away + 1u) >> 1; // 离那条边多远：三分之二
    const uint at = kcut_at(t.in[0], k == 1u ? r + j : n - r - j) - halved, rest = KONE - away - at;
    return k == 0 ? uint3(away, at, rest) : k == 1 ? uint3(at, away, rest) : uint3(at, rest, away);
}

// ---- 一块面里的点从外往里一圈一圈排号 ----
static inline uint kround(thread const KTess &t, uint r) // 第 r 圈一圈几个点（最里头缩成一条线、一个点的另算）
{
    if (!r) return t.edge[0].n + t.edge[1].n + t.edge[2].n + (KDOMAIN == 4 ? t.edge[3].n : 0u);
    return KDOMAIN == 4 ? 2u * (t.in[0].n + t.in[1].n) - 8u * r : 3u * t.in[0].n - 6u * r;
}
static inline uint kstart(thread const KTess &t, uint r) // 第 r 圈头一个点是第几个
{
    if (!r) return 0u;
    return kround(t, 0u) + (KDOMAIN == 4 ? (r - 1u) * 2u * (t.in[0].n + t.in[1].n) - 4u * r * (r - 1u) : 3u * ((r - 1u) * t.in[0].n - r * (r - 1u)));
}
static inline uint knumber(thread const KTess &t, uint r, uint k, uint j) // 第 r 圈第 k 条边第 j 个点在这一圈里是第几个
{
    if (r && 2u * r == kleast(t)) { // 缩成一条线或者一个点
        const uint u = klength(t, r, 1u), v = klength(t, r, 0u), d = max(u, v);
        if (KDOMAIN == 3 || !d) return 0u;
        return v ? (k == 0u ? j : k == 1u ? d : k == 2u ? d - j : 0u) : (k == 1u ? j : k == 2u ? d : k == 3u ? d - j : 0u);
    }
    uint at = j;
    for (uint one = 0; one < k; one++) at += klength(t, r, one);
    return at == kround(t, r) ? 0u : at;
}
static inline uint kpoints(thread const KTess &t) // 一共几个点
{
    if (KDOMAIN == 2) return t.in[0].n * (t.edge[0].n + 1u);
    const uint least = kleast(t), r = least / 2u;
    return !r ? kround(t, 0u) : kstart(t, r) + (least & 1u ? kround(t, r) : kmost(t) - least + 1u);
}
static inline uint3 kpoint(thread const KTess &t, uint i) // 第 i 个点：画成点的时候用
{
    if (KDOMAIN == 2) return kplace(t, i / (t.edge[0].n + 1u), 0u, i % (t.edge[0].n + 1u));
    const uint last = kbands(t);
    uint r = 0u;
    while (r < last && i >= kstart(t, r + 1u)) r++;
    i -= kstart(t, r);
    if (r && 2u * r == kleast(t)) return kplace(t, r, klength(t, r, 0u) ? 0u : 1u, i);
    uint k = 0u;
    while (k + 1u < KSIDES && i >= klength(t, r, k)) i -= klength(t, r, k), k++;
    return kplace(t, r, k, i);
}

// ---- 两圈之间的带子 ----
// 外排 m 段、里排 n - 2 段（n 是里圈的细分数）。前一半里，外排的第几段、里排的第几段按「先对半、再对半的对半」的次序各占一格，
// 照格子从左到右连；正中间剩下的（单数段的）居中；后一半和前一半对称
constant constexpr uint KEVERY[6] = { 0x1u, 0x10001u, 0x1010101u, 0x11111111u, 0x55555555u, 0xffffffffu }; // 每 32、16、8、4、2、1 格一个
static inline uint kslots(uint count) // 头 count 段各占 32 格里的哪一格
{
    if (count < 2u) return count;
    const uint level = 31u - clz(count - 1u), size = 16u >> level, end = 2u * size * (count - (1u << level));
    return KEVERY[level] | (KEVERY[level + 1u] & ~KEVERY[level] & (end >= 32u ? ~0u : (1u << end) - 1u));
}
// 第 i 个三角形的三个点：外排第几个，里排的加 KINNER
constant constexpr uint KINNER = 256u;
static inline uint3 kstep(uint m, uint n, bool outermost, uint i)
{
    const uint a = m / 2u, b = n / 2u, front = a + b - 1u, all = m + n - 2u;
    const bool back = i >= all - front;
    bool in, turn; // 两个点在里排的，还是在外排的；从最后那个点领头
    uint o, p;     // 外排、里排各走到第几个点
    if (i < front || back) {
        const uint x = back ? all - 1u - i : i, os = kslots(a), is = kslots(b) & ~1u;
        uint s = 0u;
        for (uint halved = 16u; halved; halved >>= 1) {
            const uint below = (1u << (s + halved)) - 1u;
            if (popcount(os & below) + popcount(is & below) <= x) s += halved;
        }
        const uint below = (1u << s) - 1u;
        o = popcount(os & below), p = popcount(is & below);
        in = (is >> s & 1u) && o + p == x; // 同一格里，里排的在先
        if (!in) p += is >> s & 1u;
        if (back) o = m - o - (in ? 0u : 1u), p = n - 2u - p - (in ? 1u : 0u);
        turn = outermost ? in : back && (in || o + 1u != m);
    } else {
        in = (n & 1u) && i == front;
        o = a, p = b - 1u + (in ? 0u : n & 1u);
        turn = outermost;
    }
    const uint3 v = in ? uint3(o, KINNER + p + 1u, KINNER + p) : uint3(o, o + 1u, KINNER + p);
    return turn ? v.zxy : v;
}
static inline uint kbandstart(thread const KTess &t, uint r) // 第 r 圈带子以前一共几个三角形
{
    if (!r) return 0u;
    const uint around = KDOMAIN == 4 ? 2u * (t.in[0].n + t.in[1].n) : 3u * t.in[0].n;
    return kround(t, 0u) + around - 2u * KSIDES + (r - 1u) * 2u * (around - KSIDES * (r + 1u));
}
// 最里头剩下的：细分数是单数的，三角形剩一个小三角形，四边形剩一条格子（哪个方向段数多就顺着哪个方向）。答的是最里面那一圈的第几个点
static inline uint kmiddles(thread const KTess &t) { return !(kleast(t) & 1u) ? 0u : KDOMAIN == 3 ? 1u : 2u * (kmost(t) - kleast(t) + 1u); }
static inline uint3 kmiddle(thread const KTess &t, uint i)
{
    if (KDOMAIN == 3) return uint3(0u, 1u, 2u);
    const uint r = kbands(t), u = klength(t, r, 1u), v = klength(t, r, 0u), c = i / 2u;
    const bool second = i & 1u;
    if (!r) return second ? uint3(2u, 3u, 0u) : uint3(1u, 2u, 0u); // 整块没切
    if (u > v) { // 从左到右。下面一排的点从 1 数起，上面一排从 0 倒着数
        const uint x0y1 = c ? 2u * u + 2u - c : 0u, x1y1 = 2u * u + 1u - c;
        return second ? uint3(x0y1, c + 2u, x1y1) : uint3(x0y1, c + 1u, c + 2u);
    }
    const uint l = v - 1u - c, h = l + 1u; // 从上往下。左边一排（x 小的）从 0 数，越往下越大；右边一排倒过来
    const uint x0l = v - l, x0h = v - h, x1l = v + 1u + l, x1h = v + 1u + h;
    if (!(v & 1u)) return second ? uint3(x1h, x0l, x1l) : uint3(x1h, x0h, x0l);
    if (2u * l + 1u == v) return second ? uint3(x0h, x0l, x1l) : uint3(x0h, x1l, x1h);
    return second ? uint3(x1h, x0l, x1l) : uint3(x0h, x0l, x1h);
}
static inline uint ktriangles(thread const KTess &t) { return kbandstart(t, kbands(t)) + kmiddles(t); } // 一共几个三角形

// ---- 分给几个网格线程组 ----
// 装得下的一整块一组，点不重算；装不下的一组管一条边的 KDEEP 圈，最里头剩下的单独一组
static inline bool kwhole(thread const KTess &t) { return kpoints(t) <= KPOINTS && ktriangles(t) <= KTRIANGLES; }
static inline uint kgroups(thread const KTess &t) { return kwhole(t) ? 1u : (kbands(t) + KDEEP - 1u) / KDEEP * KSIDES + (kleast(t) & 1u); }
static inline uint klines(thread const KTess &t) { return KPOINTS / (t.edge[0].n + 1u); } // 等值线画成线：一组几条
struct KChunk { uint r, k, bands, points, triangles; bool whole; }; // 从第几圈起、哪条边、管几圈
static inline KChunk kchunk(thread const KTess &t, uint group)
{
    KChunk c;
    c.whole = kwhole(t), c.r = group / KSIDES * KDEEP, c.k = group % KSIDES;
    if (c.whole) {
        c.r = c.k = 0u, c.bands = kbands(t), c.points = kpoints(t), c.triangles = ktriangles(t);
        return c;
    }
    if (c.r >= kbands(t)) { // 最里头剩下的
        c.r = kbands(t), c.k = 0u, c.bands = 0u, c.points = kround(t, c.r), c.triangles = kmiddles(t);
        return c;
    }
    c.bands = min(KDEEP, kbands(t) - c.r), c.points = klength(t, c.r, c.k) + 1u, c.triangles = 0u;
    for (uint r = c.r; r < c.r + c.bands; r++) c.points += klength(t, r + 1u, c.k) + 1u, c.triangles += klength(t, r, c.k) + kinner(t, c.k) - 2u * r - 2u;
    return c;
}
static inline uint3 kchunk_point(thread const KTess &t, KChunk c, uint i) // 这一组的第 i 个点在哪
{
    if (c.whole) return kpoint(t, i);
    if (!c.bands) return kpoint(t, kstart(t, c.r) + i);
    uint r = c.r;
    while (i > klength(t, r, c.k)) i -= klength(t, r, c.k) + 1u, r++;
    return kplace(t, r, c.k, i);
}
static inline uint3 kchunk_triangle(thread const KTess &t, KChunk c, uint i) // 这一组的第 i 个三角形是哪三个点
{
    if (c.whole && i >= kbandstart(t, c.bands)) return kmiddle(t, i - kbandstart(t, c.bands)) + kstart(t, c.bands);
    if (!c.bands) return kmiddle(t, i);
    uint r = c.r, k = c.k, base = 0u;
    if (c.whole) {
        while (i >= kbandstart(t, r + 1u)) r++;
        i -= kbandstart(t, r);
    }
    for (;;) { // 整块的：这一圈的哪条边；一条边的：第几圈
        const uint m = klength(t, r, k), all = m + kinner(t, k) - 2u * r - 2u;
        if (i < all) break;
        i -= all;
        if (c.whole) k++;
        else base += m + 1u, r++;
    }
    const uint m = klength(t, r, k);
    const uint3 v = kstep(m, kinner(t, k) - 2u * r, !r, i);
    if (!c.whole) return uint3(base) + select(v, v - KINNER + m + 1u, v >= KINNER);
    uint3 at;
    for (uint one = 0; one < 3u; one++)
        at[one] = v[one] >= KINNER ? kstart(t, r + 1u) + knumber(t, r + 1u, k, v[one] - KINNER) : kstart(t, r) + knumber(t, r, k, v[one]);
    return at;
}
)TESS";
} // namespace kdxil
