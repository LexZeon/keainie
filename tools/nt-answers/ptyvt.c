/* SPDX-License-Identifier: MIT
 * 文档「Console Virtual Terminal Sequences」「KEY_EVENT_RECORD」「Console Screen Buffers」：伪控制台里
 * 一段段转义写进去，格子怎么变（前 4 行 8 列）、光标在哪、有没有事件；外面送的每个键收到哪几条记录。
 * x86_64-w64-mingw32-gcc -O2 -static -municode ptyvt.c -o ptyvt.exe */
#include "ptydrive.h"
#define E "\x1b"
static FILE *f;
static HANDLE out,in;
static void put(const char *s) { DWORD n; WriteFile(out,s,(DWORD)strlen(s),&n,NULL); }
static void grid(HANDLE o,const char *name)
{
    CONSOLE_SCREEN_BUFFER_INFO b={0};
    CHAR_INFO c[32]={0};
    SMALL_RECT r={0,0,7,3};
    GetConsoleScreenBufferInfo(o,&b);
    BOOL ok=ReadConsoleOutputW(o,c,(COORD){8,4},(COORD){0,0},&r);
    fprintf(f,"%s\t%d %dx%d 窗%d,%d,%d,%d 光标%d,%d 色%x ",name,ok,b.dwSize.X,b.dwSize.Y,b.srWindow.Left,b.srWindow.Top,
        b.srWindow.Right,b.srWindow.Bottom,b.dwCursorPosition.X,b.dwCursorPosition.Y,b.wAttributes);
    for(int y=0;y<4;y++) {
        fputc('|',f);
        for(int x=0;x<8;x++) {
            unsigned w=c[y*8+x].Char.UnicodeChar;
            if(w==' ') fputc('.',f); else if(w>32&&w<127) fputc((int)w,f); else fprintf(f,"<%x>",w);
        }
    }
    fputs("|",f);
    WORD last=0xffff;
    for(int i=0;i<32;i++) if(c[i].Attributes!=last) fprintf(f," %d:%x",i,last=c[i].Attributes);
    fputc('\n',f);
}
static void events(const char *name,DWORD wait)
{
    INPUT_RECORD rec[32]={0};
    DWORD n=0;
    fprintf(f,"%s\t",name);
    if(WaitForSingleObject(in,wait)==WAIT_OBJECT_0) {
        Sleep(120);
        ReadConsoleInputW(in,rec,32,&n);
    }
    fprintf(f,"%lu",n);
    for(DWORD i=0;i<n;i++) {
        KEY_EVENT_RECORD a=rec[i].Event.KeyEvent;
        if(rec[i].EventType==KEY_EVENT)
            fprintf(f," %d/%x/%x/%lx",a.bKeyDown,a.wVirtualKeyCode,a.uChar.UnicodeChar,a.dwControlKeyState);
        else if(rec[i].EventType==WINDOW_BUFFER_SIZE_EVENT)
            fprintf(f," 大小/%d/%d",rec[i].Event.WindowBufferSizeEvent.dwSize.X,rec[i].Event.WindowBufferSizeEvent.dwSize.Y);
        else fprintf(f," 事件%x",rec[i].EventType);
    }
    fputc('\n',f);
}
/* 每段都从同一页开始：四行 abcdefgh / 12345678 / ABCDEFGH / !#$%&()*，光标在第 2 行第 3 列 */
static const struct { const char *name,*seq; } T[]={
    {"光标形状",E "[2 qZ"},{"字符集B",E "(BZ"},{"画线",E "(0lqkZ" E "(BZ"},{"加强键",E "[>4;2mZ"},{"设备问",E "[>cZ"},
    {"软复位",E "[!pZ"},{"设备串",E "P+q544e" E "\\Z"},{"应用串",E "_Ga=q" E "\\Z"},{"键盘应用",E "=Z" E ">"},
    {"存取光标",E "7" E "[1;1H" E "8Z"},{"存取色",E "[31m" E "7" E "[0m" E "[1;1H" E "8Z" E "[0m"},
    {"上卷一行",E "[1;1H" E "MZ"},{"上移",E "MZ"},{"下移",E "DZ"},{"换行首",E "EZ"},
    {"插行",E "[2L"},{"删行",E "[1M"},{"插字",E "[2@"},{"删字",E "[2P"},{"上滚",E "[1S"},{"下滚",E "[1T"},{"抹字",E "[2X"},
    {"带色插行",E "[41m" E "[1L" E "[0m"},{"带色删字",E "[41m" E "[2P" E "[0m"},
    {"区里插行",E "[1;3r" E "[2;3H" E "[1L" E "[r"},{"区里换行",E "[1;3r" E "[3;1H\nZ" E "[r"},
    {"二五六色",E "[38;5;196mZ" E "[48;5;21mY" E "[0m"},{"真彩",E "[38;2;0;0;0mZ" E "[48;2;250;240;10mY" E "[0m"},
    {"冒号色",E "[4:3mZ" E "[0m"},{"反色粗体",E "[1;7mZ" E "[0m"},{"未知模式",E "[?12h" E "[?2026hZ" E "[?2026l"},
    {"行末不折",E "[?7l" E "[2;79HXYZ" E "[?7h"},{"行末折",E "[2;79HXYZ"},{"行末停",E "[2;79HXY"},{"制表",E "[1;1H\tZ"},
    {"回制表",E "[2;8H" E "[ZZ"},{"重复",E "[2;1HZ" E "[3b"},{"原点",E "[2;3r" E "[?6h" E "[1;1HZ" E "[?6l" E "[r"},
    {"表情",E "[2;1H\xf0\x9f\x98\x80Z"},{"组合",E "[2;1H" "e\xcc\x81Z"},{"响铃","\x07Z"},{"纵移","\x0bZ"},{"只换行","\nZ"},{"半截作废",E "[3" E "[1;1HZ"},{"改大小","\x1b[4;3HQ" E "[?3hZ"},
};
static int inside(WCHAR *path)
{
    f=_wfopen(path,L"wb");
    if(!f) return 6;
    setbuf(f,NULL);
    out=GetStdHandle(STD_OUTPUT_HANDLE); in=GetStdHandle(STD_INPUT_HANDLE);
    SetConsoleOutputCP(65001);
    SetConsoleMode(in,ENABLE_WINDOW_INPUT);
    FlushConsoleInputBuffer(in);
    for(unsigned i=0;i<ARRAYSIZE(T);i++) {
        put(E "[0m" E "[r" E "[2J" E "[1;1Habcdefgh" E "[2;1H12345678" E "[3;1HABCDEFGH" E "[4;1H!#$%&()*" E "[2;3H");
        put(T[i].seq);
        grid(out,T[i].name);
    }
    DWORD mode=0;
    GetConsoleMode(out,&mode);
    SetConsoleMode(out,mode|DISABLE_NEWLINE_AUTO_RETURN);
    put(E "[2J" E "[2;3HA\nB"); grid(out,"换行不回头");
    SetConsoleMode(out,mode&~ENABLE_VIRTUAL_TERMINAL_PROCESSING);
    SetConsoleCursorPosition(out,(COORD){0,0}); put("x" E "[31my"); grid(out,"不认转义");
    SetConsoleMode(out,mode);
    put(E "[0m" E "[2J" E "[H" "home");
    FlushConsoleInputBuffer(in);
    put(E "[32m" E "[?1049h"); grid(out,"备用进"); events("备用进事件",60);
    put("alt" E "[?1049l"); grid(out,"备用出"); events("备用出事件",60);
    put(E "[c"); events("问设备",200);
    put(E "[5n"); events("问状态",200);
    put(E "[>c"); events("问设备二",200);
    put(E "[?6n"); events("问位置二",200);
    put(E "[18t"); events("问大小",200);
    put(E "[0m");
    /* 改大小、改窗口：伪控制台里缓冲区和窗口分不分得开 */
    fprintf(f,"缓冲变大\t%d\n",SetConsoleScreenBufferSize(out,(COORD){100,40})); grid(out,"变大后"); events("变大事件",60);
    SMALL_RECT win={0,0,59,19};
    fprintf(f,"窗口变小\t%d\n",SetConsoleWindowInfo(out,TRUE,&win)); grid(out,"变小后"); events("变小事件",60);
    SMALL_RECT shift={1,1,60,20};
    fprintf(f,"窗口挪开\t%d\n",SetConsoleWindowInfo(out,TRUE,&shift)); grid(out,"挪开后"); events("挪开事件",60);
    win=(SMALL_RECT){0,0,79,24};
    SetConsoleScreenBufferSize(out,(COORD){80,25}); SetConsoleWindowInfo(out,TRUE,&win); grid(out,"还原后"); events("还原事件",60);
    HANDLE other=CreateConsoleScreenBuffer(GENERIC_READ|GENERIC_WRITE,3,NULL,CONSOLE_TEXTMODE_BUFFER,NULL);
    SetConsoleActiveScreenBuffer(other); grid(other,"换屏"); events("换屏事件",60);
    SetConsoleScreenBufferSize(other,(COORD){90,40}); grid(other,"换屏变大"); events("换屏变大事件",60);
    SetConsoleActiveScreenBuffer(out); CloseHandle(other); events("换回事件",60);
    fprintf(f,"能送键了\t1\n"); put("ready");
    static const char *K[]={"大写A","叹号","控A","制表","回车","换行","退格7f","退格08","é","中","表情","反制表","控右","换控右","换上","Alt大A","Alt控A","F5","F12","删除","粘贴起","焦点","Esc"};
    for(unsigned i=0;i<ARRAYSIZE(K);i++) events(K[i],i?3000:15000);
    /* 文档「SetConsoleMode」ENABLE_VIRTUAL_TERMINAL_INPUT：同样的键，程序要原样的字节 */
    SetConsoleMode(in,ENABLE_WINDOW_INPUT|ENABLE_VIRTUAL_TERMINAL_INPUT);
    static const char *V[]={"原样A","原样上","原样控右","原样F5","原样回车","原样退格","原样Alt","原样中","原样表情","原样Esc"};
    for(unsigned i=0;i<ARRAYSIZE(V);i++) events(V[i],3000);
    fclose(f);
    return 0;
}
int wmain(int argc,WCHAR **argv)
{
    if(argc==2) return inside(argv[1]);
    WCHAR tmp[MAX_PATH],file[MAX_PATH],exe[MAX_PATH],cmd[3*MAX_PATH];
    GetTempPathW(MAX_PATH,tmp);
    GetTempFileNameW(tmp,L"vt",0,file);
    GetModuleFileNameW(NULL,exe,MAX_PATH);
    swprintf(cmd,ARRAYSIZE(cmd),L"\"%ls\" \"%ls\"",exe,file);
    /* 头十段空着：等里头把格子那半做完 */
    WCHAR *keys[]={L"",L"",L"",L"",L"",L"",L"",L"",L"",L"",L"41",L"21",L"01",L"09",L"0d",L"0a",L"7f",L"08",L"c3a9",L"e4b8ad",L"f09f9880",
        L"1b5b5a",L"1b5b313b3543",L"1b5b313b3643",L"1b5b313b3241",L"1b41",L"1b01",L"1b5b31357e",L"1b5b32347e",L"1b5b337e",
        L"1b5b3230307e61",L"1b5b49",L"1b",L"",
        L"41",L"1b5b41",L"1b5b313b3543",L"1b5b31357e",L"0d",L"7f",L"1b61",L"e4b8ad",L"f09f9880",L"1b"};
    int status=drive(cmd,ARRAYSIZE(keys),keys,FALSE);
    FILE *r=_wfopen(file,L"rb");
    if(r) { char line[4096]; while(fgets(line,sizeof line,r)) fputs(line,stdout); fclose(r); }
    DeleteFileW(file);
    printf("子进程\t%d\nEND\n",status);
    return status;
}
