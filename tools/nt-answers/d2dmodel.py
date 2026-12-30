# SPDX-License-Identifier: MIT
"""B151。以 d2dpixels.h 的两张输入复算滤波样点和自定义图的整图校验和，不运行 GPU。"""

import math
from pathlib import Path
import struct

from d2dcheck import rows, samples


def source(x, y, second=False, hard=False):
    if hard:
        x, y = max(0, min(31, x)), max(0, min(31, y))
    if not (0 <= x < 32 and 0 <= y < 32):
        return (0,) * 4
    if second:
        alpha = 255 if y < 12 else x * 8
        rgb = (x, 31 - x, y)
    else:
        alpha = 0 if x < 7 else 144 if x < 19 else 255 - y * 4
        rgb = (31 - y, y, 31 - x)
    return tuple(alpha * c // 31 / 255 for c in rgb) + (alpha / 255,)


def linear(x):
    i = math.floor(x)
    return [(i, i + 1 - x), (i + 1, x - i)]


def cubic(x, step=1):
    # 先按面积缩小，再按 Catmull-Rom 核插值。
    x = (x + 0.5) / step - 0.5
    i = math.floor(x)
    f = x - i
    g = 1 - f
    w = [-0.5*f*g*g, 1+f*f*(1.5*f-2.5), 1+g*g*(1.5*g-2.5), -0.5*g*f*f]
    return [(step*(i+k-1)+j, w[k]/step) for k in range(4) for j in range(step)]


def sample(xx, yy, hard=False):
    result = [0.0] * 4
    for x, u in xx:
        for y, v in yy:
            for i, value in enumerate(source(x, y, hard=hard)):
                result[i] += u * v * value
    return result


def weights(sigma, radius, passes=0):
    w = {i: math.exp(-0.5*(i/sigma)**2) for i in range(-radius, radius+1)}
    for _ in range(passes):
        w = {i: (w.get(i-1, 0) + 4*w.get(i, 0) + w.get(i+1, 0))/6
             for i in range(min(w)-1, max(w)+2)}
    total = sum(w.values())
    return [(i, value / total) for i, value in w.items()]


def blur(x, y, kernel, hard=False):
    if hard and not (0 <= x < 32 and 0 <= y < 32):
        return [0] * 4
    return sample([(x+i, w) for i, w in kernel], [(y+i, w) for i, w in kernel], hard)


def shadow(x, y):
    a = blur(x, y, weights(2, 5))[3] * 0.75
    return [a * 0.25, 0, a * 0.5, a]


def directional(x, y):
    theta = math.radians(35)
    c = [0.0] * 4
    for i, w in weights(3, 9):
        pixel = sample(linear(x + i*math.cos(theta)), linear(y - i*math.sin(theta)))
        for k in range(4):
            c[k] += w * pixel[k]
    return c


def affine(x, y, kernel):
    x, y = x - 4, y - 0.5
    return sample(kernel((1.125*x + 0.125*y)/0.875 - 0.5),
                  kernel((-0.25*x + 0.75*y)/0.875 - 0.5))


def multi(x, y):
    points = [(-1, -3), (3, -1), (-3, 1), (1, 3)]
    colors = [affine(x+i/8, y+j/8, linear) for i, j in points]
    return [sum(v)/4 for v in zip(*colors)]


def region(x, y):
    # d2ddraw/region 在 (9.5,12.25) 放置从 (4,3) 开始的矩形。
    pix = sample([(i, w) for i, w in linear(x+10.5) if 4 <= i < 24],
                 [(i, w) for i, w in linear(y+6.75) if 3 <= i < 29])
    luma = sum(a*b for a, b in zip(pix, (0.213, 0.715, 0.072)))
    return [0.625*luma + 0.375*v for v in pix[:3]] + [pix[3]]


def check_draw(ref):
    cases = {
        "Shadow/0": shadow,
        "DirectionalBlur/0": directional,
        "2DAffineTransform/2": lambda x, y: affine(x, y, cubic),
        "2DAffineTransform/3": multi,
        "Scale/1": lambda x, y: sample(cubic((x+0.5)/1.25-0.5), cubic((y+0.5)/0.625-0.5, 2)),
        "region/0": region,
    }
    for mode in (0, 1, 3, 4):
        kernel = weights(2.5, 7, 2 if mode == 3 else 1)
        cases[f"GaussianBlur/{mode}"] = lambda x, y, w=kernel, h=mode >= 3: blur(x, y, w, h)
    check_samples(ref, cases)


def check_default_blur(ref):
    # 真 Windows d2dprops 的默认值和 d2dround2 的标准差 3、均衡、软边。
    # 以 32×32 输入的 [-11,43] 为界，用两种目标的样点拟合对称核。
    taps = (.1326, .1166, .1001, .0817, .0618, .0341, .0185, .0104, .0050, .0023, .0018, .0014)
    kernel = [(i, taps[abs(i)]) for i in range(-11, 12)]
    if not math.isclose(sum(w for _, w in kernel), 1):
        raise ValueError("默认模糊核的总权重应为一")
    check_samples(ref, {"GaussianBlur/1": lambda x, y: blur(x, y, kernel)})

    # Learn「Shadow effect」，d2dround2/Shadow/1。默认黑色只留下模糊的 alpha。
    check_samples(ref, {"Shadow/1": lambda x, y: [0, 0, 0, blur(x, y, kernel)[3]]})
    return kernel


def check_graph(ref, kernel):
    # d2ddraw/graph：饱和度不动 alpha。两遍均衡核之间按中间纹理的精度舍入。
    # 输入是 32×32，软边向两边各扩 11。分轴求和，第二遍只求 64 个样点。
    from functools import lru_cache

    @lru_cache(None)
    def row(x, y):
        return sum(source(x+i, y)[3]*w for i, w in kernel)

    @lru_cache(None)
    def middle(x, y, half):
        a = sum(row(x, y+i)*w for i, w in kernel)
        return struct.unpack("e", struct.pack("e", a))[0] if half else round(a*255)/255

    def alpha(x, y, half):
        return sum(middle(x+i, y+j, half)*u*v for i, u in kernel for j, v in kernel)

    for half, fmt in enumerate(("bgra8", "rgba16f")):
        got = [alpha(x, y, half) for y in range(-12, 45, 8) for x in range(-12, 45, 8)]
        if not half:
            got = [round(a*255) for a in got]
        else:
            got = struct.unpack("64e", struct.pack("64e", *got))
        expected = samples(ref[f"{fmt}/graph/pixels"], half)
        error = max(abs(x-y) for x, y in zip(got, expected[3::4]))
        print(fmt, "graph", round(error, 6))
        if error > (0.01 if half else 2) or any(expected[i] for i in range(256) if i%4 != 3):
            raise ValueError("graph")


def check_dissolve(ref):
    # Learn「Blend effect」给出选择规则，没指定随机数序列。另报逐点差，不修改判卷。
    def threshold(x, y):
        h = (x*2654435761 + y*2246822519 + 1) & 0xffffffff
        h = ((h ^ (h >> 16))*3266489917) & 0xffffffff
        h = ((h ^ (h >> 13))*2654435761) & 0xffffffff
        return (h >> 8) / 16777216

    grid = [threshold(x, y) for y in range(-128, 128) for x in range(-128, 128)]
    counts = [sum(t < k/4 for t in grid) for k in range(5)]
    print("Blend/4", counts)
    if counts[0] or counts[-1] != len(grid) or any(abs(n/len(grid)-i/4) > .01 for i, n in enumerate(counts)):
        raise ValueError("溶解覆盖率异常")
    truth = samples(ref["rgba16f/Blend/4/pixels"], True)
    wrong = []
    for i in range(64):
        x, y = i%8*8-12, i//8*8-12
        a, b = source(x, y), source(x, y, True)
        chosen = [v/b[3] for v in b] if threshold(x, y) < b[3] else a
        if any(abs(u-v) > .01 for u, v in zip(chosen, truth[i*4:i*4+4])):
            wrong.append((x, y))
    print("Blend/4 半浮点超差的输入坐标", wrong)


def check_black_point(ref):
    # d2dround2/Brightness/2。不能把浮点的负值截断，BGRA8 在写入时量化。
    def black(x, y):
        r, g, b, a = source(x, y)
        return [(c-a*.125)/.875 for c in (r, g, b)] + [a]

    check_samples(ref, {"Brightness/2": black})


def check_samples(ref, cases):
    for key, func in cases.items():
        rgba = [func(x, y) for y in range(-12, 45, 8) for x in range(-12, 45, 8)]
        bgra = [max(0, min(255, round(p[i]*255))) for p in rgba for i in (2, 1, 0, 3)]
        full = [v for p in rgba for v in p]
        ref8 = samples(ref[f"bgra8/{key}/pixels"], False)
        ref16 = samples(ref[f"rgba16f/{key}/pixels"], True)
        err8 = max(abs(x-y) for x, y in zip(bgra, ref8))
        err16 = max(abs(x-y) for x, y in zip(full, ref16))
        print(key, err8, round(err16, 6))
        if err8 > 2 or err16 > 0.01:
            raise ValueError(key)


def f32(x):
    return struct.unpack("f", struct.pack("f", x))[0]


def check_custom(ref):
    # d2dcustom 的单精度纹理读取、着色器运算和 UNORM 最近偶数舍入。
    for key in ("pixel/changed", "pair/first", "source/first", "blend/first", "vertex/first"):
        image = bytearray(64 * 64 * 4)
        for y in range(32):
            for x in range(32):
                a = list(map(f32, source(x, y)))
                b = list(map(f32, source(x, y, True)))
                if key == "pixel/changed":
                    c = [z*0.5 for z in a[:3]] + [a[3]]
                elif key == "pair/first":
                    c = [f32(u+v)*0.5 for u, v in zip(a, b)]
                elif key == "blend/first":
                    c = [f32(u*(1-b[3])+v) for u, v in zip(a, b)]
                elif key == "vertex/first" and x >= y:
                    continue
                else:
                    c = [0.25, 0.75, 0.5, 1]
                pos = 4*((y+16)*64+x+16)
                image[pos:pos+4] = bytes(round(f32(c[i]*255)) for i in (2, 1, 0, 3))
        h = 2166136261
        for byte in image:
            h = (h ^ byte) * 16777619 & 0xffffffff
        print(key, f"{h:08x}")
        if f"{h:08x}" != ref[key+"/fnv"]:
            raise ValueError(key)


if __name__ == "__main__":
    directory = Path(__file__).parent
    check_custom(rows(directory / "d2dcustom/windows-2025.tsv", False))
    draw = rows(directory / "d2ddraw/windows-2025.tsv", False)
    more = rows(directory / "d2dround2/windows-2025.tsv", False)
    check_draw(draw)
    check_graph(draw, check_default_blur(more))
    check_black_point(more)
    check_dissolve(draw)
