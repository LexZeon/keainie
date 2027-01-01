/* SPDX-License-Identifier: MIT
 * WinHTTP 自己记的 cookie（文档「WinHttpSendRequest」「Cookie Handling in WinHTTP」「WINHTTP_OPTION_DISABLE_FEATURE」，RFC 6265）：
 * 哪些域名、路径带得上，什么时候过期、换掉、删掉，几个一起时的次序，程序自己加的 Cookie 头怎么合。
 * 本机开一个小服务当代理，什么域名都由它答，不用真的网站。一行一题「题<制表符>服务收到的 Cookie 头」。
 * 编译：x86_64-w64-mingw32-gcc -O1 -static cookies.c -lwinhttp -lws2_32 */
#include <winsock2.h>
#include <windows.h>
#include <winhttp.h>
#include <stdio.h>
#include <string.h>

static SOCKET door;
static int port;
static char answer[8192]; /* 下一次答的那些头 */
static char after[200];   /* 转过去以后那一次答的 */
static char got[20000];    /* 这一次收到的 Cookie 头，几个用 | 隔开 */
static char status[64] = "200 OK";

static DWORD WINAPI serve(void *arg)
{
    for (;;) {
        static char buf[32768]; int n = 0, k; char *p; static char out[9000];
        SOCKET s = accept(door, NULL, NULL);
        if (s == INVALID_SOCKET) return 0;
        while (n < (int)sizeof buf - 1 && (k = recv(s, buf + n, sizeof buf - 1 - n, 0)) > 0) { n += k; buf[n] = 0; if (strstr(buf, "\r\n\r\n")) break; }
        got[0] = 0;
        for (p = strstr(buf, "\r\n"); p && p[2] && p[2] != '\r'; p = strstr(p + 2, "\r\n"))
            if (!_strnicmp(p + 2, "Cookie:", 7)) {
                char *e = strstr(p + 2, "\r\n");
                sprintf(got + strlen(got), "%s[%.*s]", got[0] ? "|" : "", (int)(e - p - 9), p + 9);
            }
        sprintf(out, "HTTP/1.1 %s\r\nContent-Length: 0\r\nConnection: close\r\n%s\r\n", status, answer);
        if (after[0]) { strcpy(answer, after); after[0] = 0; strcpy(status, "200 OK"); }
        send(s, out, strlen(out), 0);
        shutdown(s, SD_SEND); while (recv(s, buf, sizeof buf, 0) > 0) ; closesocket(s);
    }
}

static HINTERNET session;
static HINTERNET fresh(void)
{
    WCHAR proxy[40];
    if (session) WinHttpCloseHandle(session);
    wsprintfW(proxy, L"127.0.0.1:%d", port);
    return session = WinHttpOpen(L"k", WINHTTP_ACCESS_TYPE_NAMED_PROXY, proxy, NULL, 0);
}
static const WCHAR *extra; static DWORD off;
/* 去一趟 host/path，服务答 set 那些头 */
static void go(const WCHAR *host, const WCHAR *path, const char *set)
{
    HINTERNET c = WinHttpConnect(session, host, 80, 0), r = WinHttpOpenRequest(c, L"GET", path, NULL, NULL, NULL, 0);
    strcpy(answer, set ? set : ""); strcpy(got, "没到");
    if (off) WinHttpSetOption(r, WINHTTP_OPTION_DISABLE_FEATURE, &off, 4);
    if (!WinHttpSendRequest(r, extra, extra ? -1 : 0, NULL, 0, 0, 0) || !WinHttpReceiveResponse(r, NULL)) sprintf(got, "错 %lu", GetLastError());
    WinHttpCloseHandle(r); WinHttpCloseHandle(c);
}
static void see(const char *name, const WCHAR *host, const WCHAR *path)
{
    go(host, path, NULL); printf("%s\t%s\n", name, got);
}
/* 一回设、几个地方看 */
static void hosts(const char *name, const WCHAR *from, const char *set)
{
    static const WCHAR *const to[] = {L"a.test.com", L"b.a.test.com", L"c.b.a.test.com", L"test.com", L"xa.test.com", L"a.test.com.evil.com", L"A.TEST.com", L"b.test.com", L"evil.com"};
    char line[40];
    fresh(); go(from, L"/", set);
    for (int i = 0; i < 9; i++) { sprintf(line, "%s %d", name, i); see(line, to[i], L"/"); }
}
static void paths(const char *name, const WCHAR *from, const char *set)
{
    static const WCHAR *const to[] = {L"/", L"/foo", L"/foo/", L"/foo/bar", L"/foobar", L"/Foo", L"/foo?x=1", L"/foo/bar/baz", L"/x/foo"};
    char line[40];
    fresh(); go(L"a.test.com", from, set);
    for (int i = 0; i < 9; i++) { sprintf(line, "%s %d", name, i); see(line, L"a.test.com", to[i]); }
}
/* 先设 one，再设 two，看剩什么 */
static void twice(const char *name, const char *one, const char *two)
{
    fresh(); go(L"a.test.com", L"/", one); if (two) go(L"a.test.com", L"/", two);
    see(name, L"a.test.com", L"/");
}

static void domains(void)
{
    hosts("none", L"a.test.com", "Set-Cookie: k=v\r\n");
    hosts("same", L"a.test.com", "Set-Cookie: k=v; domain=a.test.com\r\n");
    hosts("dot", L"a.test.com", "Set-Cookie: k=v; domain=.a.test.com\r\n");
    hosts("upper", L"a.test.com", "Set-Cookie: k=v; DOMAIN=A.Test.COM\r\n");
    hosts("parent", L"a.test.com", "Set-Cookie: k=v; domain=test.com\r\n");
    hosts("dotparent", L"a.test.com", "Set-Cookie: k=v; domain=.test.com\r\n");
}
static void foreign(void)
{
    hosts("child", L"a.test.com", "Set-Cookie: k=v; domain=b.a.test.com\r\n");
    hosts("other", L"a.test.com", "Set-Cookie: k=v; domain=evil.com\r\n");
    hosts("top", L"a.test.com", "Set-Cookie: k=v; domain=com\r\n");
    hosts("dottop", L"a.test.com", "Set-Cookie: k=v; domain=.com\r\n");
    hosts("empty", L"a.test.com", "Set-Cookie: k=v; domain=\r\n");
    hosts("bare", L"a.test.com", "Set-Cookie: k=v; domain\r\n");
    hosts("tail", L"a.test.com", "Set-Cookie: k=v; domain=a.test.com.\r\n");
    hosts("part", L"xa.test.com", "Set-Cookie: k=v; domain=a.test.com\r\n");
}
static void path(void)
{
    paths("root", L"/", "Set-Cookie: k=v; path=/\r\n");
    paths("foo", L"/", "Set-Cookie: k=v; path=/foo\r\n");
    paths("fooslash", L"/", "Set-Cookie: k=v; path=/foo/\r\n");
    paths("none-foo", L"/foo", "Set-Cookie: k=v\r\n");
    paths("none-bar", L"/foo/bar", "Set-Cookie: k=v\r\n");
    paths("none-slash", L"/foo/", "Set-Cookie: k=v\r\n");
    paths("none-query", L"/foo/bar?q=/z/", "Set-Cookie: k=v\r\n");
    paths("noslash", L"/foo/bar", "Set-Cookie: k=v; path=foo\r\n");
    paths("empty", L"/foo/bar", "Set-Cookie: k=v; path=\r\n");
    paths("bare", L"/foo/bar", "Set-Cookie: k=v; path\r\n");
}
static void life(void)
{
    twice("max-age", "Set-Cookie: k=v; max-age=100\r\n", NULL);
    twice("max-age-0", "Set-Cookie: k=v\r\n", "Set-Cookie: k=w; max-age=0\r\n");
    twice("max-age-neg", "Set-Cookie: k=v\r\n", "Set-Cookie: k=w; max-age=-5\r\n");
    twice("max-age-bad", "Set-Cookie: k=v\r\n", "Set-Cookie: k=w; max-age=abc\r\n");
    twice("max-age-0-first", "Set-Cookie: k=v; max-age=0\r\n", NULL);
    twice("expires-past", "Set-Cookie: k=v\r\n", "Set-Cookie: k=w; expires=Thu, 01 Jan 1970 00:00:00 GMT\r\n");
    twice("expires-past2", "Set-Cookie: k=v\r\n", "Set-Cookie: k=w; expires=Thu, 01-Jan-1981 00:00:00 GMT\r\n");
    twice("expires-past-first", "Set-Cookie: k=v; expires=Thu, 01 Jan 1981 00:00:00 GMT\r\n", NULL);
    twice("expires-later", "Set-Cookie: k=v; expires=Fri, 01 Jan 2100 00:00:00 GMT\r\n", NULL);
    twice("expires-dash", "Set-Cookie: k=v; expires=Fri, 01-Jan-2100 00:00:00 GMT\r\n", NULL);
    twice("expires-bad", "Set-Cookie: k=v\r\n", "Set-Cookie: k=w; expires=someday\r\n");
    twice("expires-empty", "Set-Cookie: k=v\r\n", "Set-Cookie: k=w; expires=\r\n");
    twice("both-age-wins", "Set-Cookie: k=v; expires=Thu, 01 Jan 1981 00:00:00 GMT; max-age=100\r\n", NULL);
    twice("both-old", "Set-Cookie: k=v; expires=Fri, 01 Jan 2100 00:00:00 GMT; max-age=0\r\n", NULL);
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=v; max-age=1\r\n"); see("one-second 0", L"a.test.com", L"/"); Sleep(2300); see("one-second 1", L"a.test.com", L"/");
}
static void shape(void)
{
    twice("replace", "Set-Cookie: k=v\r\n", "Set-Cookie: k=w\r\n");
    twice("case-name", "Set-Cookie: k=v\r\n", "Set-Cookie: K=w\r\n");
    twice("two", "Set-Cookie: a=1\r\nSet-Cookie: b=2\r\n", NULL);
    twice("three", "Set-Cookie: a=1\r\nSet-Cookie: b=2\r\n", "Set-Cookie: c=3\r\n");
    twice("again", "Set-Cookie: a=1\r\nSet-Cookie: b=2\r\n", "Set-Cookie: a=3\r\n");
    twice("same-twice", "Set-Cookie: a=1\r\nSet-Cookie: a=2\r\n", NULL);
    twice("comma", "Set-Cookie: a=1, b=2\r\n", NULL);
    twice("no-value", "Set-Cookie: k\r\n", NULL);
    twice("empty-value", "Set-Cookie: k=\r\n", NULL);
    twice("no-name", "Set-Cookie: =v\r\n", NULL);
    twice("nothing", "Set-Cookie: \r\n", NULL);
    twice("equals", "Set-Cookie: k=a=b=c\r\n", NULL);
    twice("quoted", "Set-Cookie: k=\"a b\"\r\n", NULL);
    twice("quoted-semi", "Set-Cookie: k=\"a;b\"\r\n", NULL);
    twice("spaces", "Set-Cookie:   k  =  a b  ; path=/\r\n", NULL);
    twice("attr-spaces", "Set-Cookie: k=v ;  path = / ; domain = a.test.com\r\n", NULL);
    twice("httponly", "Set-Cookie: k=v; HttpOnly\r\n", NULL);
    twice("secure", "Set-Cookie: k=v; Secure\r\n", NULL);
    twice("samesite", "Set-Cookie: k=v; SameSite=Strict\r\n", NULL);
    twice("unknown", "Set-Cookie: k=v; foo=bar; baz\r\n", NULL);
    twice("lower-header", "set-cookie: k=v\r\n", NULL);
    twice("cookie2", "Set-Cookie2: k=v\r\n", NULL);
    twice("host-prefix", "Set-Cookie: __Host-k=v; path=/\r\n", NULL);
    twice("secure-prefix", "Set-Cookie: __Secure-k=v\r\n", NULL);
}
static void order(void)
{
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: a=1; path=/\r\nSet-Cookie: b=2; path=/foo\r\nSet-Cookie: c=3; path=/foo/bar\r\n");
    see("paths-up", L"a.test.com", L"/foo/bar");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: c=3; path=/foo/bar\r\nSet-Cookie: b=2; path=/foo\r\nSet-Cookie: a=1; path=/\r\n");
    see("paths-down", L"a.test.com", L"/foo/bar");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=1; path=/\r\nSet-Cookie: k=2; path=/foo\r\n");
    see("same-name", L"a.test.com", L"/foo");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: a=1; domain=test.com\r\nSet-Cookie: b=2\r\nSet-Cookie: c=3; domain=a.test.com\r\n");
    see("domains", L"a.test.com", L"/");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=1; domain=test.com\r\nSet-Cookie: k=2\r\nSet-Cookie: k=3; domain=a.test.com\r\n");
    see("same-name-domains", L"a.test.com", L"/");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=1; domain=test.com\r\n"); go(L"b.test.com", L"/", "Set-Cookie: k=2; domain=test.com\r\n");
    see("from-two-hosts", L"a.test.com", L"/");
}
static void mine(void)
{
    extra = L"Cookie: m=1"; fresh(); see("only-mine", L"a.test.com", L"/");
    go(L"a.test.com", L"/", "Set-Cookie: k=v\r\n"); see("both", L"a.test.com", L"/");
    extra = L"Cookie: k=mine"; see("same-name", L"a.test.com", L"/");
    extra = L"Cookie: m=1\r\nCookie: n=2"; see("two-mine", L"a.test.com", L"/");
    extra = L"Cookie:"; see("empty-mine", L"a.test.com", L"/");
    extra = NULL;
    off = WINHTTP_DISABLE_COOKIES; see("disabled", L"a.test.com", L"/"); go(L"a.test.com", L"/", "Set-Cookie: z=1\r\n");
    extra = L"Cookie: m=1"; see("disabled-mine", L"a.test.com", L"/"); extra = NULL;
    off = 0; see("after-disabled", L"a.test.com", L"/");
    HINTERNET old = session; session = NULL; fresh(); see("other-session", L"a.test.com", L"/"); WinHttpCloseHandle(old);
    /* 转到别处：路上给的带不带 */
    fresh(); strcpy(status, "302 Found"); go(L"a.test.com", L"/", "Set-Cookie: r=1\r\nX: y\r\n"); strcpy(status, "200 OK"); see("redirect-left", L"a.test.com", L"/");
    fresh(); strcpy(status, "404 Not Found"); go(L"a.test.com", L"/", "Set-Cookie: r=1\r\n"); strcpy(status, "200 OK"); see("not-found", L"a.test.com", L"/");
    fresh(); go(L"box", L"/", "Set-Cookie: k=v\r\n"); see("single", L"box", L"/");
    fresh(); go(L"box", L"/", "Set-Cookie: k=v; domain=box\r\n"); see("single-domain", L"box", L"/");
    fresh(); go(L"box", L"/", "Set-Cookie: k=v; domain=.box\r\n"); see("single-dot", L"box", L"/");
}

static void dates(void)
{
    static const char *const when[] = {
        "Fri, 01 Jan 2100 00:00:00 GMT", "Friday, 01-Jan-99 00:00:00 GMT", "Friday, 01-Jan-49 00:00:00 GMT", "Friday, 01-Jan-70 00:00:00 GMT", "Fri Jan  1 00:00:00 2100", "Thu Jan  1 00:00:00 1981",
        "01 Jan 2100 00:00:00 GMT", "01 Jan 1981 00:00:00 GMT", "Thu, 01 Jan 1981 00:00:00", "Thu, 01 Jan 1981 00:00:00 UTC", "Thu, 01 Jan 1981", "Thu, 1 Jan 1981 0:0:0 GMT", "0", "-1", "1981-01-01T00:00:00Z",
        "Mon, 01 Jan 1981 00:00:00 GMT", "Thu, 01 Jan 1601 00:00:00 GMT", "Thu, 32 Jan 1981 00:00:00 GMT", "\"Thu, 01 Jan 1981 00:00:00 GMT\"", "thu, 01 jan 1981 00:00:00 gmt", "Thu, 01 January 1981 00:00:00 GMT",
        "Thu, 1 Jan 1981 00:00:00 GMT", "Thu, 01 Jan 1981 0:00:00 GMT", "Thu 01 Jan 1981 00:00:00 GMT", "Thu,01 Jan 1981 00:00:00 GMT", "Thu, 01 Jan 81 00:00:00 GMT", "Thu, 01-Jan-81 00:00:00 GMT",
        "Thu, 01 Jan 1981 00:00:00 EST", "Thu, 01 Jan 1981 00:00:00 +0000", "Thu, 01 Jan 1981 00:00:00GMT", "Thu, 01 Jan 1981 00:00:00 x", "Xyz, 01 Jan 1981 00:00:00 GMT", "Thu, 01 Foo 1981 00:00:00 GMT", "Thu, 01 Ja 1981 00:00:00 GMT",
        "Thu, 01/Jan/1981 00:00:00 GMT", "Thu, 01 Jan 1981 24:00:00 GMT", "Thu, 01 Jan 1981 00:60:00 GMT", "Thu, 29 Feb 1981 00:00:00 GMT", "Thu, 31 Jun 1981 00:00:00 GMT", "Thu, 00 Jan 1981 00:00:00 GMT", "Thu, 01 Jan 1600 00:00:00 GMT", "Thu, 01 Jan 198 00:00:00 GMT",
        "Thu, 01-Jan-50 00:00:00 GMT", "Thu, 01-Jan-69 00:00:00 GMT", "Thu, 01-Jan-71 00:00:00 GMT", "Thu, 01-Jan-79 00:00:00 GMT", "Thu, 01-Jan-80 00:00:00 GMT", "Thu, 01-Jan-82 00:00:00 GMT", "Thu, 01-Jan-00 00:00:00 GMT", "Thu, 01-Jan-26 00:00:00 GMT",
        "Thu, 01 Jan 1981 00:00 GMT", "Thu, 01 Jan 1981 GMT", "Jan, 01 Thu 1981 00:00:00 GMT", "Thu, Jan 01 1981 00:00:00 GMT", "Thu, 1981 Jan 01 00:00:00 GMT", "x Thu, 01 Jan 1981 00:00:00 GMT", "Thu, 01 Jan 1981 00:00:00 GMT x", "Thu,  01  Jan  1981  00:00:00  GMT", "Thursday, 01 Jan 1981 00:00:00 GMT", "T, 01 Jan 1981 00:00:00 GMT", ", 01 Jan 1981 00:00:00 GMT",
    };
    char set[200];
    for (int i = 0; i < (int)(sizeof when / sizeof *when); i++) {
        sprintf(set, "Set-Cookie: k=v; expires=%s\r\n", when[i]);
        fresh(); go(L"a.test.com", L"/", set); see(when[i], L"a.test.com", L"/");
    }
}
static void more(void)
{
    static char big[7000];
    fresh(); go(L"a.co.uk", L"/", "Set-Cookie: k=v; domain=co.uk\r\n"); see("co.uk", L"a.co.uk", L"/"); see("co.uk other", L"b.co.uk", L"/");
    fresh(); go(L"a.github.io", L"/", "Set-Cookie: k=v; domain=github.io\r\n"); see("github.io", L"a.github.io", L"/"); see("github.io other", L"b.github.io", L"/");
    fresh(); go(L"a.b.local", L"/", "Set-Cookie: k=v; domain=b.local\r\n"); see("b.local", L"a.b.local", L"/");
    fresh(); go(L"10.1.2.3", L"/", "Set-Cookie: k=v\r\n"); see("address", L"10.1.2.3", L"/"); see("address-below", L"9.10.1.2.3", L"/");
    fresh(); go(L"10.1.2.3", L"/", "Set-Cookie: k=v; domain=1.2.3\r\n"); see("address-part", L"10.1.2.3", L"/");
    fresh(); go(L"10.1.2.3", L"/", "Set-Cookie: k=v; domain=10.1.2.3\r\n"); see("address-same", L"10.1.2.3", L"/");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: c=3; domain=a.test.com\r\nSet-Cookie: a=1; domain=test.com\r\n"); see("parent-last", L"a.test.com", L"/");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: a=1; domain=test.com; path=/foo\r\nSet-Cookie: c=3; domain=a.test.com\r\n"); see("parent-longer-path", L"a.test.com", L"/foo");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=1; path=/\r\nSet-Cookie: k=2; path=/foo\r\n"); go(L"a.test.com", L"/", "Set-Cookie: k=; path=/; expires=Thu, 01 Jan 1981 00:00:00 GMT\r\n"); see("delete-one-path", L"a.test.com", L"/foo");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=1; domain=test.com\r\n"); go(L"a.test.com", L"/", "Set-Cookie: k=; expires=Thu, 01 Jan 1981 00:00:00 GMT\r\n"); see("delete-other-domain", L"a.test.com", L"/");
    twice("path-twice", "Set-Cookie: k=v; path=/foo; path=/\r\n", NULL); twice("path-twice-back", "Set-Cookie: k=v; path=/; path=/foo\r\n", NULL);
    twice("domain-twice", "Set-Cookie: k=v; domain=evil.com; domain=a.test.com\r\n", NULL); twice("domain-twice-back", "Set-Cookie: k=v; domain=a.test.com; domain=evil.com\r\n", NULL);
    twice("empty-replaces", "Set-Cookie: k=v\r\n", "Set-Cookie: k=\r\n"); twice("no-value-replaces", "Set-Cookie: k=v\r\n", "Set-Cookie: k\r\n"); twice("no-names", "Set-Cookie: =v\r\n", "Set-Cookie: =w\r\n"); twice("no-name-and-bare", "Set-Cookie: v\r\n", "Set-Cookie: =w\r\n");
    for (int n = 4000; n <= 6000; n += 500) {
        char name[20]; strcpy(big, "Set-Cookie: k="); memset(big + 14, 'x', n); strcpy(big + 14 + n, "\r\n");
        fresh(); go(L"a.test.com", L"/", big); go(L"a.test.com", L"/", NULL); sprintf(name, "big %d", n); printf("%s\t%d\n", name, (int)strlen(got));
    }
    fresh(); for (int i = 0; i < 70; i++) { char one[60]; sprintf(one, "Set-Cookie: k%d=v\r\n", i); go(L"a.test.com", L"/", one); }
    go(L"a.test.com", L"/", NULL); { int c = 0; for (char *p = got; *p; p++) c += *p == '='; printf("many\t%d %.24s\n", c, got); }
    /* 转过去：路上给的，到那头带不带 */
    fresh(); strcpy(status, "302 Found"); strcpy(after, "X: y\r\n"); go(L"a.test.com", L"/", "Location: http://b.test.com/next\r\nSet-Cookie: d=1; domain=test.com\r\nSet-Cookie: h=2\r\n"); strcpy(status, "200 OK"); printf("redirect\t%s\n", got);
    extra = L"Cookie: m=1"; fresh(); strcpy(status, "302 Found"); strcpy(after, "X: y\r\n"); go(L"a.test.com", L"/", "Location: /next\r\nSet-Cookie: h=2\r\n"); strcpy(status, "200 OK"); printf("redirect-mine\t%s\n", got); extra = NULL;
}

/* 哪些结尾不许当域名 */
static void suffix(void)
{
    static const WCHAR *const names[] = {L"com.cn", L"ac.uk", L"co.jp", L"edu.au", L"foo.cn", L"ab.cn", L"abc.cn", L"tokyo.jp", L"com.com", L"co.com", L"foo.uk", L"gov.uk", L"org.uk", L"net.nz", L"or.jp", L"ne.jp", L"go.kr", L"mil.br", L"int.ru", L"info.pl", L"biz.tr", L"web.za", L"firm.in",
        L"nom.br", L"blogspot.com", L"appspot.com", L"cloudfront.net", L"b.test", L"local", L"localhost", L"co.local", L"com.test", L"com.io", L"x.cn", L"xy.com", L"a.io", L"ab.io", L"abc.io", L"abcd.io", L"bb.cc", L"kyoto.jp", L"city.kobe.jp", L"k12.ca.us", L"ca.us", L"nsw.edu.au", L"sch.uk", L"ltd.uk", L"plc.uk", L"me.uk", L"police.uk"};
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) {
        WCHAR host[100]; char set[200];
        wsprintfW(host, L"h.%s", names[i]); sprintf(set, "Set-Cookie: k=v; domain=%ls\r\n", names[i]);
        fresh(); go(host, L"/", set); go(host, L"/", NULL); printf("%ls\t%s\n", names[i], got);
    }
}
static int count(const char *s) { int c = 0; for (; *s; s++) c += *s == '='; return c; }
static void fill(const WCHAR *host, const char *tail, int from, int to)
{
    for (int i = from; i < to; i++) { char one[100]; sprintf(one, "Set-Cookie: k%d=v%s\r\n", i, tail); go(host, L"/", one); }
}
static void limits(void)
{
    static char big[7000]; char name[30];
    for (int n = 5090; n <= 5130; n += 29) {
        strcpy(big, "Set-Cookie: k="); memset(big + 14, 'x', n); strcpy(big + 14 + n, "\r\n");
        fresh(); go(L"a.test.com", L"/", big); go(L"a.test.com", L"/", NULL); sprintf(name, "value %d", n); printf("%s\t%d\n", name, (int)strlen(got));
    }
    for (int n = 5080; n <= 5130; n += 5) {
        strcpy(big, "Set-Cookie: k="); memset(big + 14, 'x', n); strcpy(big + 14 + n, "; path=/; httponly\r\n");
        fresh(); go(L"a.test.com", L"/", big); go(L"a.test.com", L"/", NULL); sprintf(name, "with-path %d", n); printf("%s\t%d\n", name, (int)strlen(got));
    }
    fresh(); fill(L"a.test.com", "", 0, 50); fill(L"a.test.com", "; domain=test.com", 50, 100); go(L"a.test.com", L"/", NULL); printf("two-domains\t%d %.24s\n", count(got), got);
    fresh(); fill(L"a.test.com", "; path=/x", 0, 50); fill(L"a.test.com", "", 50, 100); go(L"a.test.com", L"/x", NULL); printf("two-paths\t%d %.24s\n", count(got), got);
    fresh(); fill(L"a.test.com", "", 0, 50); go(L"a.test.com", L"/", "Set-Cookie: k0=again\r\n"); fill(L"a.test.com", "", 50, 52); go(L"a.test.com", L"/", NULL); printf("touched\t%d %.40s ... %s\n", count(got), got, got + strlen(got) - 20);
    fresh(); fill(L"a.test.com", "", 0, 50); go(L"a.test.com", L"/", "Set-Cookie: k7=; expires=Thu, 01 Jan 1981 00:00:00 GMT\r\n"); fill(L"a.test.com", "", 50, 52); go(L"a.test.com", L"/", NULL); printf("freed\t%d ... %s\n", count(got), got + strlen(got) - 20);
}
/* 同一个请求句柄发几次；自己看得见的请求头；到点才没 */
static void again(void)
{
    HINTERNET c, r; WCHAR text[300]; DWORD n; char later[100]; SYSTEMTIME t; FILETIME f; ULARGE_INTEGER u;
    static const char *const day[] = {"Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"}, *const month[] = {"Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"};
    for (int mine = 0; mine < 2; mine++) {
        fresh(); c = WinHttpConnect(session, L"a.test.com", 80, 0); r = WinHttpOpenRequest(c, L"GET", L"/", NULL, NULL, NULL, 0);
        if (mine) WinHttpAddRequestHeaders(r, L"Cookie: m=1", -1, WINHTTP_ADDREQ_FLAG_ADD);
        for (int i = 0; i < 4; i++) {
            sprintf(answer, i < 3 ? "Set-Cookie: k%d=v\r\n" : "Set-Cookie: k0=w\r\n", i); strcpy(got, "没到");
            WinHttpSendRequest(r, NULL, 0, NULL, 0, 0, 0); WinHttpReceiveResponse(r, NULL); printf("send %d %d\t%s\n", mine, i, got);
            n = sizeof text; text[0] = 0; if (!WinHttpQueryHeaders(r, WINHTTP_QUERY_COOKIE | WINHTTP_QUERY_FLAG_REQUEST_HEADERS, NULL, text, &n, NULL)) wsprintfW(text, L"错 %d", GetLastError());
            printf("seen %d %d\t%ls\n", mine, i, text);
            while (WinHttpQueryDataAvailable(r, &n) && n) { char b[100]; WinHttpReadData(r, b, sizeof b, &n); }
        }
        WinHttpCloseHandle(r); WinHttpCloseHandle(c);
    }
    GetSystemTimeAsFileTime(&f); u.LowPart = f.dwLowDateTime; u.HighPart = f.dwHighDateTime; u.QuadPart += 30000000; f.dwLowDateTime = u.LowPart; f.dwHighDateTime = u.HighPart; FileTimeToSystemTime(&f, &t);
    sprintf(later, "Set-Cookie: k=v; expires=%s, %02d %s %04d %02d:%02d:%02d GMT\r\n", day[t.wDayOfWeek], t.wDay, month[t.wMonth - 1], t.wYear, t.wHour, t.wMinute, t.wSecond);
    fresh(); go(L"a.test.com", L"/", later); see("soon 0", L"a.test.com", L"/"); Sleep(4000); see("soon 1", L"a.test.com", L"/");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=v; path=/a\r\nSet-Cookie: j=v; path=/A%20b\r\n"); see("path-escape", L"a.test.com", L"/A%20b"); see("path-space", L"a.test.com", L"/A b");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: =\r\nSet-Cookie: ;path=/\r\nSet-Cookie:  = x\r\n"); see("odd", L"a.test.com", L"/");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=v;path=/foo;secure=1\r\nSet-Cookie: j=v;;path=/foo\r\nSet-Cookie: i=v,path=/foo\r\n"); see("tight", L"a.test.com", L"/"); see("tight foo", L"a.test.com", L"/foo");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=v; path=\"/foo\"\r\nSet-Cookie: j=v; domain=\"test.com\"\r\n"); see("quoted-attr", L"a.test.com", L"/foo"); see("quoted-attr b", L"b.test.com", L"/foo");
}

static void last(void)
{
    static const char *const when[] = {
        "Thu, 01 January 1981 00:00:00", "Thu Jan  1 00:00:00 1981 GMT", "Thursday Jan  1 00:00:00 1981", "01 January 1981 00:00:00 GMT", "Thursday, 1 Jan 1981 0:0:0 GMT", "Thu, 01 Jan 1981 0:0:0 GMT", "Thu, 01 Jan 1981 0:0:00 GMT", "Thu, 01 January 1981 GMT and more words",
        "Thu, 01 January 1981 00:00 GMT", "Thu, 01 January 1981 00:00:00 EST", "Thu, 01 January 1981 00:00:00 1", "Thu, 01 Janissary 1981 00:00:00 GMT", "Thurday, 01 Jan 1981 00:00:00 GMT", "Th, 01 January 1981 00:00:00 GMT", "J, 01 January 1981 00:00:00 GMT", "Thu, 01 J 1981 00:00:00 GMT and more",
        "Thu, 01 D 1981 00:00:00 GMT and more", "Thu, 01 Ma 1981 00:00:00 GMT and more", "Thu, 01 January 1981 00:00:00 UTC", "Thu, 01 January 1981 00:00:00 Z", "Thu, 01 January 1981 00:00:00 PST", "Thu, 01 January 1981 00:00:00 GMT+0100",
    };
    char set[200];
    for (int i = 0; i < (int)(sizeof when / sizeof *when); i++) { sprintf(set, "Set-Cookie: k=v; expires=%s\r\n", when[i]); fresh(); go(L"a.test.com", L"/", set); see(when[i], L"a.test.com", L"/"); }
    fresh(); go(L"ab.cn", L"/", "Set-Cookie: k=v; domain=ab.cn\r\n"); see("self short", L"ab.cn", L"/");
    fresh(); go(L"ab.cn", L"/", "Set-Cookie: k=v; domain=.ab.cn\r\n"); see("self short dot", L"ab.cn", L"/");
    fresh(); go(L"co.uk", L"/", "Set-Cookie: k=v; domain=CO.uk\r\n"); see("self upper", L"co.uk", L"/");
    fresh(); go(L"ab.cn", L"/", "Set-Cookie: k=v\r\n"); see("self none", L"ab.cn", L"/"); see("self none below", L"x.ab.cn", L"/");
    fresh(); go(L"box", L"/", "Set-Cookie: k=v\r\n"); see("single below", L"x.box", L"/");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=v; domain=..test.com\r\n"); see("two dots", L"a.test.com", L"/");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: k=v; domain=.\r\n"); see("only dot", L"a.test.com", L"/");
    fresh(); go(L"a.test.com", L"/", "Set-Cookie: a=1; domain=test.com\r\nSet-Cookie: b=2\r\nSet-Cookie: c=3; domain=test.com\r\nSet-Cookie: d=4\r\n"); see("interleaved", L"a.test.com", L"/");
    go(L"a.test.com", L"/", "Set-Cookie: a=5; domain=test.com\r\n"); see("interleaved again", L"a.test.com", L"/");
}

int main(int argc, char **argv)
{
    static const struct { const char *name; void (*run)(void); } parts[] = {{"domains", domains}, {"foreign", foreign}, {"path", path}, {"life", life}, {"shape", shape}, {"order", order}, {"mine", mine}, {"dates", dates}, {"more", more}, {"suffix", suffix}, {"limits", limits}, {"again", again}, {"last", last}};
    struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; int n = sizeof a; WSADATA w;
    setvbuf(stdout, NULL, _IONBF, 0);
    WSAStartup(0x202, &w); door = socket(AF_INET, SOCK_STREAM, 0); bind(door, (struct sockaddr *)&a, sizeof a); listen(door, 20);
    getsockname(door, (struct sockaddr *)&a, &n); port = ntohs(a.sin_port); CreateThread(NULL, 0, serve, NULL, 0, NULL);
    for (int i = 0; i < 13; i++) if (argc < 2 || !strcmp(argv[1], parts[i].name)) parts[i].run();
    TerminateProcess(GetCurrentProcess(), 0);
}
