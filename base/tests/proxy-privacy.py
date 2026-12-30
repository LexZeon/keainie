# SPDX-License-Identifier: LGPL-2.1-or-later
"""ADR 0347。取真实的连接池和请求拼装代码。连接、字符串转换和请求头全用替身。"""
from pathlib import Path
import re
import sys

root = Path(sys.argv[1])
inet = (root / "wininet/http.c").read_text()
http = (root / "winhttp/request.c").read_text()


def function(source, name):
    start = source.index(name)
    return source[start:source.index("\n}", start) + 2]


print(r"""
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
typedef int BOOL;
typedef unsigned int DWORD, UINT;
typedef wchar_t WCHAR, *LPWSTR;
typedef const WCHAR *LPCWSTR;
#define TRUE 1
#define FALSE 0
#define ERROR_SUCCESS 0
#define TRACE(...)
#define ERR(...)
#define EnterCriticalSection(...)
#define LeaveCriticalSection(...)
#define INTERNET_SendCallback(...)
#define reset_data_stream(...)
#define HTTP_ResolveName(...) 0
#define NETCON_is_alive(...) 1
#define drain_content(...) 0
#define is_valid_netconn(c) ((c)!=NULL)
#define server_addref(s) ((void)(s))
#define free_netconn(c) ((void)(c))
#define list_empty(p) (!*(p))
#define list_head(p) (*(p))
#define LIST_ENTRY(p,t,f) (p)
#define list_remove(p) (**(p)=NULL)
#define wcsicmp wcscasecmp
#define WINHTTP_FLAG_SECURE 1
#define INTERNET_FLAG_SECURE 1
#define HDR_ISREQUEST 1
typedef struct {void *conn_pool;} server_t;
typedef struct {server_t *proxy,*server; void **pool_entry; int secure;} netconn_t;
typedef struct {int wFlags; LPCWSTR lpszField,lpszValue;} field;
typedef struct {
    server_t *server,*proxy;
    netconn_t *netconn;
    struct {DWORD dwFlags;} hdr;
    UINT nCustHeaders;
    field *custHeaders;
} http_request_t;
static netconn_t fresh;
#define create_netconn(s,a,b,c,out) (*(out)=&fresh,0)
""")
print(function(inet, "static DWORD open_http_connection("))
print(r"""
#define ERROR_INTERNET_CANNOT_CONNECT 1
#define ERROR_INTERNET_SECURITY_CHANNEL_ERROR 2
#define have_compat_cred_handle TRUE
#define closesocket(s) ((void)0)
#define server_release(s) ((void)0)
#define netcon_secure_connect_setup(c,compat) ((compat)?0:2)
static int direct;
#define create_netconn_socket(s,c,t) (++direct,0)
""")
print(function((root/"wininet/netconnection.c").read_text(),"DWORD NETCON_secure_connect("))
# 调试输出不得带认证数据或完整请求。
logs = re.findall(r"TRACE\s*\([^;]+;", inet + http + (root/"wininet/internet.c").read_text())
sensitive = re.compile(
    r"debugstr_\w+\((?:request_header|ascii_req|wire_req|authorization|auth_data|"
    r"lpszHeaders?|headers|lpszStart|value|username|pTokenPair|[^;]*?lpszValue)\b"
)
bad = sum(bool(sensitive.search(log)) for log in logs)
print(f"static int trace_leaks={bad};")
print(r"""
static int pool(void) {
    server_t site={0}, a={0}, b={0};
    server_t *routes[]={NULL,&a,&b};
    int errors=0;
    for(int i=0;i<3;i++) for(int j=0;j<3;j++) {
        /* NETCON_secure_connect 把隧道登记在目标站下。 */
        netconn_t old={routes[i],&site,&site.conn_pool,1};
        http_request_t req={&site,routes[j],NULL,{INTERNET_FLAG_SECURE}};
        BOOL reused=FALSE;
        site.conn_pool=&old;
        if(open_http_connection(&req,&reused) || reused!=(i==j)) ++errors;
    }
    printf("连接池 9 种组合，错误 %d\n",errors);
    netconn_t tunnel={&a,&a,NULL,0};
    NETCON_secure_connect(&tunnel,&site);
    printf("隧道失败后直连 %d，敏感日志点 %d\n",direct,trace_leaks);
    return errors+direct+trace_leaks;
}
static WCHAR *HTTP_build_req(LPCWSTR *parts, int ignored) {
    WCHAR *s=calloc(512,sizeof(*s));
    for(;*parts;parts++) wcscat(s,*parts);
    return s;
}
struct header {int is_request; LPCWSTR field,value;};
struct connect {BOOL proxied;};
struct request {
    struct connect *connect;
    struct {DWORD flags;} hdr;
    LPCWSTR verb,version;
    UINT num_headers;
    struct header *headers;
};
static char *build_wire_path(struct request *r,DWORD *len) {*len=1; return strdup("/");}
static int str_to_wire(LPCWSTR s,int n,char *dest,int flags) {
    if(dest) wcstombs(dest,s,wcslen(s));
    return wcslen(s);
}
""")
print(function(inet, "static WCHAR* build_request_header("))
if "static BOOL wire_header(" in http:
    print(function(http, "static BOOL wire_header("))
print(function(http, "static char *build_wire_request("))
print(r"""
static int headers(void) {
    field f[]={{1,L"Cookie",L"site"},{1,L"Proxy-Authorization",L"private"},{1,L"Host",L"test"}};
    server_t proxy={0};
    http_request_t req={NULL,&proxy,NULL,{1},3,f};
    WCHAR *tunnel=build_request_header(&req,L"CONNECT",L"test:443",L"HTTP/1.1",1);
    int errors=!!wcsstr(tunnel,L"Cookie") || !wcsstr(tunnel,L"private") || !wcsstr(tunnel,L"Host");
    free(tunnel);
    struct header h[]={{1,L"proxy-authorization",L"private"},{1,L"Host",L"test"}};
    struct connect c;
    for(int i=0;i<4;i++) {
        DWORD len;
        c.proxied=i&1;
        struct request r={&c,{i>>1},L"GET",L"HTTP/1.1",2,h};
        char *s=build_wire_request(&r,&len);
        errors+=!!strstr(s,"private")!=(i==1) || !strstr(s,"Host") || len!=strlen(s);
        free(s);
        req.proxy=c.proxied?&proxy:NULL;
        req.hdr.dwFlags=i>>1;
        WCHAR *t=build_request_header(&req,L"GET",L"/",L"HTTP/1.1",1);
        errors+=!!wcsstr(t,L"private")!=(i==1) || !wcsstr(t,L"Cookie");
        free(t);
    }
    printf("隧道和请求头，错误 %d\n",errors);
    return errors;
}
""")
if "--bench" not in sys.argv:
    print("int main(void) {int n=pool();return n+headers();}")
    sys.exit(0)

# ADR 0347。用四个普通头量直连，防止编译器按字面值提前算掉。
print(r'''
#include <time.h>
int main(void) {
    struct header h[]={{1,L"User-Agent",L"client"},{1,L"Host",L"test"},{1,L"Connection",L"keep-alive"},{1,L"Accept",L"*/*"}};
    struct connect c={0};
    struct request r={&c,{0},L"GET",L"HTTP/1.1",4,h};
    field f[]={{1,L"User-Agent",L"client"},{1,L"Host",L"test"},{1,L"Connection",L"keep-alive"},{1,L"Accept",L"*/*"}};
    http_request_t req={NULL,NULL,NULL,{0},4,f};
    DWORD len;
    __asm__ volatile("" : : "r"(h),"r"(f),"r"(&req),"r"(&r) : "memory");
    unsigned long long start=clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    for (int i=0;i<200000;i++) {
        char *s=build_wire_request(&r,&len);
        __asm__ volatile("" : : "r"(s) : "memory");
        free(s);
    }
    long long mid=clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    for (int i=0;i<200000;i++) {
        WCHAR *t=build_request_header(&req,L"GET",L"/",L"HTTP/1.1",1);
        __asm__ volatile("" : : "r"(t) : "memory");
        free(t);
    }
    long long end=clock_gettime_nsec_np(CLOCK_UPTIME_RAW);
    printf("%llu %llu\n",(mid-start)/200000,(end-mid)/200000);
}''')
