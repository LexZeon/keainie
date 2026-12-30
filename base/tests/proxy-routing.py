# SPDX-License-Identifier: LGPL-2.1-or-later
"""从指定的 Wine 源码取真实分流函数，只喂假的代理，既不查系统也不联网。"""
import sys
from pathlib import Path

root = Path(sys.argv[1])
inet = (root / "wininet/internet.c").read_text()
http = (root / "winhttp/session.c").read_text()
web = (root / "wininet/http.c").read_text()

def function(source, name):
    at = source.index(name)
    return source[at:source.index("\n}", at) + 2]

print(r"""
#include <wchar.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef const wchar_t *LPCWSTR;
typedef wchar_t WCHAR;
typedef int BOOL;
#define TRUE 1
#define FALSE 0
#define TRACE(...)
#define lstrlenW wcslen
#define wcsnicmp wcsncasecmp
#define wcsicmp wcscasecmp
#define MAX_HOST_NAME_LENGTH 256
static WCHAR *strndupW(LPCWSTR p,size_t n) {
    WCHAR *s = calloc(n+1,sizeof(*s));
    if(s) wmemcpy(s,p,n);
    return s;
}
""")
print(function(inet,"WCHAR *INTERNET_FindProxyForProtocol("))
print(r"""
#define ARRAY_SIZE(a) (sizeof(a)/sizeof(*a))
typedef struct {LPCWSTR str;int len;} substr_t;
static substr_t substr(LPCWSTR s,int n) {return (substr_t){s,n};}
""")
if "static BOOL ipv4_prefix(" in http:
    print(function(http,"static BOOL ipv4_prefix("))
if "static DWORD select_route(" in http:
    if "static BOOL ipv4_prefix(" in web:
        print(function(web,"static BOOL ipv4_prefix(").replace("ipv4_prefix", "inet_prefix"))
    print(function(web,"static BOOL HTTP_DomainMatches(").replace("ipv4_prefix", "inet_prefix"))
    print(function(web,"static BOOL HTTP_ShouldBypassProxy("))
print(function(http,"static BOOL domain_matches("))
print(r"""
static int basic(void) {
    const WCHAR *list=L"http=a:8080;https=b:443;socks=c:1080";
    WCHAR *a=INTERNET_FindProxyForProtocol(list,L"http");
    WCHAR *b=INTERNET_FindProxyForProtocol(list,L"https");
    if(!a || !b || wcscmp(a,L"a:8080") || wcscmp(b,L"b:443")) {
        puts("失败：HTTP 和 HTTPS 没有分开"); return 1;
    }
    free(a); free(b);
    if(!domain_matches(L"169.254.2.1",L"169.254.*") ||
       domain_matches(L"169.254.evil.invalid",L"169.254.*") ||
       !domain_matches(L"lab",L"<local>") ||
       !domain_matches(L"x.local",L"*.local") || domain_matches(L"xlocal",L"*.local")) {
        puts("失败：例外名单"); return 1;
    }
    puts("HTTP、HTTPS、三类例外通过");
    return 0;
}
""")

# 原版分流题只取前面的函数。
if "static DWORD select_route(" not in http:
    print("int main(void) { return basic(); }")
    sys.exit(0)

# 微软 RegGetValueW：问长度和取内容之间，VPN 可能加长例外表。
print(r"""
typedef unsigned int DWORD;
typedef int LONG,HKEY;
typedef struct {
    DWORD flags;
    WCHAR *proxy, *proxyBypass, *autoconf_url;
} proxyinfo_t;
#define RRF_RT_REG_SZ 1
#define RRF_RT_REG_DWORD 2
#define ERROR_FILE_NOT_FOUND 2
#define ERROR_MORE_DATA 234
#define ERROR_INVALID_DATA 13
#define ERROR_NOT_ENOUGH_MEMORY 8
#define ERROR_SUCCESS 0
#define PROXY_TYPE_DIRECT 1
#define PROXY_TYPE_PROXY 2
#define PROXY_TYPE_AUTO_DETECT 4
#define PROXY_TYPE_AUTO_PROXY_URL 8
#define RegOpenKeyW(key,name,out) (*(out)=1,(key)==1)
#define HKEY_CURRENT_USER 0
#define RegCloseKey(k) ((void)0)
#define load_connection_settings(...) ((void)0)
static void FreeProxyInfo(proxyinfo_t *p) {free(p->proxy);free(p->proxyBypass);free(p->autoconf_url);}
static int mode,reads;
static LONG RegGetValueW(HKEY key,void *path,LPCWSTR name,DWORD type,void *unused,void *out,DWORD *size) {
    if(!wcscmp(name,L"ProxyEnable")) {*(DWORD *)out=1;return 0;}
    LPCWSTR value=L"http=proxy.invalid:80";
    if(!wcscmp(name,L"ProxyOverride")) {
        value=reads++?L"*.local;*.corp.invalid":L"*.local";
        if(out && mode) return ERROR_MORE_DATA;
    } else if(wcscmp(name,L"ProxyServer")) return ERROR_FILE_NOT_FOUND;
    DWORD cap=*size;
    *size=(wcslen(value)+1)*sizeof(WCHAR);
    if(out && cap<*size) return ERROR_MORE_DATA;
    if(out) memcpy(out,value,*size);
    return 0;
}
""")
print(function(inet,"static BOOL load_string(" if "static BOOL load_string(" in inet else "static LONG load_string("))
print(function(inet,"static LONG INTERNET_LoadProxySettings("))
print(r"""
static int changed(void) {
    proxyinfo_t p;
    int errors=0;
    for(mode=0;mode<2;mode++) {
        reads=0;
        LONG ret=INTERNET_LoadProxySettings(&p);
        if(mode) errors+=!ret;
        else errors+=ret || !p.proxyBypass || wcscmp(p.proxyBypass,L"*.local;*.corp.invalid");
        if(!ret) FreeProxyInfo(&p);
    }
    printf("例外表在读取时变长，错误 %d\n",errors);
    return errors;
}
""")

print(r"""
struct connect { WCHAR *hostname,*servername; int hostport,serverport,proxied,resolved; };
#define ERROR_SUCCESS 0
#define ERROR_OUTOFMEMORY 14
#define ERROR_INVALID_PARAMETER 87
#define WINHTTP_ACCESS_TYPE_NO_PROXY 1
#define WINHTTP_ACCESS_TYPE_NAMED_PROXY 3
#define GlobalAlloc(f,n) malloc(n)
#define _strnicmp strncasecmp
typedef struct {DWORD dwAccessType; WCHAR *lpszProxy,*lpszProxyBypass;} WINHTTP_PROXY_INFO;
static WCHAR *strdupAW(const char *p){
    size_t size=strlen(p)+1;
    WCHAR *w=calloc(size,sizeof(*w));
    if (w) mbstowcs(w,p,size);
    return w;
}
""")
for name in ["static BOOL should_bypass_proxy(", "static const WCHAR *find_char(",
                 "static DWORD select_route(", "static BOOL parse_script_result("]:
    print(function(http,name))
print(r"""
static int routes(void) {
    LPCWSTR bypass=L"10.*;172.16.*;192.168.2.*;[::1];*.office.invalid lab;dev;test\tmyhost";
    LPCWSTR names[]={L"10.0.0.1",L"172.16.4.5",L"192.168.2.254",L"::1",L"lab",L"a.office.invalid",L"test",L"myhost",
                     L"10.evil.invalid",L"10.256.1.1",L"10.1.2.3.example",L"192.168.20.1",L"172.160.1.1"};
    int errors=0;
    for(int i=0;i<ARRAY_SIZE(names);i++) {
        errors+=!!should_bypass_proxy(bypass,names[i])!=(i<8);
        errors+=!!HTTP_ShouldBypassProxy(bypass,names[i])!=(i<8);
    }
    printf("两套例外匹配，错误 %d\n",errors);
    if(errors) return 10;
    const WCHAR *s=L"http=one:8080;https=[::1]:9443;socks=three:1080";
    struct connect c={L"site.invalid",NULL,443};
    if(select_route(&c,1,s,NULL)||!c.proxied||wcscmp(c.servername,L"::1")||c.serverport!=9443) return 2;
    if(select_route(&c,0,s,NULL)||!c.proxied||wcscmp(c.servername,L"one")||c.serverport!=8080) return 3;
    if(select_route(&c,1,s,L"local;*.invalid;<local>")||c.proxied||c.serverport!=443) return 4;
    if(select_route(&c,1,L"http=one:8080",NULL)||c.proxied) return 5;
    if(!select_route(&c,0,L"http=a:b@bad:8080",NULL)) return 6;
    free(c.servername);
    WINHTTP_PROXY_INFO result;
    if(!parse_script_result("DIRECT",&result)||result.lpszProxy) return 7;
    if(!parse_script_result("PROXY one:80; DIRECT",&result)||wcscmp(result.lpszProxy,L"one:80")) return 8;
    free(result.lpszProxy);
    if(parse_script_result("PROXY a:b@bad:80",&result)||parse_script_result("garbage",&result)) return 9;
    puts("WinHTTP 请求选路、IPv6、PAC 返回值和凭证过滤通过");
    return 0;
}
""")

print("int main(void) { int rc=basic(); return rc ? rc : routes()+changed(); }")
