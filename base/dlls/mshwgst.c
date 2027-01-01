/* SPDX-License-Identifier: MIT
 * mshwgst.dll：手势识别库。带「画板」（InkCanvas）的 .NET 程序一建那个控件就去登记表里找它，找不到整个控件建不出来。
 *
 * 登记项（base/crates/nt/src/system_keys.rs）：`HKLM\SOFTWARE\Microsoft\TPG\System Recognizers\<编号>`，值「Recognizer dll」是它在哪。
 * 函数和结构照公开文档「recapis.h」「rectypes.h」「InkApplicationGesture」写；怎么答、认得哪些笔画照真 Windows 的答案
 * （tools/nt-answers/twenty/gestures.c）。认笔画的办法是自己想的，只看几何：先看是不是一个点、是不是圆的，
 * 都不是就把一笔折成几段直线，数拐点、量方向和长短。
 *
 * 没做的：绕圈的两个手势（Curlicue、DoubleCurlicue），文档没写形状，试着画的几种真 Windows 也不认。
 */
#define WIN32_LEAN_AND_MEAN
#include <math.h>
#include <stdlib.h>
#include <windows.h>

#define API __declspec(dllexport) HRESULT WINAPI

/* winerror.h 里的几个，老的头没有 */
#define NOT_RELEVANT ((HRESULT)0x80040232)
#define BAD_PACKET ((HRESULT)0x80040233)
#define TRUNCATED ((HRESULT)0x00040252)
#define NO_PROPERTY ((HRESULT)0x80040241)
#define TOO_SMALL HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)

typedef struct { LONG low, high; int units; FLOAT resolution; } PROPERTY_METRICS;
typedef struct { GUID guid; PROPERTY_METRICS metrics; } PACKET_PROPERTY;
typedef struct { ULONG packet_size, property_count; PACKET_PROPERTY *properties; ULONG button_count; GUID *buttons; } PACKET_DESCRIPTION;
typedef struct { DWORD flags; WCHAR vendor[32], name[64]; WORD languages[64]; } RECO_ATTRS;
typedef struct { GUID guid; USHORT size; BYTE *value; } RECO_LATTICE_PROPERTY;
typedef struct { ULONG count; RECO_LATTICE_PROPERTY **properties; } RECO_LATTICE_PROPERTIES;
typedef struct { int score; WORD type; BYTE *data; ULONG next_column, stroke_count; RECO_LATTICE_PROPERTIES properties; } RECO_LATTICE_ELEMENT;
typedef struct { ULONG key; RECO_LATTICE_PROPERTIES properties; ULONG stroke_count; ULONG *strokes; ULONG element_count; RECO_LATTICE_ELEMENT *elements; } RECO_LATTICE_COLUMN;
typedef struct { ULONG column_count; RECO_LATTICE_COLUMN *columns; ULONG property_count; GUID *properties; ULONG best_count; ULONG *best_columns, *best_indexes; } RECO_LATTICE;
typedef struct { WCHAR low; USHORT count; } CHARACTER_RANGE;

enum { OBJECT_RECOGNIZER = 2, TYPE_WCHAR = 1, UNITS_INCHES = 1, UNITS_CENTIMETERS = 2, STRONG = 0, INTERMEDIATE = 1 };
enum { GESTURES = 0xf000, NONE = 0xf000, SCRATCHOUT = 0xf001, TRIANGLE, SQUARE, STAR, CHECK, CIRCLE = 0xf020, DOUBLE_CIRCLE, SEMICIRCLE_LEFT = 0xf028, SEMICIRCLE_RIGHT,
       CHEVRON = 0xf030, ARROW = 0xf038, STRAIGHT = 0xf058, BACK = 0xf060, LONG_CORNER = 0xf064, CORNER = 0xf068, EXCLAMATION = 0xf0a4, TAP = 0xf0f0, DOUBLE_TAP };

static const CLSID own_id = {0xbed9a940, 0x7d48, 0x48e3, {0x9a, 0x68, 0xf4, 0x88, 0x7a, 0x5a, 0x1b, 0x2e}};
static const GUID packet_x = {0x598a6a8f, 0x52c0, 0x4ba0, {0x93, 0xaf, 0xaf, 0x35, 0x74, 0x11, 0xa5, 0x61}};
static const GUID packet_y = {0xb53f9f75, 0x04e0, 0x4498, {0xa7, 0xee, 0xc3, 0x0d, 0xbb, 0x5a, 0x90, 0x11}};
/* 结果带的两样：热点（两个数）、有几分把握 */
static GUID result_properties[2] = {{0xca6f40dc, 0x5292, 0x452a, {0x91, 0xfb, 0x21, 0x81, 0xc0, 0xbe, 0xc0, 0xde}}, {0x7dfe11a7, 0xfb5d, 0x4958, {0x87, 0x65, 0x15, 0x4a, 0xdf, 0x0d, 0x83, 0x3f}}};
static const CHARACTER_RANGE supported[] = {{0xf001, 5}, {0xf010, 2}, {0xf020, 2}, {0xf028, 2}, {0xf030, 4}, {0xf038, 4}, {0xf058, 4}, {0xf060, 16}, {0xf0a4, 1}, {0xf0f0, 2}};

struct point { double x, y; };
struct stroke { struct point *points; ULONG count; };
struct recognizer { int unused; };
struct context {
    BYTE enabled[32]; /* 0xf000 起 256 个，开着的一位一个 */
    struct stroke *strokes;
    ULONG count;
    BOOL ended, done;
    /* 答出去的那一份，重来或者放掉以前一直在 */
    RECO_LATTICE lattice;
    RECO_LATTICE_COLUMN column;
    RECO_LATTICE_ELEMENT elements[2];
    RECO_LATTICE_PROPERTY hot, sure[2], *lists[2][2];
    LONG hot_point[2], confidence[2];
    ULONG *stroke_list, zero;
};

static BOOL has(const BYTE *set, unsigned gesture) { return set[(gesture & 0xff) / 8] >> (gesture % 8) & 1; }

static void fill_supported(BYTE *set)
{
    memset(set, 0, 32);
    for (unsigned i = 0; i < ARRAYSIZE(supported); i++)
        for (unsigned k = 0; k < supported[i].count; k++) set[((supported[i].low + k) & 0xff) / 8] |= 1 << ((supported[i].low + k) % 8);
}

/* 一笔的几何 ------------------------------------------------------------------------------------------------ */

#define PI 3.14159265358979
#define DOT 115.0          /* 单位 0.01 毫米：再小就是点了一下 */
#define SHORTEST 600.0     /* 直线至少这么长才算往哪边划 */
#define NEAR_DOTS 250.0    /* 两下点得这么近算双击 */
#define CORNERS 10         /* 折成的段数再多也认不出什么 */

static double length(struct point a, struct point b) { return hypot(b.x - a.x, b.y - a.y); }

static double span(const struct stroke *s)
{
    double left = s->points[0].x, right = left, top = s->points[0].y, bottom = top;
    for (ULONG i = 1; i < s->count; i++) {
        left = fmin(left, s->points[i].x); right = fmax(right, s->points[i].x);
        top = fmin(top, s->points[i].y); bottom = fmax(bottom, s->points[i].y);
    }
    return hypot(right - left, bottom - top);
}

/* 从 first 到 last 离直线最远的点要是超过 slack 就在那里折一下 */
static int fold(const struct point *p, ULONG first, ULONG last, double slack, ULONG *at, int n)
{
    double worst = slack, across = length(p[first], p[last]);
    ULONG where = 0;
    for (ULONG i = first + 1; i < last; i++) {
        double along = across > 0 ? ((p[i].x - p[first].x) * (p[last].x - p[first].x) + (p[i].y - p[first].y) * (p[last].y - p[first].y)) / (across * across) : 0;
        struct point near_by;
        double away;
        along = fmax(0, fmin(1, along));
        near_by.x = p[first].x + along * (p[last].x - p[first].x); near_by.y = p[first].y + along * (p[last].y - p[first].y);
        if ((away = length(near_by, p[i])) > worst) { worst = away; where = i; }
    }
    if (where && n < CORNERS) {
        n = fold(p, first, where, slack, at, n);
        return n < CORNERS ? fold(p, where, last, slack, at, n) : n;
    }
    at[n++] = last;
    return n;
}

static int corners(const struct stroke *s, struct point *to)
{
    ULONG at[CORNERS + 1];
    int n = fold(s->points, 0, s->count - 1, span(s) * 0.055, at, 0), kept = 1;
    to[0] = s->points[0];
    for (int i = 0; i < n; i++) to[kept++] = s->points[at[i]];
    return kept;
}

/* 沿着横竖哪一边：0 上、1 下、2 左、3 右，斜得多于 slack 度答 -1 */
static int heading(struct point a, struct point b, double slack)
{
    double dx = b.x - a.x, dy = b.y - a.y, tilt = atan2(fmin(fabs(dx), fabs(dy)), fmax(fabs(dx), fabs(dy))) * 180 / PI;
    if (tilt > slack) return -1;
    return fabs(dy) > fabs(dx) ? dy > 0 : dx > 0 ? 3 : 2;
}

/* 在 b 拐了多少度，往右手边拐是正的 */
static double turn(struct point a, struct point b, struct point c)
{
    double t = atan2(c.y - b.y, c.x - b.x) - atan2(b.y - a.y, b.x - a.x);
    while (t > PI) t -= 2 * PI;
    while (t < -PI) t += 2 * PI;
    return t * 180 / PI;
}

/* 圆的：配一个圆（最小二乘），看每个点离圆周多远、绕了多少度 */
static int round_shape(const struct stroke *s, struct point *hot)
{
    double mx = 0, my = 0, xx = 0, yy = 0, xy = 0, xz = 0, yz = 0, across, cx, cy, r = 0, off = 0, swept = 0, start, middle;
    ULONG n = s->count;
    for (ULONG i = 0; i < n; i++) { mx += s->points[i].x / n; my += s->points[i].y / n; }
    for (ULONG i = 0; i < n; i++) {
        double x = s->points[i].x - mx, y = s->points[i].y - my, z = x * x + y * y;
        xx += x * x; yy += y * y; xy += x * y; xz += x * z / 2; yz += y * z / 2;
    }
    across = xx * yy - xy * xy;
    if (n < 8 || across <= 1e-9 * xx * yy) return NONE;
    cx = mx + (xz * yy - yz * xy) / across; cy = my + (yz * xx - xz * xy) / across;
    for (ULONG i = 0; i < n; i++) r += hypot(s->points[i].x - cx, s->points[i].y - cy) / n;
    for (ULONG i = 0; i < n; i++) off = fmax(off, fabs(hypot(s->points[i].x - cx, s->points[i].y - cy) - r));
    if (off > r * 0.2) return NONE;
    start = atan2(s->points[0].y - cy, s->points[0].x - cx);
    for (ULONG i = 1; i < n; i++) {
        double step = atan2(s->points[i].y - cy, s->points[i].x - cx) - atan2(s->points[i - 1].y - cy, s->points[i - 1].x - cx);
        while (step > PI) step -= 2 * PI;
        while (step < -PI) step += 2 * PI;
        swept += step;
    }
    middle = (start + swept / 2) * 180 / PI; start *= 180 / PI; swept *= 180 / PI;
    while (middle > 180) middle -= 360;
    while (middle < -180) middle += 360;
    *hot = s->points[0];
    /* 圆从顶上起、往左绕（屏幕上逆时针），要合得上；反着绕的真 Windows 不认 */
    if (swept <= -345 && fabs(start + 90) < 45) return swept > -540 ? CIRCLE : swept > -900 ? DOUBLE_CIRCLE : NONE;
    /* 半圆只认从上头过去的 */
    if (fabs(swept) > 150 && fabs(swept) < 250 && fabs(middle + 90) < 30) return swept < 0 ? SEMICIRCLE_LEFT : SEMICIRCLE_RIGHT;
    return NONE;
}

/* 尖朝哪边、开口多大：两段要斜得差不多，尖要够尖 */
static int chevron(const struct point *p)
{
    double ax = p[1].x - p[0].x, ay = p[1].y - p[0].y, bx = p[2].x - p[1].x, by = p[2].y - p[1].y;
    double ratio = hypot(ax, ay) / hypot(bx, by);
    if (ratio < 0.55 || ratio > 1.8) return NONE;
    if (ax * bx > 0 && ay * by < 0 && fabs(ay) > 1.2 * fabs(ax) && fabs(by) > 1.2 * fabs(bx)) return ay < 0 ? CHEVRON : CHEVRON + 1;
    if (ax * bx < 0 && ay * by > 0 && fabs(ax) > 1.2 * fabs(ay) && fabs(bx) > 1.2 * fabs(by)) return ax < 0 ? CHEVRON + 2 : CHEVRON + 3;
    return NONE;
}

/* 拐一个弯的 */
static int one_corner(const struct point *p)
{
    /* 先往哪、再往哪：上左、上右、下左、下右、左上、左下、右上、右下 */
    static const signed char corner[4][4] = {{-1, -1, 0, 1}, {-1, -1, 2, 3}, {4, 5, -1, -1}, {6, 7, -1, -1}};
    int first = heading(p[0], p[1], 8), second = heading(p[1], p[2], 8);
    double a = length(p[0], p[1]), b = length(p[1], p[2]);
    struct point up = p[2], down = p[0];
    if (first >= 0 && second >= 0 && (first ^ second) == 1 && a < 2 * b && b < 2 * a) return BACK + first;
    first = heading(p[0], p[1], 9); second = heading(p[1], p[2], 9);
    if (first >= 0 && second >= 0 && corner[first][second] >= 0 && a < 2 * b) {
        if (b < 1.75 * a) return CORNER + corner[first][second];
        return first < 2 ? LONG_CORNER + corner[first][second] : NONE;
    }
    /* 勾：短的往下、长的往右上，长的至少两倍；倒着画也认 */
    if (p[0].x > p[2].x) { up = p[0]; down = p[2]; }
    if (down.x < p[1].x && p[1].x < up.x && down.y < p[1].y && up.y < p[1].y && length(p[1], up) >= 2 * length(down, p[1])) return CHECK;
    return chevron(p);
}

static BOOL closed(const struct point *p, int n, double size) { return length(p[0], p[n - 1]) < size * 0.3; }

/* 箭头：杆子沿着横竖，头上两撇一边一个、往回收 */
static int arrow(struct point tail, struct point tip, struct point a, struct point b)
{
    int way = heading(tail, tip, 15);
    double dx = tip.x - tail.x, dy = tip.y - tail.y, size = hypot(dx, dy);
    double back_a = ((a.x - tip.x) * dx + (a.y - tip.y) * dy) / size, back_b = ((b.x - tip.x) * dx + (b.y - tip.y) * dy) / size;
    double side_a = ((a.x - tip.x) * dy - (a.y - tip.y) * dx) / size, side_b = ((b.x - tip.x) * dy - (b.y - tip.y) * dx) / size;
    if (way < 0 || back_a >= 0 || back_b >= 0 || side_a * side_b >= 0 || -back_a > size * 0.7 || -back_b > size * 0.7) return NONE;
    return ARROW + way;
}

static int one_stroke(const struct stroke *s, struct point *hot)
{
    struct point p[CORNERS + 2];
    double size = span(s);
    int n, found;
    BOOL across = TRUE, star = TRUE;

    *hot = s->points[0];
    if (size < DOT) return TAP;
    if ((found = round_shape(s, hot)) != NONE) return found;
    n = corners(s, p);
    if (n == 2) {
        int way = heading(p[0], p[1], 17); /* 竖的比横的严一点 */
        return way < 0 || (way < 2 && heading(p[0], p[1], 13) < 0) || size < SHORTEST ? NONE : STRAIGHT + way;
    }
    if (size < SHORTEST / 2) return NONE;
    if (n == 3) { *hot = p[1]; found = one_corner(p); if (found == NONE) *hot = p[0]; return found; }
    for (int i = 0; i + 1 < n; i++) {
        int way = heading(p[i], p[i + 1], 20);
        across = across && way >= 2 && (!i || (way ^ heading(p[i - 1], p[i], 20)) == 1);
        star = star && (!i || fabs(turn(p[i - 1], p[i], p[i + 1])) > 110);
    }
    if (across) return SCRATCHOUT;
    if (n == 5 && length(p[1], p[3]) < size * 0.15 && (found = arrow(p[0], p[1], p[2], p[4])) != NONE) { *hot = p[1]; return found; }
    if (!closed(p, n, size)) return NONE;
    if (n == 4) return TRIANGLE;
    if (n == 5) {
        double wide = length(p[1], p[2]), tall = length(p[0], p[1]);
        for (int i = 0; i < 4; i++) if (heading(p[i], p[i + 1], 15) < 0) return NONE;
        return wide < 2 * tall && tall < 2 * wide ? SQUARE : NONE;
    }
    return n == 6 && star ? STAR : NONE;
}

static int recognize(const struct context *c, struct point *hot)
{
    const struct stroke *a = c->strokes, *b = a + 1;
    struct point other, p[CORNERS + 2];
    int first, second;

    first = one_stroke(a, hot);
    if (c->count == 1) return first;
    if (c->count > 2) return NONE;
    second = one_stroke(b, &other);
    if (first == TAP && second == TAP) return length(a->points[0], b->points[0]) < NEAR_DOTS ? DOUBLE_TAP : NONE;
    /* 感叹号：一竖，底下一点 */
    if (first == STRAIGHT + 1 && second == TAP)
        return other.y > a->points[a->count - 1].y && fabs(other.x - a->points[a->count - 1].x) < length(a->points[0], a->points[a->count - 1]) ? EXCLAMATION : NONE;
    if (first >= STRAIGHT && first < STRAIGHT + 4 && corners(b, p) == 3 && length(p[1], a->points[a->count - 1]) < 0.25 * span(a) && (first = arrow(a->points[0], p[1], p[0], p[2])) != NONE) {
        *hot = p[1];
        return first;
    }
    return NONE;
}

/* 库的函数 -------------------------------------------------------------------------------------------------- */

static HRESULT answer_ranges(const BYTE *set, ULONG *count, CHARACTER_RANGE *to)
{
    CHARACTER_RANGE found[128];
    ULONG n = 0;
    for (unsigned i = 0; i < 256; i++) {
        if (!has(set, i)) continue;
        if (i && has(set, i - 1)) found[n - 1].count++;
        else { found[n].low = (WCHAR)(GESTURES + i); found[n++].count = 1; }
    }
    if (to && *count < n) return TOO_SMALL;
    if (to) memcpy(to, found, n * sizeof *to);
    *count = n;
    return S_OK;
}

API CreateRecognizer(CLSID *id, struct recognizer **to)
{
    if (!id || !to) return E_POINTER;
    if (!IsEqualGUID(id, &own_id)) return E_INVALIDARG;
    return (*to = calloc(1, sizeof **to)) ? S_OK : E_OUTOFMEMORY;
}

API DestroyRecognizer(struct recognizer *r)
{
    if (!r) return E_POINTER;
    free(r);
    return S_OK;
}

API GetRecoAttributes(struct recognizer *r, RECO_ATTRS *to)
{
    if (!r || !to) return E_POINTER;
    memset(to, 0, sizeof *to);
    to->flags = OBJECT_RECOGNIZER;
    lstrcpyW(to->vendor, L"Keainie");
    lstrcpyW(to->name, L"Keainie Gesture Recognizer");
    return S_OK;
}

API GetUnicodeRanges(struct recognizer *r, ULONG *count, CHARACTER_RANGE *to)
{
    BYTE set[32];
    if (!r || !count) return E_POINTER;
    fill_supported(set);
    return answer_ranges(set, count, to);
}

API GetPreferredPacketDescription(struct recognizer *r, PACKET_DESCRIPTION *to)
{
    if (!r || !to) return E_POINTER;
    if (to->properties) {
        if (to->property_count < 2) return TOO_SMALL;
        for (int i = 0; i < 2; i++) {
            PROPERTY_METRICS whole = {MINLONG, MAXLONG, UNITS_CENTIMETERS, 1000};
            to->properties[i].guid = i ? packet_y : packet_x;
            to->properties[i].metrics = whole;
        }
    }
    to->packet_size = 2 * sizeof(LONG);
    to->property_count = 2;
    to->button_count = 0;
    return S_OK;
}

API GetResultPropertyList(struct recognizer *r, ULONG *count, GUID *to)
{
    if (!r || !count) return E_POINTER;
    if (to && *count < ARRAYSIZE(result_properties)) return TOO_SMALL;
    if (to) memcpy(to, result_properties, sizeof result_properties);
    *count = ARRAYSIZE(result_properties);
    return S_OK;
}

API CreateContext(struct recognizer *r, struct context **to)
{
    if (!r) return E_INVALIDARG;
    if (!to) return E_POINTER;
    return (*to = calloc(1, sizeof **to)) ? S_OK : E_OUTOFMEMORY;
}

API ResetContext(struct context *c)
{
    if (!c) return E_INVALIDARG;
    for (ULONG i = 0; i < c->count; i++) free(c->strokes[i].points);
    free(c->strokes); free(c->stroke_list);
    c->strokes = NULL; c->stroke_list = NULL;
    c->count = 0;
    c->ended = c->done = FALSE;
    return S_OK;
}

API DestroyContext(struct context *c)
{
    HRESULT hr = ResetContext(c);
    if (SUCCEEDED(hr)) free(c);
    return hr;
}

API CloneContext(struct context *c, struct context **to)
{
    struct context *made;
    if (!c) return E_INVALIDARG;
    if (!to) return E_POINTER;
    if (!(made = calloc(1, sizeof *made))) return E_OUTOFMEMORY;
    memcpy(made->enabled, c->enabled, sizeof made->enabled);
    *to = made;
    return S_OK;
}

API SetEnabledUnicodeRanges(struct context *c, ULONG count, CHARACTER_RANGE *ranges)
{
    BYTE all[32], set[32] = {0};
    HRESULT hr = S_OK;
    if (!c || !ranges) return E_POINTER;
    fill_supported(all);
    for (ULONG i = 0; i < count; i++)
        if (ranges[i].low < GESTURES || ranges[i].low + ranges[i].count > GESTURES + 256) return E_INVALIDARG;
    for (ULONG i = 0; i < count; i++)
        for (unsigned k = ranges[i].low; k < (unsigned)ranges[i].low + ranges[i].count; k++)
            if (has(all, k)) set[(k & 0xff) / 8] |= 1 << (k % 8);
            else hr = TRUNCATED;
    memcpy(c->enabled, set, sizeof set);
    return hr;
}

API GetEnabledUnicodeRanges(struct context *c, ULONG *count, CHARACTER_RANGE *to)
{
    if (!c || !count) return E_POINTER;
    return answer_ranges(c->enabled, count, to);
}

/* 一个数合多少个 0.01 毫米 */
static double scale(const PROPERTY_METRICS *m)
{
    if (m->resolution <= 0) return 1;
    return m->units == UNITS_CENTIMETERS ? 1000 / m->resolution : m->units == UNITS_INCHES ? 2540 / m->resolution : 1;
}

API AddStroke(struct context *c, const PACKET_DESCRIPTION *d, ULONG size, const BYTE *data, const XFORM *t)
{
    ULONG stride = 2 * sizeof(LONG), x = 0, y = 1, n;
    double sx = 1, sy = 1;
    struct stroke *more;
    struct point *points;

    if (!c || !data) return E_POINTER;
    if (c->ended) return E_FAIL;
    if (d) {
        x = y = ~0u;
        for (ULONG i = 0; i < d->property_count; i++) {
            if (IsEqualGUID(&d->properties[i].guid, &packet_x)) { x = i; sx = scale(&d->properties[i].metrics); }
            if (IsEqualGUID(&d->properties[i].guid, &packet_y)) { y = i; sy = scale(&d->properties[i].metrics); }
        }
        stride = d->packet_size;
        if (x == ~0u || y == ~0u || stride < d->property_count * sizeof(LONG)) return BAD_PACKET;
    }
    if (size % stride) return BAD_PACKET;
    if (!(n = size / stride)) return E_FAIL;
    if (!(points = malloc(n * sizeof *points))) return E_OUTOFMEMORY;
    if (!(more = realloc(c->strokes, (c->count + 1) * sizeof *more))) { free(points); return E_OUTOFMEMORY; }
    c->strokes = more;
    for (ULONG i = 0; i < n; i++) {
        LONG at[2];
        memcpy(&at[0], data + i * stride + x * sizeof(LONG), sizeof(LONG));
        memcpy(&at[1], data + i * stride + y * sizeof(LONG), sizeof(LONG));
        points[i].x = (t ? at[0] * t->eM11 + at[1] * t->eM21 + t->eDx : at[0]) * sx;
        points[i].y = (t ? at[0] * t->eM12 + at[1] * t->eM22 + t->eDy : at[1]) * sy;
    }
    more[c->count].points = points;
    more[c->count++].count = n;
    return S_OK;
}

API EndInkInput(struct context *c)
{
    if (!c) return E_POINTER;
    c->ended = TRUE;
    return S_OK;
}

API AdviseInkChange(struct context *c, BOOL new_stroke)
{
    (void)c; (void)new_stroke;
    return S_OK;
}

/* 认过一回就不再认，要重来得先 ResetContext（真 Windows 也这样：后加的笔不算） */
API Process(struct context *c, BOOL *partly)
{
    struct point hot;
    int found[2] = {NONE, NONE}, n = 1;

    if (!c || !partly) return E_POINTER;
    *partly = FALSE;
    if (c->done) return S_FALSE;
    if (!c->count) return S_OK;
    if (!(c->stroke_list = malloc(c->count * sizeof *c->stroke_list))) return E_OUTOFMEMORY;
    found[0] = recognize(c, &hot);
    if (found[0] != NONE && !has(c->enabled, found[0])) found[0] = NONE;
    /* 一笔画成的图形再给一个「没有手势」当后备 */
    if ((found[0] >= TRIANGLE && found[0] <= STAR) || (found[0] >= CIRCLE && found[0] <= SEMICIRCLE_RIGHT)) n = 2;
    c->hot_point[0] = lrint(hot.x); c->hot_point[1] = lrint(hot.y);
    c->hot.guid = result_properties[0]; c->hot.size = sizeof c->hot_point; c->hot.value = (BYTE *)c->hot_point;
    for (int i = 0; i < n; i++) {
        RECO_LATTICE_ELEMENT *e = &c->elements[i];
        c->confidence[i] = i ? INTERMEDIATE : STRONG;
        c->sure[i].guid = result_properties[1]; c->sure[i].size = sizeof *c->confidence; c->sure[i].value = (BYTE *)&c->confidence[i];
        c->lists[i][0] = &c->hot; c->lists[i][1] = &c->sure[i];
        memset(e, 0, sizeof *e);
        e->type = TYPE_WCHAR; e->data = (BYTE *)(ULONG_PTR)found[i];
        e->next_column = 1; e->stroke_count = c->count;
        e->properties.count = 2; e->properties.properties = c->lists[i];
    }
    for (ULONG i = 0; i < c->count; i++) c->stroke_list[i] = i;
    memset(&c->column, 0, sizeof c->column);
    c->column.stroke_count = c->count; c->column.strokes = c->stroke_list;
    c->column.element_count = n; c->column.elements = c->elements;
    c->lattice.column_count = 1; c->lattice.columns = &c->column;
    c->lattice.property_count = 2; c->lattice.properties = result_properties;
    c->lattice.best_count = 1; c->lattice.best_columns = c->lattice.best_indexes = &c->zero;
    c->done = TRUE;
    return S_OK;
}

API GetLatticePtr(struct context *c, RECO_LATTICE **to)
{
    if (!c || !to) return E_POINTER;
    if (!c->done) return NOT_RELEVANT;
    *to = &c->lattice;
    return S_OK;
}

API GetBestResultString(struct context *c, ULONG *count, WCHAR *to)
{
    ULONG room;
    if (!c || !count) return E_POINTER;
    room = *count;
    *count = 0;
    if (!c->done) return NOT_RELEVANT;
    if (to && !room) return TRUNCATED;
    if (to) *to = (WCHAR)(ULONG_PTR)c->elements[0].data;
    *count = 1;
    return S_OK;
}

/* 手势不写在格子里：没有导引，也设不了 */
API GetGuide(struct context *c, void *guide, ULONG *index)
{
    if (!c || !guide || !index) return E_POINTER;
    *index = 0;
    return S_FALSE;
}

API SetGuide(struct context *c, const void *guide, ULONG index)
{
    (void)index;
    if (!c) return E_POINTER;
    return guide ? E_INVALIDARG : S_OK;
}

/* 一样自己的属性也没有 */
API GetContextPropertyList(struct context *c, ULONG *count, GUID *to)
{
    (void)to;
    if (!c || !count) return E_POINTER;
    *count = 0;
    return S_OK;
}

API GetContextPropertyValue(struct context *c, const GUID *id, ULONG *size, BYTE *to)
{
    (void)to;
    return c && id && size ? NO_PROPERTY : E_POINTER;
}

API SetContextPropertyValue(struct context *c, const GUID *id, ULONG size, const BYTE *from)
{
    (void)size;
    return c && id && from ? NO_PROPERTY : E_POINTER;
}

/* 认字用的几样，手势库一概不做 */
API SetFlags(struct context *c, DWORD flags) { (void)c; (void)flags; return E_NOTIMPL; }
API SetFactoid(struct context *c, ULONG n, const WCHAR *text) { (void)c; (void)n; (void)text; return E_NOTIMPL; }
API SetTextContext(struct context *c, ULONG n, const WCHAR *before, ULONG m, const WCHAR *after) { (void)c; (void)n; (void)before; (void)m; (void)after; return E_NOTIMPL; }
API IsStringSupported(struct context *c, ULONG n, const WCHAR *text) { (void)c; (void)n; (void)text; return E_NOTIMPL; }
API SetCACMode(struct context *c, int mode) { (void)c; (void)mode; return E_NOTIMPL; }
