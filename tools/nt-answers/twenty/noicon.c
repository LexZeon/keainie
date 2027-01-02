/* SPDX-License-Identifier: MIT */
/* 文件类型没写图标、写了找不到的图标时，外壳给哪张 */
#define COBJMACROS
#include <windows.h>
#include <shlobj.h>
#include <shellapi.h>
#include <shlwapi.h>
#include <stdio.h>
#define N(a) (sizeof(a)/sizeof((a)[0]))
static void set(const char *key,const char *name,const char *value){ HKEY k; char p[200]; snprintf(p,sizeof p,"Software\\Classes\\%s",key); if(!RegCreateKeyExA(HKEY_CURRENT_USER,p,0,0,0,KEY_WRITE,0,&k,0)){ RegSetValueExA(k,name,0,REG_SZ,(const BYTE*)value,strlen(value)+1); RegCloseKey(k); } }
static int index_of(const char *path,DWORD attr,DWORD more){ SHFILEINFOA i; memset(&i,0,sizeof i); i.iIcon=-77; if(!SHGetFileInfoA(path,attr,&i,sizeof i,SHGFI_SYSICONINDEX|SHGFI_USEFILEATTRIBUTES|more)) return -1; return i.iIcon; }
static const char *who(int i,int generic,int text,int pad,int exe,int folder){ return i==-1?"none":i==generic?"generic":i==text?"text":i==pad?"notepad":i==exe?"program":i==folder?"folder":"other"; }
int main(int c,char **v)
{
    static const struct { const char *ext,*cls,*icon,*open; } t[]={{".keaa",0,0,0},{".keab","KeaB",0,0},{".keac","KeaC",0,"%SystemRoot%\\system32\\notepad.exe \"%1\""},{".kead","KeaD","%1",0},{".keae","KeaE","C:\\no\\such.dll,3",0},{".keaf","KeaF","%SystemRoot%\\system32\\shell32.dll,-9999",0},{".keag","KeaG","%SystemRoot%\\system32\\shell32.dll,9999",0},{".keah","KeaH","%SystemRoot%\\system32\\shell32.dll,-4",0},{".keai","KeaI","",0},{".keaj","KeaJ","shell32.dll,3",0},{".keak","KeaK","%SystemRoot%\\system32\\notepad.exe",0},{".keal","KeaL","\"%SystemRoot%\\system32\\notepad.exe\",0",0},{".keam","KeaM","%SystemRoot%\\system32\\wmploc.dll,-732",0},{".kean","KeaN","%SystemRoot%\\system32\\kernel32.dll,0",0},{".keao","",0,"C:\\no\\such.exe \"%1\""}};
    int i,generic,text,pad,exe,folder; char note[MAX_PATH]; (void)c; (void)v; CoInitialize(0); GetSystemDirectoryA(note,sizeof note); strcat(note,"\\notepad.exe"); setvbuf(stdout,0,_IONBF,0);
    for(i=0;i<(int)N(t);i++){ char k[100]; if(t[i].cls){ set(t[i].ext,"",t[i].cls); set(t[i].cls,"","Kea test"); } if(t[i].icon){ snprintf(k,sizeof k,"%s\\DefaultIcon",t[i].cls); set(k,"",t[i].icon); } if(t[i].open){ snprintf(k,sizeof k,"%s\\shell\\open\\command",t[i].cls&&*t[i].cls?t[i].cls:"KeaO"); set(k,"",t[i].open); } }
    SHChangeNotify(SHCNE_ASSOCCHANGED,SHCNF_IDLIST,0,0);
    generic=index_of("x.nosuchkea",FILE_ATTRIBUTE_NORMAL,0); text=index_of("x.txt",FILE_ATTRIBUTE_NORMAL,0); exe=index_of("x.exe",FILE_ATTRIBUTE_NORMAL,0); folder=index_of("x",FILE_ATTRIBUTE_DIRECTORY,0); { SHFILEINFOA s; memset(&s,0,sizeof s); SHGetFileInfoA(note,0,&s,sizeof s,SHGFI_SYSICONINDEX); pad=s.iIcon; }
    printf("five differ %d\n",generic!=text&&generic!=exe&&generic!=folder&&text!=exe);
    for(i=0;i<(int)N(t);i++)
    {
        SHFILEINFOA s; char p[40]; DWORD_PTR r; int j; char out[300]; DWORD n=sizeof out; HRESULT h; snprintf(p,sizeof p,"x%s",t[i].ext); j=index_of(p,FILE_ATTRIBUTE_NORMAL,0); printf("%s sys %s",t[i].ext,who(j,generic,text,pad,exe,folder)); j=index_of(p,FILE_ATTRIBUTE_NORMAL,SHGFI_SMALLICON); printf(" small %s",who(j,generic,text,pad,exe,folder));
        memset(&s,0,sizeof s); r=SHGetFileInfoA(p,FILE_ATTRIBUTE_NORMAL,&s,sizeof s,SHGFI_ICON|SHGFI_USEFILEATTRIBUTES); printf(" icon %d %d",r!=0,s.hIcon!=0); memset(&s,0,sizeof s); r=SHGetFileInfoA(p,FILE_ATTRIBUTE_NORMAL,&s,sizeof s,SHGFI_ICONLOCATION|SHGFI_USEFILEATTRIBUTES); printf(" at %d [%s]",r!=0,s.szDisplayName); memset(&s,0,sizeof s); SHGetFileInfoA(p,FILE_ATTRIBUTE_NORMAL,&s,sizeof s,SHGFI_TYPENAME|SHGFI_USEFILEATTRIBUTES); printf(" type [%s]",s.szTypeName);
        memset(out,0,sizeof out); h=AssocQueryStringA(0,ASSOCSTR_DEFAULTICON,t[i].ext,0,out,&n); printf(" assoc %lx [%s]\n",h,h?"":out);
    }
    for(i=0;i<(int)N(t);i++){ char p[200]; snprintf(p,sizeof p,"Software\\Classes\\%s",t[i].ext); SHDeleteKeyA(HKEY_CURRENT_USER,p); if(t[i].cls&&*t[i].cls){ snprintf(p,sizeof p,"Software\\Classes\\%s",t[i].cls); SHDeleteKeyA(HKEY_CURRENT_USER,p); } }
    { static const char *e[]={".mp3",".mp4",".mkv",".wav",".avi",".flac",".wmv",".wpl",".mpg",".wma"}; int k[10],q; for(i=0;i<10;i++){ char p[20]; snprintf(p,sizeof p,"x%s",e[i]); k[i]=index_of(p,FILE_ATTRIBUTE_NORMAL,0); } for(i=0;i<10;i++){ for(q=0;k[q]!=k[i];q++){} printf("%s like %s, %s\n",e[i],e[q],who(k[i],generic,text,pad,exe,folder)); } }
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(),0); return 0;
}
