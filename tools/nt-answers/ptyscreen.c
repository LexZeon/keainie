/* SPDX-License-Identifier: MIT
 * 文档「Console Functions」「Console Virtual Terminal Sequences」。答案另存，避免把回显当答案。 */
#include "ptydrive.h"
#define ASK(name,call) do { SetLastError(0); BOOL ok=(call); DWORD e=ok?0:GetLastError(); \
    fprintf(f,"" name "\t%d %lu\n",ok,e); } while(0)
static void dump(FILE *f,HANDLE out,const char *name)
{
    CONSOLE_SCREEN_BUFFER_INFO b={0};
    CHAR_INFO cells[6]={0};
    SMALL_RECT r={1,1,3,2};
    GetConsoleScreenBufferInfo(out,&b);
    fprintf(f,"%s窗口\t%d %d %d %d\n",name,b.srWindow.Left,b.srWindow.Top,b.srWindow.Right,b.srWindow.Bottom);
    BOOL ok=ReadConsoleOutputW(out,cells,(COORD){3,2},(COORD){0,0},&r);
    fprintf(f,"%s\t%d %lu %dx%d %d,%d",name,ok,ok?0:GetLastError(),b.dwSize.X,b.dwSize.Y,b.dwCursorPosition.X,b.dwCursorPosition.Y);
    for(int i=0;i<6;i++) fprintf(f," %04x/%04x",cells[i].Char.UnicodeChar,cells[i].Attributes);
    fputc('\n',f);
}
static void events(FILE *f,HANDLE in,const char *name)
{
    INPUT_RECORD rec[32]={0};
    DWORD n=0,p=0,k=0,wait=WaitForSingleObject(in,1500);
    GetNumberOfConsoleInputEvents(in,&n);
    PeekConsoleInputW(in,rec,32,&p);
    if(p) ReadConsoleInputW(in,rec,p,&k);
    fprintf(f,"%s\t%lu %lu %lu %lu",name,wait,n,p,k);
    for(DWORD i=0;i<k;i++) {
        KEY_EVENT_RECORD a=rec[i].Event.KeyEvent;
        if(rec[i].EventType==KEY_EVENT)
            fprintf(f," %d/%x/%x/%lx",a.bKeyDown,a.wVirtualKeyCode,a.uChar.UnicodeChar,a.dwControlKeyState);
        else fprintf(f," 事件%x/%d/%d",rec[i].EventType,rec[i].Event.WindowBufferSizeEvent.dwSize.X,rec[i].Event.WindowBufferSizeEvent.dwSize.Y);
    }
    fputc('\n',f);
}
static int inside(WCHAR *path)
{
    FILE *f=_wfopen(path,L"wb");
    if(!f) return 6;
    setbuf(f,NULL);
    HANDLE out=GetStdHandle(STD_OUTPUT_HANDLE),in=GetStdHandle(STD_INPUT_HANDLE);
    DWORD n=0;
    COORD pos={1,1};
    CHAR_INFO cells[4]={{{L'A'},10},{{L'B'},11},{{L'C'},12},{{L'D'},13}};
    SMALL_RECT r={1,1,2,2};
    HWND hwnd=GetConsoleWindow();
    fprintf(f,"控制台窗口\t%d %d %d\n",hwnd!=NULL,IsWindow(hwnd),IsWindowVisible(hwnd));
    fprintf(f,"OEM\t%u %u %u\n",GetOEMCP(),GetConsoleCP(),GetConsoleOutputCP());
    ASK("定位",SetConsoleCursorPosition(out,pos));
    ASK("字节",WriteFile(out,"\x82",1,&n,NULL));
    DWORD saved=0;
    GetConsoleMode(in,&saved);
    SetConsoleMode(in,0);
    FlushConsoleInputBuffer(in);
    INPUT_RECORD accent={.EventType=KEY_EVENT,.Event.KeyEvent={TRUE,1,0,0,{0xe9},0}};
    char raw[8]={0};
    WriteConsoleInputW(in,&accent,1,&n);
    ASK("读原页",ReadFile(in,raw,sizeof raw,&n,NULL));
    fprintf(f,"原页字节\t%lu %02x\n",n,(unsigned char)raw[0]);
    ASK("输出页",SetConsoleOutputCP(65001));
    ASK("输入页",SetConsoleCP(65001));
    WriteConsoleInputW(in,&accent,1,&n);
    ASK("读新页",ReadConsoleA(in,raw,sizeof raw,&n,NULL));
    fprintf(f,"新页字节\t%lu %02x %02x\n",n,(unsigned char)raw[0],(unsigned char)raw[1]);
    SetConsoleMode(in,saved);
    ASK("分段一",WriteConsoleA(out,"\xe4",1,&n,NULL));
    ASK("分段二",WriteFile(out,"\xb8\xad",2,&n,NULL));
    dump(f,out,"宽字");
    ASK("方块",WriteConsoleOutputW(out,cells,(COORD){2,2},(COORD){0,0},&r));
    dump(f,out,"读方块");
    WORD attr[2]={20,21}; WCHAR text[3]={0};
    ASK("写字",WriteConsoleOutputCharacterW(out,L"xy",2,pos,&n));
    ASK("写颜色",WriteConsoleOutputAttribute(out,attr,2,pos,&n));
    ASK("读字",ReadConsoleOutputCharacterW(out,text,2,pos,&n));
    attr[0]=attr[1]=0;
    ASK("读颜色",ReadConsoleOutputAttribute(out,attr,2,pos,&n));
    fprintf(f,"字色\t%04x %04x %u %u\n",text[0],text[1],attr[0],attr[1]);
    ASK("填字",FillConsoleOutputCharacterW(out,L'!',1,pos,&n));
    ASK("填颜色",FillConsoleOutputAttribute(out,42,1,pos,&n));
    dump(f,out,"填完");
    SMALL_RECT src={1,1,2,1};
    ASK("滚",ScrollConsoleScreenBufferW(out,&src,NULL,(COORD){1,2},cells));
    dump(f,out,"滚完");
    CONSOLE_CURSOR_INFO cur={36,FALSE};
    ASK("设光标",SetConsoleCursorInfo(out,&cur));
    ASK("读光标",GetConsoleCursorInfo(out,&cur));
    fprintf(f,"光标\t%lu %d\n",cur.dwSize,cur.bVisible);
    ASK("越界",SetConsoleCursorPosition(out,(COORD){80,25}));
    HANDLE other=CreateConsoleScreenBuffer(GENERIC_READ|GENERIC_WRITE,3,NULL,CONSOLE_TEXTMODE_BUFFER,NULL);
    fprintf(f,"建屏\t%d %lu\n",other!=INVALID_HANDLE_VALUE,other==INVALID_HANDLE_VALUE?GetLastError():0);
    if(other!=INVALID_HANDLE_VALUE) {
        ASK("切屏",SetConsoleActiveScreenBuffer(other));
        ASK("大小",SetConsoleScreenBufferSize(other,(COORD){90,40}));
        SMALL_RECT win={1,1,70,20};
        ASK("窗口",SetConsoleWindowInfo(other,TRUE,&win));
        dump(f,other,"另屏");
        ASK("切回",SetConsoleActiveScreenBuffer(out));
        CloseHandle(other);
    }
    ASK("原始",SetConsoleMode(in,ENABLE_WINDOW_INPUT));
    FlushConsoleInputBuffer(in);
    fprintf(f,"空队列等待\t%lu\n",WaitForSingleObject(in,30));
    INPUT_RECORD a={.EventType=KEY_EVENT,.Event.KeyEvent={TRUE,1,'Z',44,{L'Z'},SHIFT_PRESSED}};
    ASK("送键",WriteConsoleInputW(in,&a,1,&n));
    events(f,in,"自己送");
    const WCHAR vt[]=L"\x1b[2J\x1b[2;2H\x1b[31mAB\x1b[K\x1b[2;4r\x1b[3;2HX\x1b[6n";
    ASK("转义",WriteConsoleW(out,vt,ARRAYSIZE(vt)-1,&n,NULL));
    dump(f,out,"转义后");
    events(f,in,"问位置");
    const WCHAR alt[]=L"\x1b[?1049h\x1b[2;2HY\x1b]0;test\x07";
    WriteConsoleW(out,alt,ARRAYSIZE(alt)-1,&n,NULL);
    dump(f,out,"备用");
    WCHAR title[64]={0};
    DWORD length=GetConsoleTitleW(title,64);
    fprintf(f,"标题\t%lu %d\n",length,!wcscmp(title,L"test"));
    WriteConsoleW(out,L"\x1b[?1049l",8,&n,NULL);
    dump(f,out,"主屏");
    // 文档「Console Input Buffer」：外面的终端按键能唤醒只剩一个线程的客户。
    fprintf(f,"一直等键\t%lu\n",WaitForSingleObject(in,INFINITE));
    events(f,in,"外面送");
    const WCHAR win32[]=L"\x1b[?9001h";
    WriteConsoleW(out,win32,ARRAYSIZE(win32)-1,&n,NULL);
    events(f,in,"按键模式");
    events(f,in,"改大小");
    fclose(f);
    return 0;
}
int wmain(int argc,WCHAR **argv)
{
    if(argc==2) return inside(argv[1]);
    WCHAR tmp[MAX_PATH],file[MAX_PATH],exe[MAX_PATH],cmd[3*MAX_PATH];
    GetTempPathW(MAX_PATH,tmp);
    GetTempFileNameW(tmp,L"scr",0,file);
    GetModuleFileNameW(NULL,exe,MAX_PATH);
    swprintf(cmd,ARRAYSIZE(cmd),L"\"%ls\" \"%ls\"",exe,file);
    WCHAR *keys[]={L"1b5b411b4f501b5b313b3544031b61",L"1b5b36353b33303b39373b313b303b315f",L"resize"};
    int status=drive(cmd,3,keys,FALSE);
    FILE *f=_wfopen(file,L"rb");
    if(f) { char line[2048]; while(fgets(line,sizeof line,f)) fputs(line,stdout); fclose(f); }
    DeleteFileW(file);
    printf("子进程\t%d\nEND\n",status);
    return status;
}
