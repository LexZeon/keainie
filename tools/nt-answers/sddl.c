// SPDX-License-Identifier: MIT
// 库：-ladvapi32。安全描述符和文字互换：没有访问控制（空表）、表头的标志、权限的各种写法、对象条目、常用账号的两个字母、写错的。
// 依据（文档名）：「Security Descriptor String Format」「ACE Strings」「SID Strings」「SECURITY_DESCRIPTOR_CONTROL」。
// 只问写死的文字，不读这台机器的账号。
#include <windows.h>
#include <sddl.h>
#include <stdio.h>
#include <string.h>

int main(void)
{
    static const char *const texts[] = {
        "", "D:", "S:", "D:NO_ACCESS_CONTROL", "D:PNO_ACCESS_CONTROL", "S:NO_ACCESS_CONTROL", "D:no_access_control",
        "D:P", "D:PAI", "D:PARAI", "D:AR", "D:AI", "S:P", "S:PAI", "S:PARAI", "S:AI(ML;;NW;;;LW)", "S:(ML;;NWNRNX;;;ME)",
        "O:SYG:SYD:(A;;GA;;;SY)", "O:BAG:BAD:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)",
        "D:P(A;;GRGW;;;WD)(A;;GXGA;;;AN)", "D:(A;;KA;;;BA)(A;;KR;;;BU)(A;;KW;;;IU)(A;;KX;;;SU)", "D:(A;;FR;;;NS)(A;;FW;;;LS)(A;;FX;;;AU)",
        "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWLOCRRC;;;IU)S:(AU;FA;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;WD)",
        "S:(AU;SAFA;FA;;;WD)", "S:(AU;SA;WD;;;WD)(AU;FA;WO;;;WD)",
        "D:(D;;GA;;;NU)(A;;GA;;;CO)(A;;GA;;;CG)", "D:(A;OICIIOID;GA;;;S-1-5-32-544)", "D:(A;NP;GA;;;OW)", "D:(A;;GA;;;AC)", "D:(A;;GA;;;S-1-15-2-1)(A;;GA;;;S-1-15-2-2)",
        "D:(A;;0xf;;;WD)", "D:(A;;0XF;;;WD)", "D:(A;;15;;;WD)", "D:(A;;017;;;WD)", "D:(A;;0x001F0003;;;WD)",
        "D:(OA;;CR;ab721a53-1e2f-11d0-9819-00aa0040529b;;WD)", "D:(OA;CI;RPWP;bf9679c0-0de6-11d0-a285-00aa003049e2;bf967aba-0de6-11d0-a285-00aa003049e2;BA)",
        "D:(OA;;CR;;bf967aba-0de6-11d0-a285-00aa003049e2;BA)", "D:(OD;;CR;;;WD)", "S:(OU;SA;CR;ab721a53-1e2f-11d0-9819-00aa0040529b;;WD)",
        "D: (A;;GA;;;WD)", "D:(A;;GA;;;WD) (A;;GA;;;SY)", "D:( A ; ; GA ; ; ; WD )", " D:(A;;GA;;;WD)", "D:(A;;GA;;;WD)O:SY", "O:S-1-5-18", "O:SY G:SY",
        "D:(A;;GA;;;WD", "D:(A;;GA;;WD)", "D:(Z;;GA;;;WD)", "D:(A;;ZZ;;;WD)", "D:(A;ZZ;GA;;;WD)", "D:(A;;GA;;;ZZ)", "D:(A;;GA;;;)", "D:(A;;;;;WD)", "D", "X:SY", "O:ZZ", "O:", "O:S-1", "D:Z(A;;GA;;;WD)",
        "D:(A;;GA;;;WD)D:(A;;GA;;;SY)", "O:SYO:BA",
        "D:(A;;GA;;;BG)(A;;GA;;;PU)(A;;GA;;;RD)(A;;GA;;;MU)(A;;GA;;;LU)(A;;GA;;;NO)(A;;GA;;;BO)(A;;GA;;;PO)(A;;GA;;;RE)(A;;GA;;;ER)(A;;GA;;;RU)(A;;GA;;;PS)(A;;GA;;;RC)(A;;GA;;;WR)",
        "S:(ML;;NW;;;SI)(ML;;NW;;;HI)(ML;;NW;;;MP)(ML;;NW;;;ME)(ML;;NW;;;LW)", "S:(ML;OICI;NR;;;S-1-16-0)",
        "D:(XA;;FX;;;WD;(@User.x == 1))", "S:(RA;;;;;WD;(\"Project\",TS,0,\"Windows\",\"SQL\"))",
        "d:pai(a;oici;ga;;;wd)", "o:syg:sy", "D:P AI(A;;GA;;;WD)", "D:(A;OICI ;GA;;;WD)", "D:( A;;GA;;;WD)", "D:(A ;;GA;;;WD)", "D:(A;;GA ;;;WD)", "D:(A;;GA;;; WD)", "D:(A;;GA;;;WD )",
        "D:(A;;GRZZ;;;WD)", "D:(A;;GA;xyz;;WD)", "D:(OA;;CR;xyz;;WD)", "D:(OA;;CR;;;WD)", "D:(ML;;NW;;;LW)", "S:(A;;GA;;;WD)", "S:(AL;;GA;;;WD)", "D:(AU;SA;GA;;;WD)", "S:PS:P", "D:(A;;0xfffffffff;;;WD)",
        "D:(A;;GA;;;WD)x", "D:(A;;GA;;;WDX)", "O:SYx", "O:SY ", "D:(A;;SDRCWDWO;;;WD)", "D:(A;;0x120089;;;WD)", "D:(A;;0x100000;;;WD)", "D:(A;;NW;;;WD)", "S:(ML;;GA;;;LW)", "S:(ML;;0x1;;;LW)", "D:(A;;GA;;;S-1-5)", "D:(A;;GA;;;S-1-0x10-4096)",
    };
    for (unsigned i = 0; i < sizeof texts / sizeof *texts; ++i)
    {
        PSECURITY_DESCRIPTOR d = NULL;
        ULONG size = 0, chars = 0;
        char *back = NULL;
        printf("Sddl/%u ", i);
        SetLastError(0);
        if (!ConvertStringSecurityDescriptorToSecurityDescriptorA(texts[i], 1, &d, &size)) { printf("e=%lu\n", GetLastError()); continue; }
        SECURITY_DESCRIPTOR_RELATIVE *r = d;
        ACL *lists[2] = {r->Dacl ? (ACL *)((BYTE *)d + r->Dacl) : NULL, r->Sacl ? (ACL *)((BYTE *)d + r->Sacl) : NULL};
        printf("control=%x", r->Control);
        for (int k = 0; k < 2; ++k)
        {
            printf(" %c=", "ds"[k]);
            if (!lists[k]) { printf("-"); continue; }
            printf("%x,%x", lists[k]->AclRevision, lists[k]->AclSize);
            ACE_HEADER *ace = (ACE_HEADER *)(lists[k] + 1);
            for (int n = 0; n < lists[k]->AceCount; ++n, ace = (ACE_HEADER *)((BYTE *)ace + ace->AceSize)) printf(",%x:%x:%x:%lx", ace->AceType, ace->AceFlags, ace->AceSize, *(DWORD *)(ace + 1));
        }
        printf(" size=%lu", size);
        if (ConvertSecurityDescriptorToStringSecurityDescriptorA(d, 1, 0x1f, &back, &chars)) printf(" back=%lu %s\n", chars, back); else printf(" back e=%lu\n", GetLastError());
        LocalFree(back);
        LocalFree(d);
    }
    // 写死的（不跟着这台机器、这个域变的）账号的两个字母各是谁
    static const char *const names[] = {"AA", "AC", "AN", "AO", "AP", "AS", "AU", "BA", "BG", "BO", "BU", "CD", "CG", "CN", "CO", "CY", "DD", "ED", "ER", "ES", "HA", "HI", "HO", "IS", "IU",
        "LS", "LU", "LW", "ME", "MP", "MS", "MU", "NO", "NS", "NU", "OW", "PO", "PS", "PU", "RA", "RC", "RD", "RE", "RM", "RS", "RU", "SI", "SO", "SS", "SU", "SY", "UD", "WD", "WR", "wd"};
    for (unsigned i = 0; i < sizeof names / sizeof *names; ++i)
    {
        PSID sid = NULL;
        char *text = NULL;
        SetLastError(0);
        if (!ConvertStringSidToSidA(names[i], &sid)) { printf("Sddl/sid_%s e=%lu\n", names[i], GetLastError()); continue; }
        ConvertSidToStringSidA(sid, &text);
        printf("Sddl/sid_%s %s\n", names[i], text && !strncmp(text, "S-1-5-21-", 9) ? "local" : text ? text : "-");
        LocalFree(text);
        LocalFree(sid);
    }
    // 空表、空空的表分开印：一个谁都行，一个谁都不行
    SECURITY_DESCRIPTOR sd;
    ACL none;
    for (int i = 0; i < 6; ++i)
    {
        char *back = NULL;
        InitializeSecurityDescriptor(&sd, 1);
        InitializeAcl(&none, sizeof none, ACL_REVISION);
        if (i < 3) SetSecurityDescriptorDacl(&sd, i != 0, i == 2 ? &none : NULL, FALSE);
        else SetSecurityDescriptorSacl(&sd, i != 3, i == 5 ? &none : NULL, FALSE);
        BOOL ok = ConvertSecurityDescriptorToStringSecurityDescriptorA(&sd, 1, 0x1f, &back, NULL);
        printf("Sddl/table_%d %d %s\n", i, ok, back ? back : "-");
        LocalFree(back);
    }
    return 0;
}
