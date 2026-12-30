/* SPDX-License-Identifier: MIT
 * RFC 1035、2782、3596 和 DNS_RECORDW。手写 DNS 应答，只在内存里走 DnsQuery_W 用的
 * DnsExtractRecordsFromMessage_UTF8 和 DnsRecordSetCopyEx，不依赖解析器或网络。链接 dnsapi。 */
#define _WIN32_WINNT 0x0a00
#define UNICODE
#include <winsock2.h>
#include <windows.h>
#include <windns.h>
#include <stdio.h>
#include <string.h>

static int check(DNS_RECORDW *p)
{
    switch (p->wType) {
    case DNS_TYPE_A: return !memcmp(&p->Data.A, "\177\0\0\1", 4);
    case DNS_TYPE_AAAA: return !memcmp(&p->Data.AAAA, "\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\1", 16);
    case DNS_TYPE_CNAME:
    case DNS_TYPE_PTR:
    case DNS_TYPE_NS: return !wcscmp(p->Data.PTR.pNameHost, L"a.test");
    case DNS_TYPE_MX: return p->Data.MX.wPreference == 10 && !wcscmp(p->Data.MX.pNameExchange, L"a.test");
    case DNS_TYPE_TEXT:
        return p->Data.TXT.dwStringCount == 2 && !wcscmp(p->Data.TXT.pStringArray[0], L"ab") &&
               !wcscmp(p->Data.TXT.pStringArray[1], L"cd");
    case DNS_TYPE_SRV:
        return p->Data.SRV.wPriority == 1 && p->Data.SRV.wWeight == 2 && p->Data.SRV.wPort == 443 &&
               !wcscmp(p->Data.SRV.pNameTarget, L"a.test");
    case DNS_TYPE_SOA:
        return !wcscmp(p->Data.SOA.pNamePrimaryServer, L"a.test") &&
               !wcscmp(p->Data.SOA.pNameAdministrator, L"a.test") &&
               p->Data.SOA.dwSerialNo == 7 && p->Data.SOA.dwDefaultTtl == 11;
    default: return 0;
    }
}

int main(void)
{
    static const struct { BYTE type, len, data[24]; } answers[] = {
        {1,4,{127,0,0,1}}, {28,16,{[15]=1}}, {5,2,{192,12}}, {12,2,{192,12}}, {2,2,{192,12}},
        {15,4,{0,10,192,12}}, {16,6,{2,'a','b',2,'c','d'}},
        {33,14,{0,1,0,2,1,187,1,'a',4,'t','e','s','t',0}},
        {6,24,{192,12,192,12,0,0,0,7,0,0,0,8,0,0,0,9,0,0,0,10,0,0,0,11}}
    };
    int bad = 0;
    for (size_t i=0; i<sizeof(answers)/sizeof(*answers); i++) {
        BYTE msg[64] = {0,1,129,128,1,0,1,0,0,0,0,0,1,'a',4,'t','e','s','t',0,0,0,0,1,
                        192,12,0,0,0,1,0,0,0,60,0,0};
        DNS_RECORDA *u = NULL;
        DNS_RECORDW *w = NULL;
        msg[21] = msg[27] = answers[i].type;
        msg[35] = answers[i].len;
        memcpy(msg + 36, answers[i].data, msg[35]);
        /* DNS_MESSAGE_BUFFER 的计数已经转成本机字节序。 */
        LONG e = DnsExtractRecordsFromMessage_UTF8((DNS_MESSAGE_BUFFER *)msg, 36 + msg[35], &u);
        if (!e) w = DnsRecordSetCopyEx((DNS_RECORD *)u, DnsCharSetUtf8, DnsCharSetUnicode);
        int ok = w && !w->pNext && w->wType == msg[21] && !wcscmp(w->pName, L"a.test") &&
                 w->Flags.S.CharSet == DnsCharSetUnicode && w->dwTtl == 60 && check(w);
        printf("Record/%u\te=%ld ok=%d\n", msg[21], e, ok);
        bad += !ok;
        if (u) DnsRecordListFree((DNS_RECORD *)u, DnsFreeRecordList);
        if (w) DnsRecordListFree(w, DnsFreeRecordList);
    }
    return !!bad;
}
