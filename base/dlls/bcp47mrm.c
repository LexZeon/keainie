/* SPDX-License-Identifier: MIT
 * bcp47mrm.dll：语言标记的两个小工具，Windows App SDK（WinUI 3）的资源管理直接链着它。
 * 照公开文档「IsWellFormedTag」「GetDistanceOfClosestLanguageInList」和 RFC 5646 第 2.1 节的文法写；
 * 真 Windows 的答案在 tools/nt-answers/twenty/bcptag.windows-2025.txt。 */
#include <windows.h>

__declspec(dllexport) BOOLEAN WINAPI IsWellFormedTag(const WCHAR *tag);
__declspec(dllexport) HRESULT WINAPI GetDistanceOfClosestLanguageInList(const WCHAR *language, const WCHAR *list, WCHAR delimiter, double *distance);

BOOL WINAPI DllMain(HINSTANCE self, DWORD why, void *reserved)
{
    (void)reserved;
    if (why == DLL_PROCESS_ATTACH) DisableThreadLibraryCalls(self);
    return TRUE;
}

static BOOL alpha(WCHAR c) { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z'); }
static BOOL digit(WCHAR c) { return c >= '0' && c <= '9'; }
static WCHAR lower(WCHAR c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }

/* 一段：长度、是不是全是字母、是不是全是数字；有别的字就是坏的 */
struct part { const WCHAR *at; int len; BOOL alphas, digits; };

static int split(const WCHAR *tag, struct part *parts, int most)
{
    int n = 0;
    for (;;) {
        struct part p = { tag, 0, TRUE, TRUE };
        for (; *tag && *tag != '-'; tag++, p.len++) {
            if (!alpha(*tag) && !digit(*tag)) return 0;
            p.alphas = p.alphas && alpha(*tag);
            p.digits = p.digits && digit(*tag);
        }
        if (!p.len || p.len > 8 || n == most) return 0;
        parts[n++] = p;
        if (!*tag++) return n;
    }
}

static BOOL same(const WCHAR *a, int len, const char *b)
{
    int i;
    for (i = 0; i < len && b[i]; i++) if (lower(a[i]) != (WCHAR)b[i]) return FALSE;
    return i == len && !b[i];
}

/* 老早登记过的几个整个算对，不照文法（RFC 5646 第 2.1 节 irregular、regular） */
static BOOL grandfathered(const WCHAR *tag, int len)
{
    static const char *const names[] = {
        "en-gb-oed", "i-ami", "i-bnn", "i-default", "i-enochian", "i-hak", "i-klingon", "i-lux", "i-mingo", "i-navajo", "i-pwn", "i-tao", "i-tay", "i-tsu",
        "sgn-be-fr", "sgn-be-nl", "sgn-ch-de", "art-lojban", "cel-gaulish", "no-bok", "no-nyn", "zh-guoyu", "zh-hakka", "zh-min", "zh-min-nan", "zh-xiang",
    };
    unsigned i;
    for (i = 0; i < sizeof names / sizeof names[0]; i++) if (same(tag, len, names[i])) return TRUE;
    return FALSE;
}

/* 语言、文字、地区各在第几段，没有的是 -1 */
struct tag { struct part part[LOCALE_NAME_MAX_LENGTH / 2 + 1]; int script, region; };

static BOOL read_tag(const WCHAR *text, struct tag *tag)
{
    const struct part *p = tag->part;
    int n, i = 1, len = 0;

    tag->script = tag->region = -1;
    while (text && text[len]) if (++len >= LOCALE_NAME_MAX_LENGTH) return FALSE;
    if (!len || !(n = split(text, tag->part, sizeof tag->part / sizeof tag->part[0]))) return FALSE;
    if (grandfathered(text, len)) return TRUE;
    /* 只有「自用」的一整个：x-… */
    if (p[0].len == 1) return lower(p[0].at[0]) == 'x' && n > 1;
    /* 文法里的四到八个字母的语言（「留给将来」「登记过的」）真 Windows 不认，扩展语言也只认一段 */
    if (!p[0].alphas || p[0].len > 3) return FALSE;
    if (i < n && p[i].len == 3 && p[i].alphas) i++;
    if (i < n && p[i].len == 4 && p[i].alphas) tag->script = i++;
    if (i < n && ((p[i].len == 2 && p[i].alphas) || (p[i].len == 3 && p[i].digits))) tag->region = i++;
    while (i < n && (p[i].len >= 5 || (p[i].len == 4 && digit(p[i].at[0])))) i++; /* 变体 */
    /* 扩展：一个字的记号，后面至少一段两个字以上的；x 起头的是自用，一直到完 */
    while (i < n && p[i].len == 1) {
        if (lower(p[i].at[0]) == 'x') return i + 1 < n;
        if (++i == n || p[i].len < 2) return FALSE;
        while (i < n && p[i].len >= 2) i++;
    }
    return i == n;
}

__declspec(dllexport) BOOLEAN WINAPI IsWellFormedTag(const WCHAR *tag)
{
    struct tag read;
    return read_tag(tag, &read);
}

static BOOL equal(const struct part *a, const struct part *b)
{
    int i;
    if (a->len != b->len) return FALSE;
    for (i = 0; i < a->len; i++) if (lower(a->at[i]) != lower(b->at[i])) return FALSE;
    return TRUE;
}

/* 中文没写文字的照地区算：台、港、澳用繁体，别处用简体；别的语言没写的算同一种 */
static int script(const struct tag *tag)
{
    const struct part *s = tag->script < 0 ? NULL : &tag->part[tag->script], *r = tag->region < 0 ? NULL : &tag->part[tag->region];
    if (!same(tag->part[0].at, tag->part[0].len, "zh")) return s ? lower(s->at[0]) << 16 | lower(s->at[1]) << 8 | lower(s->at[2]) : 0;
    if (s) return same(s->at, s->len, "hant");
    return r && (same(r->at, r->len, "tw") || same(r->at, r->len, "hk") || same(r->at, r->len, "mo"));
}

/* 真 Windows 的分：一模一样 1，有一边没写地区 0.98，地区不同 0.975（有几对另有高低，如 en-US 对 en-GB 是 0.976，这里不分），
 * 要的是「未定」（und）0.96，语言或文字不同就是没有 */
static double closeness(const struct tag *a, const struct tag *b)
{
    if (same(a->part[0].at, a->part[0].len, "und")) return .96;
    if (!equal(&a->part[0], &b->part[0]) || script(a) != script(b)) return 0;
    if (a->region < 0 && b->region < 0) return 1;
    if (a->region < 0 || b->region < 0) return .98;
    return equal(&a->part[a->region], &b->part[b->region]) ? 1 : .975;
}

/* 一串里排得越后越吃亏，一个 0.1 */
__declspec(dllexport) HRESULT WINAPI GetDistanceOfClosestLanguageInList(const WCHAR *language, const WCHAR *list, WCHAR delimiter, double *distance)
{
    struct tag wanted, one;
    WCHAR name[LOCALE_NAME_MAX_LENGTH];
    int at = 0, len;

    if (!language || !list || !distance) return E_INVALIDARG;
    *distance = 0;
    if (!read_tag(language, &wanted)) return HRESULT_FROM_WIN32(ERROR_NO_MATCH);
    for (;; at++) {
        for (len = 0; list[len] && list[len] != delimiter; len++) if (len < LOCALE_NAME_MAX_LENGTH - 1) name[len] = list[len];
        if (len < LOCALE_NAME_MAX_LENGTH) {
            double close;
            name[len] = 0;
            if (read_tag(name, &one) && (close = closeness(&wanted, &one)) > 0 && close - at * .1 > *distance) *distance = close - at * .1;
        }
        if (!list[len]) break;
        list += len + 1;
    }
    return *distance > 0 ? S_OK : HRESULT_FROM_WIN32(ERROR_NO_MATCH);
}
