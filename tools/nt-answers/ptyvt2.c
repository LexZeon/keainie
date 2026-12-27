/* SPDX-License-Identifier: MIT
 * 文档「Console Virtual Terminal Sequences」「MOUSE_EVENT_RECORD」「SetConsoleMode」。
 * 格子里能读出什么、何时向终端要鼠标分开问。鼠标和粘贴的输入照 XTerm Control Sequences。
 * x86_64-w64-mingw32-gcc -O2 -static -municode ptyvt2.c -o ptyvt2.exe */
#include "ptydrive.h"
#define E "\x1b"
static FILE *f;
static HANDLE out,in;
static void put(const char *s) { DWORD n; WriteFile(out,s,(DWORD)strlen(s),&n,NULL); }

static void grid(const char *name)
{
    CONSOLE_SCREEN_BUFFER_INFO b={0};
    CHAR_INFO cells[14]={0};
    SMALL_RECT r={0,0,13,0};
    GetConsoleScreenBufferInfo(out,&b);
    BOOL ok=ReadConsoleOutputW(out,cells,(COORD){14,1},(COORD){0,0},&r);
    fprintf(f,"%s\t%d 光标%d,%d 色%x",name,ok,b.dwCursorPosition.X,b.dwCursorPosition.Y,b.wAttributes);
    for(unsigned i=0;i<ARRAYSIZE(cells);i++)
        fprintf(f," %04x/%04x",cells[i].Char.UnicodeChar,cells[i].Attributes);
    fputc('\n',f);
}

static void events(const char *name)
{
    INPUT_RECORD records[64]={0};
    DWORD n=0;
    /* 一批末尾附一个 z，鼠标报告全被忽略也不会让下一题提前。 */
    if(WaitForSingleObject(in,2500)==WAIT_OBJECT_0) {
        Sleep(120);
        if(PeekConsoleInputW(in,records,64,&n) && n) ReadConsoleInputW(in,records,n,&n);
    }
    fprintf(f,"%s\t%lu",name,n);
    for(DWORD i=0;i<n;i++) {
        MOUSE_EVENT_RECORD m=records[i].Event.MouseEvent;
        KEY_EVENT_RECORD k=records[i].Event.KeyEvent;
        if(records[i].EventType==MOUSE_EVENT)
            fprintf(f," 鼠%d,%d/%lx/%lx/%lx",m.dwMousePosition.X,m.dwMousePosition.Y,
                m.dwButtonState,m.dwControlKeyState,m.dwEventFlags);
        else if(records[i].EventType==KEY_EVENT)
            fprintf(f," %d/%x/%x/%lx",k.bKeyDown,k.wVirtualKeyCode,k.uChar.UnicodeChar,k.dwControlKeyState);
        else fprintf(f," 事件%x",records[i].EventType);
    }
    fputc('\n',f);
}
static int inside(WCHAR *path)
{
    f=_wfopen(path,L"wb");
    if(!f) return 6;
    setbuf(f,NULL);
    out=GetStdHandle(STD_OUTPUT_HANDLE);
    in=GetStdHandle(STD_INPUT_HANDLE);
    SetConsoleOutputCP(65001);
    put(E "[2J" E "[H" E "[38;2;12;34;56mA" E "[48;5;201mB" E "[39mC" E "[49mD");
    put(E "[8mH" E "[28mV" E "[7;4mU" E "[27mL" E "[24mN" E "[0m");
    put("\xf0\x9f\x98\x80" "e\xcc\x81Z");
    grid("切前");
    Sleep(150);
    HANDLE other=CreateConsoleScreenBuffer(GENERIC_READ|GENERIC_WRITE,3,NULL,CONSOLE_TEXTMODE_BUFFER,NULL);
    BOOL away=SetConsoleActiveScreenBuffer(other);
    DWORD n;
    WriteConsoleW(other,L"OTHER",5,&n,NULL);
    Sleep(150);
    BOOL back=SetConsoleActiveScreenBuffer(out);
    CloseHandle(other);
    fprintf(f,"切屏\t%d %d\n",away,back);
    grid("切回");
    Sleep(150);
    put(E "[H" E "[2K" E "[38;5;123;48;2;11;22;33mQ" E "[0m");
    put("\xf0\x9f\x91\xa9\xe2\x80\x8d\xf0\x9f\x92\xbb" "a\xcc\x81\xcc\x88Z");
    grid("连字");
    /* 等印完分界文字再设模式，免得输出线程把两件事合在一起。 */
    put("M0"); Sleep(100);
    SetConsoleMode(in,ENABLE_MOUSE_INPUT|ENABLE_EXTENDED_FLAGS);
    SetConsoleMode(in,ENABLE_MOUSE_INPUT|ENABLE_EXTENDED_FLAGS);
    FlushConsoleInputBuffer(in);
    put(E "[?1000h"); events("普通按放");
    put(E "[?1000l" E "[?1002h" E "[?1006h"); events("按着移动");
    put(E "[?1002l" E "[?1003h"); events("空移滚轮");
    put("M1"); Sleep(100);
    SetConsoleMode(in,ENABLE_EXTENDED_FLAGS);
    events("关鼠标输入");
    put(E "[?1003l" E "[?1006l" E "[?2004h"); events("括号粘贴");
    put("M2"); Sleep(100);
    SetConsoleMode(in,ENABLE_EXTENDED_FLAGS|ENABLE_MOUSE_INPUT|ENABLE_VIRTUAL_TERMINAL_INPUT);
    events("原样粘贴");
    put(E "[?1000;1006h"); events("原样鼠标");
    put(E "[?1000;1006l" E "[?2004l");
    fclose(f);
    return 0;
}

int wmain(int argc,WCHAR **argv)
{
    if(argc==2) return inside(argv[1]);
    WCHAR tmp[MAX_PATH],file[MAX_PATH],pipefile[MAX_PATH],exe[MAX_PATH],cmd[3*MAX_PATH];
    if(!GetTempPathW(MAX_PATH,tmp) || !GetTempFileNameW(tmp,L"vt",0,file) ||
       !GetTempFileNameW(tmp,L"out",0,pipefile)) return 7;
    GetModuleFileNameW(NULL,exe,MAX_PATH);
    swprintf(cmd,ARRAYSIZE(cmd),L"\"%ls\" \"%ls\"",exe,file);
    WCHAR *keys[]={L"",L"",L"1b5b4d2025241b5b4d2325247a",
        L"1b5b3c303b353b344d1b5b3c33323b363b344d1b5b3c303b363b346d7a",
        L"1b5b3c33353b373b384d1b5b3c36343b373b384d1b5b3c36353b373b384d7a",
        L"1b5b3c323b31303b31314d1b5b3c323b31303b31316d7a",
        L"1b5b3230307e611b5b41621b5b3230317e7a",L"1b5b3230307e611b5b41621b5b3230317e7a",
        L"1b5b3c303b353b344d1b5b3c303b353b346d7a"};
    HANDLE saved=GetStdHandle(STD_OUTPUT_HANDLE);
    HANDLE capture=CreateFileW(pipefile,GENERIC_WRITE,0,NULL,CREATE_ALWAYS,FILE_ATTRIBUTE_NORMAL,NULL);
    if(capture==INVALID_HANDLE_VALUE || !SetStdHandle(STD_OUTPUT_HANDLE,capture)) return 8;
    int status=drive(cmd,ARRAYSIZE(keys),keys,TRUE);
    SetStdHandle(STD_OUTPUT_HANDLE,saved);
    CloseHandle(capture);
    FILE *r=_wfopen(file,L"rb");
    if(r) { char line[4096]; while(fgets(line,sizeof line,r)) fputs(line,stdout); fclose(r); }
    /* 只数每段里开、关各有几次，不印标题、路径和画面。 */
    r=_wfopen(pipefile,L"rb");
    if(r) {
        static char buf[65536];
        size_t n=fread(buf,1,sizeof buf-1,r);
        fclose(r);
        const char *names[]={"开鼠标","关鼠标","原样开鼠标"};
        char *mark[4]={strstr(buf,"M0"),strstr(buf,"M1"),strstr(buf,"M2"),buf+n};
        for(int i=0;i<3;i++) {
            int on=0,off=0;
            if(!mark[i] || !mark[i+1] || mark[i]>=mark[i+1]) {
                printf("%s\t没有分界\n",names[i]);
                continue;
            }
            const char *p=mark[i], *prefix=E "[?1003;1006";
            while((p=strstr(p,prefix)) && p<mark[i+1]) {
                p+=strlen(prefix);
                on+=*p=='h';
                off+=*p=='l';
            }
            printf("%s\t开%d 关%d\n",names[i],on,off);
        }
    }
    DeleteFileW(file); DeleteFileW(pipefile);
    printf("子进程\t%d\nEND\n",status);
    return status;
}
