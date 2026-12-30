/* SPDX-License-Identifier: MIT
 * 微软 OPENFILENAME、IFileDialogEvents、SHBrowseForFolder。桌面手测，每次一种。
 * 不打开、不保存文件，只记长度、偏移和返回值。选测试文件，别用个人资料。 */
#define COBJMACROS
#include <windows.h>
#include <commdlg.h>
#include <cderr.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <stdio.h>
#include <string.h>

/* ADR 0350。可选的 --check 后依次给测试夹里的预期结果，不打印路径。
 * OPENFILENAME 的多选串用 | 表示内嵌的零，最后的终止零由参数自带。 */
static WCHAR **args;
static int next, total, mismatch;
static void check_path(const void *found, size_t bytes, BOOL ansi)
{
    if (!args) return;
    if (next>=total) { mismatch=1; return; }
    WCHAR *want=args[next++];
    int units=lstrlenW(want)+1;
    for (int i=0;i<units;i++) if (want[i]=='|') want[i]=0;
    if (ansi) {
        char text[65536];
        int n=WideCharToMultiByte(CP_ACP,0,want,units,text,sizeof text,NULL,NULL);
        if (!n || n>(int)bytes || memcmp(found,text,n)) mismatch=1;
    } else if (units*sizeof(WCHAR)>bytes || memcmp(found,want,units*sizeof(WCHAR))) mismatch=1;
}

static int attempts;
static HRESULT WINAPI query(IFileDialogEvents *self, REFIID iid, void **out)
{
    *out = NULL;
    if (!IsEqualIID(iid,&IID_IUnknown) && !IsEqualIID(iid,&IID_IFileDialogEvents)) return E_NOINTERFACE;
    *out = self;
    IFileDialogEvents_AddRef(self);
    return S_OK;
}
static ULONG WINAPI retain(IFileDialogEvents *self) { return 2; }
static ULONG WINAPI release(IFileDialogEvents *self) { return 1; }
static void result(IFileDialog *dlg)
{
    IShellItem *item = NULL;
    WCHAR *path = NULL;
    HRESULT hr = IFileDialog_GetResult(dlg,&item);
    printf("result=%08lx ",(DWORD)hr);
    if (item) {
        hr = IShellItem_GetDisplayName(item,SIGDN_FILESYSPATH,&path);
        printf("name=%08lx len=%d ",(DWORD)hr,path ? lstrlenW(path) : -1);
        if (path) check_path(path,(lstrlenW(path)+1)*sizeof(WCHAR),FALSE);
        CoTaskMemFree(path);
        IShellItem_Release(item);
    }
}
static HRESULT WINAPI file_ok(IFileDialogEvents *self, IFileDialog *dlg)
{
    printf("OnFileOk=%d ",++attempts);
    result(dlg);
    puts("");
    return attempts==1 ? S_FALSE : S_OK;
}
static HRESULT WINAPI changing(IFileDialogEvents *self,IFileDialog *dlg,IShellItem *folder) { return S_OK; }
static HRESULT WINAPI change(IFileDialogEvents *self,IFileDialog *dlg) { return S_OK; }
static HRESULT WINAPI share(IFileDialogEvents *self,IFileDialog *dlg,IShellItem *item,FDE_SHAREVIOLATION_RESPONSE *r)
{ *r=FDESVR_DEFAULT; return S_OK; }
static HRESULT WINAPI overwrite(IFileDialogEvents *self,IFileDialog *dlg,IShellItem *item,FDE_OVERWRITE_RESPONSE *r)
{ *r=FDEOR_DEFAULT; puts("OnOverwrite"); return S_OK; }
static IFileDialogEventsVtbl table={query,retain,release,file_ok,changing,change,change,share,change,overwrite};
static IFileDialogEvents events={&table};

static void modern(BOOL save,BOOL folder)
{
    IFileDialog *dlg = NULL;
    DWORD cookie=0, flags=0;
    COMDLG_FILTERSPEC types[]={{L"TXT / CSV",L"*.txt;*.csv"},{L"*.*",L"*.*"}};
    HRESULT hr=CoCreateInstance(save ? &CLSID_FileSaveDialog : &CLSID_FileOpenDialog,NULL,
                                CLSCTX_INPROC_SERVER,&IID_IFileDialog,(void **)&dlg);
    if (FAILED(hr)) { printf("create=%08lx\n",(DWORD)hr); return; }
    IFileDialog_GetOptions(dlg,&flags);
    if (folder) IFileDialog_SetOptions(dlg,flags|FOS_PICKFOLDERS);
    else {
        IFileDialog_SetFileTypes(dlg,2,types);
        IFileDialog_SetDefaultExtension(dlg,L"txt");
        if (save) IFileDialog_SetFileName(dlg,L"sample");
    }
    hr=IFileDialog_Advise(dlg,&events,&cookie);
    printf("advise=%08lx\n",(DWORD)hr);
    hr=IFileDialog_Show(dlg,NULL);
    printf("show=%08lx ",(DWORD)hr);
    result(dlg);
    puts("");
    if (cookie) IFileDialog_Unadvise(dlg,cookie);
    IFileDialog_Release(dlg);
}

static void legacy(BOOL ansi,BOOL save,DWORD size,BOOL prompt)
{
    static WCHAR buf[65537];
    OPENFILENAMEW w={0};
    OPENFILENAMEA a={0};
    BOOL ok;
    DWORD error;
    memset(buf,0x55,sizeof buf);
    if (size) memset(buf,0,ansi ? 1:sizeof(WCHAR));
    w.lStructSize=sizeof w;
    w.lpstrFile=buf;
    w.nMaxFile=size;
    w.lpstrDefExt=L"txt";
    w.lpstrFilter=L"TXT / CSV\0*.txt;*.csv\0*.*\0*.*\0";
    w.nFilterIndex=1;
    w.Flags=OFN_EXPLORER|OFN_NOCHANGEDIR|(save ? (prompt ? OFN_OVERWRITEPROMPT:0) : OFN_ALLOWMULTISELECT|OFN_FILEMUSTEXIST);
    if (ansi) {
        a.lStructSize=sizeof a;
        a.lpstrFile=(char *)buf;
        a.nMaxFile=size;
        a.lpstrDefExt="txt";
        a.lpstrFilter="TXT / CSV\0*.txt;*.csv\0*.*\0*.*\0";
        a.nFilterIndex=1;
        a.Flags=w.Flags;
        ok=save ? GetSaveFileNameA(&a) : GetOpenFileNameA(&a);
    } else ok=save ? GetSaveFileNameW(&w) : GetOpenFileNameW(&w);
    error=CommDlgExtendedError();
    if (args) {
        size_t bytes=size*(ansi ? 1:sizeof(WCHAR));
        if (ok) check_path(buf,bytes,ansi);
        if (((BYTE *)buf)[bytes]!=0x55 || ((BYTE *)buf)[bytes+1]!=0x55) mismatch=1;
    }
    printf("ok=%d error=%lx index=%lu file=%u ext=%u",ok,error,ansi?a.nFilterIndex:w.nFilterIndex,
            ansi?a.nFileOffset:w.nFileOffset,ansi?a.nFileExtension:w.nFileExtension);
    if (!ok && error==FNERR_BUFFERTOOSMALL && size>=(ansi ? 2:1)) printf(" need=%u",buf[0]);
    if (ok) for (DWORD i=0; i<size; i++) {
        if (ansi ? !((char *)buf)[i] : !buf[i]) {
            printf(" zero=%lu",i);
            if (save || (i && (ansi ? !((char *)buf)[i-1] : !buf[i-1]))) break;
        }
    }
    puts("");
}

int main(int argc,char **argv)
{
    if (argc<2 || FAILED(OleInitialize(NULL))) return 2;
    setvbuf(stdout,NULL,_IONBF,0);
    for (int i=2;i<argc;i++) if (!strcmp(argv[i],"--check")) {
        args=CommandLineToArgvW(GetCommandLineW(),&total);
        if (!args || total!=argc) {
            LocalFree(args);
            OleUninitialize();
            return 2;
        }
        next=i+1;
        argc=i;
        break;
    }
    if (!strcmp(argv[1],"browse")) {
        BROWSEINFOW bi={0};
        LPITEMIDLIST pidl;
        bi.ulFlags=BIF_RETURNONLYFSDIRS|BIF_NEWDIALOGSTYLE;
        pidl=SHBrowseForFolderW(&bi);
        printf("pidl=%d\n",!!pidl);
        if (args && pidl) {
            WCHAR path[MAX_PATH];
            if (SHGetPathFromIDListW(pidl,path)) check_path(path,sizeof path,FALSE);
            else mismatch=1;
        }
        CoTaskMemFree(pidl);
    } else if (!strncmp(argv[1],"com",3)) modern(!strcmp(argv[1],"comsave"),!strcmp(argv[1],"comfolder"));
    else legacy(argv[1][0]=='a',strstr(argv[1],"save")!=NULL,argc>2 ? min(strtoul(argv[2],NULL,10),65536):65536,
                argc<4 || strcmp(argv[3],"silent"));
    OleUninitialize();
    if (args) {
        LocalFree(args);
        if (mismatch || next!=total) { puts("FAIL"); return 1; }
        puts("PASS");
    }
    return 0;
}
