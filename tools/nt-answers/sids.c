// SPDX-License-Identifier: MIT
// 库：-ladvapi32。账号的两个字母各是谁，没加域的机器上域里的那些答什么；ZZ 是没有的。名字据文档「SID Strings」。
#include <windows.h>
#include <sddl.h>
#include <stdio.h>
int main(void)
{
    static const char *names[]={"DA","DU","DG","DC","DD","EA","CA","PA","SA","RO","RS","LA","LG","AP","CN","KA","EK","CY","ER","RM","MU","LU","IS","HA","AA","OW","UD","SS","AS","RA","ES","MS","AC","ED","NO","PU","PO","SO","AO","BO","RE","RU","RD","HI","SI","ME","LW","MP","WR","CD","IU","NU","SU","SY","LS","NS","RC","WD","AN","AU","BA","BG","BU","CO","CG","PS","ZZ"};
    for (int i=0;i<(int)(sizeof(names)/sizeof(*names));i++) {
        PSID sid=NULL; char *text=NULL; const char *last="";
        SetLastError(0);
        BOOL ok=ConvertStringSidToSidA(names[i],&sid);
        DWORD e=ok?0:GetLastError(), n=0;
        if (ok) { ConvertSidToStringSidA(sid,&text); n=*GetSidSubAuthorityCount(sid); last=text;
            /* 本机、域自己的那一截不印 */
            if (n==5) last=strrchr(text,'-'); }
        char sd[64]; PSECURITY_DESCRIPTOR d=NULL;
        sprintf(sd,"D:(A;;GA;;;%s)",names[i]);
        SetLastError(0);
        BOOL good=ConvertStringSecurityDescriptorToSecurityDescriptorA(sd,1,&d,NULL);
        printf("sid %s %lu %lu %s sd %lu\n",names[i],e,n,last,good?0:GetLastError());
        if (d) LocalFree(d);
        if (text) LocalFree(text);
        if (sid) LocalFree(sid);
    }
    return 0;
}
