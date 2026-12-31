// SPDX-License-Identifier: MIT
// 语言这一个系统类（Windows.Globalization.Language）：标签写得对不对、改成什么样子、叫什么名字、用哪种文字、从哪边写起、现在的输入法是哪种语言。
// 接口都是公开的，格子照系统自己的元数据。不动这台的输入法：换输入法那一格只给没装的和写错的。
#include <windows.h>
#include <roapi.h>
#include <winstring.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <initializer_list>
#define SLOT(u, k, ...) ((HRESULT(STDMETHODCALLTYPE *)(void *, ##__VA_ARGS__))(*(void ***)(u))[k])
static const GUID kActivation = {0x00000035, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, kInspectable = {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}};
static const GUID kFactory = {0x9b0252ac, 0x0c27, 0x44f8, {0xb7, 0x92, 0x97, 0x93, 0xfb, 0x66, 0xc6, 0x3e}}, kStatics = {0xb23cd557, 0x0865, 0x46d4, {0x89, 0xb8, 0xd5, 0x9b, 0xe8, 0x99, 0x0f, 0x0d}};
static const GUID kStatics2 = {0x30199f6e, 0x914b, 0x4b2a, {0x9d, 0x6e, 0xe3, 0xb0, 0xe2, 0x7d, 0xbe, 0x4f}}, kStatics3 = {0xd15ecb5a, 0x71de, 0x5752, {0x95, 0x42, 0xfa, 0xc5, 0xb4, 0xf2, 0x72, 0x61}};
static const GUID kLanguage = {0xea79a752, 0xf7c2, 0x4265, {0xb1, 0xbd, 0xc4, 0xde, 0xc4, 0xe4, 0xf0, 0x80}}, kLanguage2 = {0x6a47e5b5, 0xd94d, 0x4886, {0xa4, 0x04, 0xa5, 0xa5, 0xb9, 0xd5, 0xb4, 0x94}};
static const GUID kLanguage3 = {0xc6af3d10, 0x641a, 0x5ba4, {0xbb, 0x43, 0x5e, 0x12, 0xae, 0xd7, 0x59, 0x54}}, kSubtags = {0x7d7daf45, 0x368d, 0x4364, {0x85, 0x2b, 0xde, 0xc9, 0x27, 0x03, 0x7b, 0x85}};
static const GUID kIterable = {0xe2fcc7c1, 0x3bfc, 0x5a0b, {0xb2, 0xb0, 0x72, 0xe7, 0x69, 0xd1, 0xcb, 0x7e}}, kIterator = {0x8c304ebb, 0x6615, 0x50a4, {0x88, 0x29, 0x87, 0x9e, 0xcd, 0x44, 0x32, 0x36}};
static const GUID kAgile = {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}}, kMarshal = {3, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}}, kWeak = {0x38, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};

static HSTRING str(const wchar_t *s) { HSTRING h = 0; WindowsCreateString(s, (UINT32)wcslen(s), &h); return h; }
// 字：平常的字照打，别的写成 \u 号
static const char *say(HSTRING h) { static char b[8][700]; static int n; char *o = b[n = (n + 1) & 7], *p = o; UINT32 l = 0; const wchar_t *s = WindowsGetStringRawBuffer(h, &l); *p++ = '"'; for (UINT32 i = 0; i < l && p < o + 680; i++) p += s[i] >= 32 && s[i] < 127 ? sprintf(p, "%c", s[i]) : sprintf(p, "\\u%04x", s[i]); *p++ = '"'; *p = 0; return o; }

// 一串语言名
struct Langs {
    void **table; LONG refs; const wchar_t *names[8]; int count, at; bool walk;
    static HRESULT STDMETHODCALLTYPE qi(Langs *t, REFIID i, void **o) { if (i == IID_IUnknown || i == kInspectable || i == kAgile || i == (t->walk ? kIterator : kIterable)) { *o = t; t->refs++; return S_OK; } *o = 0; return E_NOINTERFACE; }
    static ULONG STDMETHODCALLTYPE add(Langs *t) { return ++t->refs; }
    static ULONG STDMETHODCALLTYPE rel(Langs *t) { return --t->refs; }
    static HRESULT STDMETHODCALLTYPE none(Langs *) { return E_NOTIMPL; }
    static HRESULT STDMETHODCALLTYPE first(Langs *t, void **o);
    static HRESULT STDMETHODCALLTYPE current(Langs *t, HSTRING *o) { if (t->at >= t->count) return E_BOUNDS; *o = str(t->names[t->at]); return S_OK; }
    static HRESULT STDMETHODCALLTYPE has(Langs *t, boolean *o) { *o = t->at < t->count; return S_OK; }
    static HRESULT STDMETHODCALLTYPE next(Langs *t, boolean *o) { if (t->at < t->count) t->at++; *o = t->at < t->count; return S_OK; }
    static HRESULT STDMETHODCALLTYPE many(Langs *t, UINT32 n, HSTRING *o, UINT32 *got) { *got = 0; while (*got < n && t->at < t->count) o[(*got)++] = str(t->names[t->at++]); return S_OK; }
};
static void *listTable[] = {(void *)Langs::qi, (void *)Langs::add, (void *)Langs::rel, (void *)Langs::none, (void *)Langs::none, (void *)Langs::none, (void *)Langs::first};
static void *walkTable[] = {(void *)Langs::qi, (void *)Langs::add, (void *)Langs::rel, (void *)Langs::none, (void *)Langs::none, (void *)Langs::none, (void *)Langs::current, (void *)Langs::has, (void *)Langs::next, (void *)Langs::many};
HRESULT STDMETHODCALLTYPE Langs::first(Langs *t, void **o) { Langs *n = (Langs *)calloc(1, sizeof *n); *n = *t; n->table = walkTable; n->walk = true; n->at = 0; n->refs = 1; *o = n; return S_OK; }
static Langs *list(std::initializer_list<const wchar_t *> names) { Langs *l = (Langs *)calloc(1, sizeof *l); l->table = listTable; l->refs = 1; for (auto n : names) l->names[l->count++] = n; return l; }

static void *factory(const GUID &iid) { void *f = 0; HRESULT hr = RoGetActivationFactory(str(L"Windows.Globalization.Language"), iid, &f); if (hr) printf("no factory %08lx\n", hr); return hr ? 0 : f; }
static void *as(void *o, const GUID &iid) { void *r = 0; return o && !((IUnknown *)o)->QueryInterface(iid, &r) ? r : 0; }
static void *made(const wchar_t *tag, HRESULT *why = 0) { static void *f; if (!f) f = factory(kFactory); void *o = (void *)1; HRESULT hr = f ? SLOT(f, 6, HSTRING, void **)(f, str(tag), &o) : E_FAIL; if (why) *why = hr; if (hr && o) printf("[left %s] ", o == (void *)1 ? "alone" : "odd"); return hr ? 0 : o; }

static void about(void *o)
{
    struct { const char *name; const GUID *iid; } all[] = {{"factory", &kFactory}, {"statics", &kStatics}, {"2", &kStatics2}, {"3", &kStatics3}, {"activation", &kActivation}, {"language", &kLanguage}, {"language2", &kLanguage2}, {"language3", &kLanguage3}, {"subtags", &kSubtags}, {"agile", &kAgile}, {"marshal", &kMarshal}, {"weak", &kWeak}};
    HSTRING h = 0; int trust = -1; HRESULT hr = SLOT(o, 4, HSTRING *)(o, &h), t = SLOT(o, 5, int *)(o, &trust);
    printf("  %s %08lx trust %08lx %d:", say(h), hr, t, trust);
    for (auto &a : all) if (void *p = as(o, *a.iid)) { printf(" %s", a.name); ((IUnknown *)p)->Release(); }
    puts("");
}

static void who()
{
    void *f = factory(kStatics); if (!f) return; about(f);
    void *a = as(f, kActivation), *o = (void *)1; if (a) { HRESULT hr = SLOT(a, 6, void **)(a, &o); printf("activate %08lx %s\n", hr, !o ? "none" : o == (void *)1 ? "alone" : "some"); }
    void *l = made(L"en-US"); if (l) about(l);
    void *m = made(L"en-US"); printf("same object: %d\n", l == m);
    HSTRING h = 0; HRESULT hr = SLOT(f, 7, HSTRING *)(f, &h); printf("input method %08lx %s\n", hr, say(h));
    void *g = as(f, kStatics2); if (!g) { puts("no 2"); return; }
    for (auto t : {L"", L"xx-notatag-", L"zu-ZA", L"qq", L"en_US"}) { boolean b = 9; hr = SLOT(g, 6, HSTRING, boolean *)(g, str(t), &b); printf("try %s: %08lx %d\n", say(str(t)), hr, b); }
}

static const wchar_t *const kTags[] = {L"", L" ", L"en", L"EN", L"en-US", L"EN-us", L"en_US", L"en-us-", L"-en", L"en--US", L"e", L"eng", L"english", L"abcdefgh", L"abcdefghi", L"a1", L"en-U", L"en-USA", L"en-419", L"en-41", L"es-419", L"en-1994", L"en-abcd1", L"sl-rozaj", L"sl-rozaj-biske", L"sl-rozaj-rozaj",
    L"zh", L"zh-CN", L"zh-TW", L"zh-HK", L"zh-Hans", L"zh-hans-cn", L"zh-Hant-TW", L"ZH-HANT", L"zh-CHS", L"zh-cht", L"zh-yue", L"zh-cmn-Hans-CN", L"cmn", L"cmn-Hans-CN", L"yue-HK", L"sr", L"sr-Latn", L"sr-latn-rs", L"sr-Cyrl-RS", L"sr-SP", L"uz-Cyrl", L"pa-Arab-PK", L"ks", L"mn-Mong-CN",
    L"x-private", L"x", L"x-", L"en-x", L"en-x-a", L"en-x-abcdefghi", L"en-a", L"en-a-b", L"en-a-bb", L"en-a-bb-a-cc", L"en-u-ca-gregory", L"EN-U-CA-Gregory", L"de-DE-u-co-phonebk", L"th-TH-u-nu-thai-ca-buddhist", L"ja-JP-u-ca-japanese-x-me", L"hant-x", L"en-t-ja", L"i-klingon", L"i-default", L"i-xx", L"art-lojban", L"en-GB-oed", L"sgn-BE-FR", L"zh-min-nan", L"no-bok", L"no", L"nb-NO",
    L"iw", L"he", L"iw-IL", L"in-ID", L"ji", L"mo", L"tl-PH", L"sh", L"en-BU", L"de-DD", L"xx", L"xx-YY", L"qps-ploc", L"qps-plocm", L"und", L"mul", L"root", L"ar", L"ar-SA", L"fa-IR", L"ur-PK", L"ug-CN", L"ckb-IQ", L"ks-Arab", L"tzm-Arab-MA", L"sd-Arab-PK", L"sd-Deva-IN", L"dv-MV", L"syr-SY", L"nqo-GN", L"yi-001", L"az-Arab", L"ja", L"ko", L"ru", L"el", L"hi", L"th", L"hy", L"ka", L"am", L"chr-Cher-US", L"iu-Cans-CA", L"ii-CN", L"km", L"lo", L"my", L"si", L"bo", L"en-Latn-US", L"en-Cyrl", L"ru-Latn", L"de-CH-1901", L"de-1996", L"ca-ES-valencia", L"en-US-posix", L"en\x4e2d", L"e n", L"en-US;q=1", L"es-ES_tradnl", L"es-ES-tradnl", L"de-DE_phoneb",
    L"abcd", L"en-u-ca-gregory-a-bb", L"en-u-attr-ca-gregory", L"en-u-ca", L"en-u-ca-gregory-ca-buddhist", L"en-u-nu-ca", L"en-t-ja-a-bb", L"zh-cmn", L"zh-yue-HK", L"zh-yue-Hant-HK", L"en-yue", L"en-abc-def", L"en-abc-def-ghi", L"en-abc-def-ghi-jkl", L"en-a1b2", L"en-1abc", L"en-Latn-Latn", L"en-US-GB", L"en-US-Latn", L"ja-JP-hepburn", L"ja-JP-x-a", L"de-DD-1996", L"iw-Latn-IL", L"th-Thai-TH", L"ru-Cyrl-RU",
    L"zh-Hans-TW", L"zh-Latn-CN", L"zh-MO", L"zh-SG", L"zh-MY", L"zh-US", L"zh-yue-CN", L"yue-Hant-HK", L"sgn-BE", L"sgn-US", L"en-0", L"en-0-ab", L"x-a-b-c", L"i-klingon-x-a", L"en-x-u-ca", L"uz-UZ", L"uz-Latn", L"az-AZ", L"sr-RS", L"sr-ME", L"mn-MN", L"pa-PK", L"ug", L"syr", L"mi", L"fil", L"ks-IN", L"no-NO", L"nn-NO", L"en-001", L"ja-US", L"ko-KP"};

static void tags()
{
    void *f = factory(kStatics); if (!f) return;
    for (auto t : kTags) {
        boolean b = 9; HRESULT hr = SLOT(f, 6, HSTRING, boolean *)(f, str(t), &b), why = 0; printf("%s: %08lx %d ", say(str(t)), hr, b);
        void *o = made(t, &why), *two = as(o, kLanguage2); printf("%08lx", why); if (!o) { puts(""); continue; }
        HSTRING h = 0; hr = SLOT(o, 6, HSTRING *)(o, &h); printf(" %s", say(h)); h = 0; HRESULT s = SLOT(o, 9, HSTRING *)(o, &h); printf(" %08lx %s", s, say(h));
        int way = -1; if (two) { s = SLOT(two, 6, int *)(two, &way); printf(" %08lx %d", s, way); }
        puts("");
    }
}

static void names()
{
    for (auto t : {L"en", L"en-US", L"EN-us", L"en-GB", L"zh", L"zh-CN", L"zh-Hans", L"zh-Hans-CN", L"zh-Hant-TW", L"zh-CHS", L"ja", L"ja-JP", L"de-DE", L"de-CH", L"fr", L"fr-CA", L"es-419", L"es-MX", L"pt-BR", L"ru-RU", L"ar-SA", L"he-IL", L"iw-IL", L"sr-Latn-RS", L"sr-Cyrl", L"nb-NO", L"no", L"xx", L"xx-YY", L"en-XX", L"en-FR", L"qps-ploc", L"und", L"x-private", L"en-x-a", L"en-u-ca-gregory", L"de-DE-u-co-phonebk", L"th-TH-u-nu-thai", L"i-klingon", L"zh-yue", L"yue-HK", L"en-Latn-US", L"en-Cyrl", L"de-DE-1996", L"ca-ES-valencia", L"tzm-Arab-MA", L"tlh", L"eng", L"eng-US", L"zho-CN"}) {
        void *o = made(t), *three = as(o, kLanguage3); printf("%s:", say(str(t))); if (!o) { puts(" none"); continue; }
        HSTRING h = 0; HRESULT hr = SLOT(o, 7, HSTRING *)(o, &h); printf(" %08lx %s", hr, say(h)); h = 0; hr = SLOT(o, 8, HSTRING *)(o, &h); printf(" %08lx %s", hr, say(h));
        if (three) { h = 0; hr = SLOT(three, 6, HSTRING *)(three, &h); printf(" %08lx %s", hr, say(h)); } puts("");
    }
}

static void subtags()
{
    for (auto t : {L"en-US", L"en-u-ca-gregory", L"EN-U-CA-Gregory", L"th-TH-u-nu-thai-ca-buddhist-x-me-Too", L"en-a-bb-cc-u-co-phonebk", L"x-private-Use", L"en-t-ja-latn-m0-ungegn", L"en-t-m0-ungegn", L"en-u-attr-ca-gregory", L"en-u-ca-islamic-civil-kn", L"en-u-kn-x-a-b"}) {
        void *o = made(t), *s = as(o, kSubtags); printf("%s:", say(str(t))); if (!s) { puts(" none"); continue; }
        for (auto k : {L"u", L"U", L"x", L"a", L"t", L"", L"uu", L"1", L"-", L"\x4e2d"}) {
            void *v = (void *)1; HRESULT hr = SLOT(s, 6, HSTRING, void **)(s, str(k), &v); printf(" %s %08lx", say(str(k)), hr); if (hr) { printf(" %s", !v ? "none" : "alone"); continue; }
            UINT32 n = 99; SLOT(v, 7, UINT32 *)(v, &n); printf(" [%u", n); for (UINT32 i = 0; i < n && i < 9; i++) { HSTRING h = 0; SLOT(v, 6, UINT32, HSTRING *)(v, i, &h); printf(" %s", say(h)); } printf("]");
        }
        puts("");
    }
}

static void mui()
{
    void *f = factory(kStatics3); if (!f) return;
    struct { const char *name; Langs *l; } all[] = {{"none", 0}, {"empty", list({})}, {"en-US", list({L"en-US"})}, {"EN-us", list({L"EN-us"})}, {"en", list({L"en"})}, {"zh", list({L"zh"})}, {"zh-Hans", list({L"zh-Hans"})}, {"zh-Hans-CN", list({L"zh-Hans-CN"})}, {"zh-CN", list({L"zh-CN"})}, {"zh-Hant-HK", list({L"zh-Hant-HK"})},
        {"three", list({L"fr-CA", L"de", L"ja"})}, {"twice", list({L"fr", L"fr", L"FR"})}, {"xx", list({L"xx"})}, {"xx fr", list({L"xx", L"fr"})}, {"bad", list({L"en_US"})}, {"fr bad", list({L"fr", L"en_US"})}, {"blank", list({L""})}, {"sr", list({L"sr-Latn"})}, {"no", list({L"no"})}, {"en-FR", list({L"en-FR"})}, {"unicode", list({L"de-DE-u-co-phonebk"})}, {"private", list({L"x-private"})}, {"es", list({L"es", L"es-419"})}, {"six", list({L"en-US", L"zh-Hans-CN", L"zh-Hant-TW", L"ja", L"ko", L"ru"})}};
    for (auto &a : all) {
        void *v = (void *)1; HRESULT hr = SLOT(f, 6, void *, void **)(f, a.l, &v); printf("%s: %08lx", a.name, hr); if (hr) { puts(!v ? " none" : " alone"); continue; }
        UINT32 n = 99; SLOT(v, 7, UINT32 *)(v, &n); printf(" [%u", n); for (UINT32 i = 0; i < n && i < 20; i++) { HSTRING h = 0; SLOT(v, 6, UINT32, HSTRING *)(v, i, &h); printf(" %s", say(h)); } puts("]");
    }
}

// 公开登记表（IANA language subtag registry）里会换名字的、两个字母的语言，机械地出成一串
static const wchar_t kNames[] = L"aa ab ae af ak am an ar as av ay az ba be bg bh bi bm bn bo br bs ca ce ch co cr cs cu cv cy da de dv dz ee el en eo es et eu fa ff fi fj fo fr fy ga gd gl gn gu gv ha he hi ho hr ht hu hy hz ia id ie ig ii ik in io is it iu iw ja ji jv jw ka kg ki kj kk kl km kn ko kr ks ku kv kw ky la lb lg li ln lo lt lu lv mg mh mi mk ml mn mo mr ms mt my na nb nd ne ng nl nn no nr nv ny oc oj om or os pa pi pl ps pt qu rm rn ro ru rw sa sc sd se sg sh si sk sl sm sn so sq sr ss st su sv sw ta te tg th ti tk tl tn to tr ts tt tw ty ug uk ur uz ve vi vo wa wo xh yi yo za zh zu aam adp ajp ajt asd aue ayx bgm bic bjd blg ccq cjr cka cmk coy cqu dek dit drh drr drw gav gfx ggn gli gti guv hrr ibi ilw jeg kgc kgh kgm koj krm ktr kvs kwq kxe kxl kzj kzt lak lii llo lmm meg mrd mst mwj myd myt nad ncp nns nnx nom nte nts nxu oun pat pcr pmc pmk pmu ppa ppr prp pry puz sca shl skk smd snb szd tdu thc thw thx tie tkk tlw tmk tmp tne tnf tpw tsf uok xba xia xkh xrq xss ybd yma ymt yol yos yuu zir zkb dsb frr frs gsw hsb kok mai men nds niu nqo nso tem tkl tmh tpi tvl zbl ar-aao ar-abh ar-abv ar-acm ar-acq ar-acw ar-acx ar-acy ar-adf sgn-ads ar-aeb ar-aec sgn-aed sgn-aen ar-afb sgn-afg ar-ajp sgn-ajs ar-apc ar-apd ar-arb ar-arq ar-ars ar-ary ar-arz sgn-ase sgn-asf sgn-asp sgn-asq sgn-asw ar-auz ar-avl ar-ayh ar-ayl ar-ayn ar-ayp ar-bbz sgn-bfi sgn-bfk ms-bjn sgn-bog sgn-bqn sgn-bqy ms-btj ms-bve sgn-bvl ms-bvu sgn-bzs zh-cdo sgn-cds zh-cjy zh-cmn zh-cnp ms-coa zh-cpx sgn-csc sgn-csd sgn-cse sgn-csf sgn-csg sgn-csl sgn-csn zh-csp sgn-csq sgn-csr sgn-csx zh-czh zh-czo sgn-doq sgn-dse sgn-dsl sgn-dsz ms-dup sgn-dyl sgn-ecs sgn-ehs sgn-esl sgn-esn sgn-eso sgn-eth sgn-fcs sgn-fjs sgn-fse sgn-fsl sgn-fss zh-gan sgn-gds kok-gom sgn-gse sgn-gsg sgn-gsm sgn-gss sgn-gus sgn-hab sgn-haf zh-hak sgn-hds ms-hji sgn-hks zh-hnm sgn-hos sgn-hps sgn-hsh sgn-hsl zh-hsn sgn-icl sgn-iks sgn-ils sgn-inl sgn-ins sgn-ise sgn-isg sgn-isr ms-jak ms-jax sgn-jcs sgn-jhs sgn-jks sgn-jls sgn-jos sgn-jsl sgn-jus sgn-kgi kok-knn ms-kvb sgn-kvk ms-kvr ms-kxd sgn-lbs ms-lce ms-lcf sgn-lgs ms-liw sgn-lls sgn-lsb sgn-lsc sgn-lsg sgn-lsl sgn-lsn sgn-lso sgn-lsp sgn-lst sgn-lsv sgn-lsw sgn-lsy lv-ltg zh-luh lv-lvs sgn-lws zh-lzh ms-max sgn-mdl ms-meo ms-mfa ms-mfb sgn-mfs ms-min zh-mnp ms-mqg sgn-mre sgn-msd ms-msi sgn-msr ms-mui sgn-mzc sgn-mzg sgn-mzy zh-nan sgn-nbs sgn-ncs sgn-nsi sgn-nsl sgn-nsp sgn-nsr sgn-nzs sgn-okl ms-orn ms-ors ms-pel ar-pga sgn-pgz sgn-pks sgn-prl sgn-prz sgn-psc sgn-psd ms-pse sgn-psg sgn-psl sgn-pso sgn-psp sgn-psr sgn-pys sgn-rib sgn-rms sgn-rnb sgn-rsi sgn-rsl sgn-rsm sgn-rsn sgn-sdl sgn-sfb sgn-sfs sgn-sgg sgn-sgx ar-shu zh-sjc sgn-slf sgn-sls sgn-sqk sgn-sqs sgn-sqx ar-ssh sgn-ssp sgn-ssr sgn-svk sw-swc sw-swh sgn-swl sgn-syy sgn-szs ms-tmw sgn-tse sgn-tsm sgn-tsq sgn-tss sgn-tsy sgn-tza sgn-ugn sgn-ugy sgn-ukl sgn-uks ms-urk uz-uzn uz-uzs sgn-vgt ms-vkk ms-vkt sgn-vsi sgn-vsl sgn-vsv sgn-wbs zh-wuu sgn-xki sgn-xml ms-xmm sgn-xms sgn-yds sgn-ygs sgn-yhs sgn-ysl sgn-ysm zh-yue sgn-zhk sgn-zib ms-zlm ms-zmi sgn-zsl ms-zsm en-BU en-DD en-FX en-TP en-YD en-ZR art-lojban cel-gaulish en-GB-oed i-ami i-bnn i-default i-enochian i-hak i-klingon i-lux i-mingo i-navajo i-pwn i-tao i-tay i-tsu no-bok no-nyn sgn-BE-FR sgn-BE-NL sgn-CH-DE zh-guoyu zh-hakka zh-min zh-min-nan zh-xiang az-Arab az-Cyrl az-Latn be-Latn bs-Cyrl bs-Latn de-1901 de-1996 de-AT-1901 de-AT-1996 de-CH-1901 de-CH-1996 de-DE-1901 de-DE-1996 en-boont en-scouse es-419 iu-Cans iu-Latn mn-Cyrl mn-Mong sgn-BR sgn-CO sgn-DE sgn-DK sgn-ES sgn-FR sgn-GB sgn-GR sgn-IE sgn-IT sgn-JP sgn-MX sgn-NI sgn-NL sgn-NO sgn-PT sgn-SE sgn-US sgn-ZA sl-nedis sl-rozaj sr-Cyrl sr-Latn tg-Arab tg-Cyrl uz-Cyrl uz-Latn yi-Latn zh-cmn zh-cmn-Hans zh-cmn-Hant zh-gan zh-Hans zh-Hans-CN zh-Hans-HK zh-Hans-MO zh-Hans-SG zh-Hans-TW zh-Hant zh-Hant-CN zh-Hant-HK zh-Hant-MO zh-Hant-SG zh-Hant-TW zh-wuu zh-yue ja-Latn-hepburn-heploc";
static const wchar_t kScripts[] = L"Adlm Afak Aghb Ahom Arab Aran Armi Armn Avst Bali Bamu Bass Batk Beng Berf Bhks Blis Bopo Brah Brai Bugi Buhd Cakm Cans Cari Cham Cher Chis Chrs Cirt Copt Cpmn Cprt Cyrl Cyrs Deva Diak Dogr Dsrt Dupl Egyd Egyh Egyp Elba Elym Ethi Gara Geok Geor Glag Gong Gonm Goth Gran Grek Gujr Gukh Guru Hanb Hang Hani Hano Hans Hant Hatr Hebr Hira Hluw Hmng Hmnp Hntl Hrkt Hung Inds Ital Jamo Java Jpan Jurc Kali Kana Kawi Khar Khmr Khoj Kitl Kits Knda Kore Kpel Krai Kthi Lana Laoo Latf Latg Latn Leke Lepc Limb Lina Linb Lisu Loma Lyci Lydi Mahj Maka Mand Mani Marc Maya Medf Mend Merc Mero Mlym Modi Mong Moon Mroo Mtei Mult Mymr Nagm Nand Narb Nbat Newa Nkdb Nkgb Nkoo Nshu Ogam Olck Onao Orkh Orya Osge Osma Ougr Palm Pauc Pcun Pelm Perm Phag Phli Phlp Phlv Phnx Piqd Plrd Prti Psin Ranj Rjng Rohg Roro Runr Samr Sara Sarb Saur Seal Sgnw Shaw Shrd Shui Sidd Sidt Sind Sinh Sogd Sogo Sora Soyo Sund Sunu Sylo Syrc Syre Syrj Syrn Tagb Takr Tale Talu Taml Tang Tavt Tayo Telu Teng Tfng Tglg Thaa Thai Tibt Tirh Tnsa Todr Tols Toto Tutg Ugar Vaii Visp Vith Wara Wcho Wole Xpeo Xsux Yezi Yiii Zanb Zinh Zmth Zsye Zsym Zxxx Zyyy Zzzz";

// 只打和问的不一样的：标签变了、有文字、从右写起、有短名字
static void one(const wchar_t *t, bool all)
{
    void *o = made(t); if (!o) { printf("%ls none\n", t); return; }
    HSTRING h = 0, s = 0, a = 0; int way = -1; SLOT(o, 6, HSTRING *)(o, &h); SLOT(o, 9, HSTRING *)(o, &s); void *two = as(o, kLanguage2), *three = as(o, kLanguage3); if (two) SLOT(two, 6, int *)(two, &way); if (three) SLOT(three, 6, HSTRING *)(three, &a);
    const wchar_t *tag = WindowsGetStringRawBuffer(h, 0), *script = WindowsGetStringRawBuffer(s, 0); bool same = !wcscmp(tag, t);
    if (all || !same || wcscmp(script, L"Zyyy") || way) { printf("%ls", t); if (!same) printf(" > %ls", tag); printf(" %ls %d", script, way); if (all) printf(" %s", say(a)); puts(""); }
    for (void *p : {o, two, three}) if (p) ((IUnknown *)p)->Release();
}

static void words(const wchar_t *list, const wchar_t *before) { wchar_t w[64]; for (const wchar_t *p = list; *p;) { int n = 0; wcscpy(w, before); n = (int)wcslen(w); while (*p && *p != ' ') w[n++] = *p++; w[n] = 0; while (*p == ' ') p++; one(w, false); } }
static void olds() { words(kNames, L""); }
static void scripts() { words(kScripts, L"en-"); }

// 系统认得的每种语言：标签、文字、方向、短名字；叫什么和系统另一处说的不一样才打
static BOOL CALLBACK each(wchar_t *name, DWORD, LPARAM)
{
    if (!*name) return TRUE; one(name, true); void *o = made(name); if (!o) return TRUE;
    HSTRING h = 0, d = 0, n = 0; SLOT(o, 6, HSTRING *)(o, &h); SLOT(o, 7, HSTRING *)(o, &d); SLOT(o, 8, HSTRING *)(o, &n); const wchar_t *tag = WindowsGetStringRawBuffer(h, 0); wchar_t mine[256] = L"", own[256] = L"";
    GetLocaleInfoEx(tag, LOCALE_SLOCALIZEDDISPLAYNAME, mine, 256); GetLocaleInfoEx(tag, LOCALE_SNATIVEDISPLAYNAME, own, 256);
    if (wcscmp(mine, WindowsGetStringRawBuffer(d, 0))) printf("   shown %s not %s\n", say(d), say(str(mine))); if (wcscmp(own, WindowsGetStringRawBuffer(n, 0))) printf("   own %s not %s\n", say(n), say(str(own)));
    return TRUE;
}
static void every() { EnumSystemLocalesEx(each, LOCALE_ALL, 0, 0); }

static void input()
{
    void *f = factory(kStatics), *g = factory(kStatics2); if (!f || !g) return; HKL was = GetKeyboardLayout(0), all[8]; int n = GetKeyboardLayoutList(8, all); printf("%d layouts, now %08x\n", n, (UINT)(UINT_PTR)was);
    for (auto t : {L"en-US", L"en", L"EN-us", L"en-GB", L"en-US-x-a", L"en-Latn-US"}) { boolean b = 9; HRESULT hr = SLOT(g, 6, HSTRING, boolean *)(g, str(t), &b); printf("try %s: %08lx %d, layout %s\n", say(str(t)), hr, b, GetKeyboardLayout(0) == was ? "same" : "moved"); }
}

int main(int argc, char **argv)
{
    setvbuf(stdout, 0, _IONBF, 0); RoInitialize(RO_INIT_MULTITHREADED); const char *w = argc > 1 ? argv[1] : "";
    struct { const char *name; void (*run)(); } all[] = {{"who", who}, {"tags", tags}, {"names", names}, {"subtags", subtags}, {"mui", mui}, {"olds", olds}, {"scripts", scripts}, {"every", every}, {"input", input}};
    for (auto &a : all) if (!*w || !strcmp(w, a.name)) { printf("-- %s\n", a.name); a.run(); }
    TerminateProcess(GetCurrentProcess(), 0);
}
