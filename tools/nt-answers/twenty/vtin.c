/* SPDX-License-Identifier: MIT */
/* 控制台输入端开了 ENABLE_VIRTUAL_TERMINAL_INPUT，按一个键程序读到什么。写进去的是一条按下一条松开，读回来的每条：按下没有/键/扫描码/字/修饰/几次 */
#include <windows.h>
#include <stdio.h>
#include <io.h>
#include <string.h>
#define N(a) (sizeof(a)/sizeof((a)[0]))
static HANDLE in,out; static FILE *say;
static const struct { const char *n; WORD vk; DWORD fl; } keys[]={{"up",38,256},{"down",40,256},{"right",39,256},{"left",37,256},{"home",36,256},{"end",35,256},{"insert",45,256},{"delete",46,256},{"pageup",33,256},{"pagedown",34,256},
 {"f1",112,0},{"f2",113,0},{"f3",114,0},{"f4",115,0},{"f5",116,0},{"f6",117,0},{"f9",120,0},{"f10",121,0},{"f11",122,0},{"f12",123,0},{"f13",124,0},{"f20",131,0},{"back",8,0},{"tab",9,0},{"enter",13,0},{"escape",27,0},{"space",32,0},{"a",'A',0},{"z",'Z',0},{"2",'2',0},{"3",'3',0},{"6",'6',0},{"8",'8',0},{"minus",0xbd,0},{"slash",0xbf,0},{"lbracket",0xdb,0},{"backslash",0xdc,0},
 {"padup",38,0},{"padhome",36,0},{"padclear",12,0},{"padinsert",45,0},{"pad5",0x65,0x20},{"padadd",0x6b,0},{"paddivide",0x6f,256},{"padenter",13,256},{"shift",16,0},{"control",17,0},{"alt",18,0},{"capslock",20,0},{"pause",19,0},{"printscreen",44,256},{"apps",93,256},{"lwin",91,256},{"volumeup",0xaf,256}},
 more[]={{"0",'0',0},{"1",'1',0},{"4",'4',0},{"5",'5',0},{"7",'7',0},{"9",'9',0},{"grave",0xc0,0},{"equal",0xbb,0},{"comma",0xbc,0},{"period",0xbe,0},{"semicolon",0xba,0},{"quote",0xde,0},{"rbracket",0xdd,0},{"oem102",0xe2,0},{"pad0",0x60,0x20},{"pad1",0x61,0x20},{"pad2",0x62,0x20},{"pad9",0x69,0x20},{"padpoint",0x6e,0x20},{"padmul",0x6a,0},{"padsub",0x6d,0},{"f7",118,0},{"f8",119,0},{"f14",125,0},{"f15",126,0},{"f16",127,0},{"f17",128,0},{"f18",129,0},{"f19",130,0},{"f21",132,0},{"f24",135,0},{"break",3,0},{"scroll",145,0},{"numlock",144,0},{"c",'C',0},{"m",'M',0},{"i",'I',0},{"h",'H',0},{"select",0x29,0},{"help",0x2f,0},{"backkey",0xa6,0},{"lshift",0xa0,0},{"none",0,0}};
static const struct { const char *n; DWORD fl; } mods[]={{"",0},{"shift",0x10},{"ctrl",8},{"alt",2},{"ctrl-shift",0x18},{"ctrl-alt",10},{"alt-shift",0x12},{"all",0x1a},{"altgr",9},{"rctrl",4},{"ralt",1}};
static WCHAR letter(WORD vk,DWORD m)
{
    BYTE k[256]={0}; WCHAR w[8]={0}; int n; if(m&0x10)k[16]=k[0xa0]=0x80; if(m&12)k[17]=k[0xa2]=0x80; if(vk>=0x60&&vk<0x6a)k[0x90]=1;
    n=ToUnicode(vk,MapVirtualKeyW(vk,0),k,w,8,4); return n==1?w[0]:0;
}
static void drain(void)
{
    INPUT_RECORD r[64]; DWORD n,i; int any=0; while(GetNumberOfConsoleInputEvents(in,&n)&&n){ if(!ReadConsoleInputW(in,r,64,&n)||!n)break; for(i=0;i<n;i++) if(r[i].EventType==1){ KEY_EVENT_RECORD *k=&r[i].Event.KeyEvent; any=1; if(k->wVirtualKeyCode==0&&k->wVirtualScanCode==0&&k->dwControlKeyState==0&&k->wRepeatCount==1&&k->bKeyDown) { if(k->uChar.UnicodeChar>32&&k->uChar.UnicodeChar<127)fprintf(say," %c",k->uChar.UnicodeChar); else fprintf(say," <%x>",k->uChar.UnicodeChar); } else fprintf(say," %s%x/%x/%x/%lx/%x",k->bKeyDown?"+":"-",k->wVirtualKeyCode,k->wVirtualScanCode,k->uChar.UnicodeChar,k->dwControlKeyState,k->wRepeatCount); } else fprintf(say," [%x]",r[i].EventType); }
    if(!any)fprintf(say," nothing");
}
static void press(WORD vk,DWORD fl,WCHAR ch,int count,int ups)
{
    INPUT_RECORD r[2]; DWORD n; int i; memset(r,0,sizeof r); for(i=0;i<2;i++){ r[i].EventType=KEY_EVENT; r[i].Event.KeyEvent.bKeyDown=!i; r[i].Event.KeyEvent.wRepeatCount=i?1:count; r[i].Event.KeyEvent.wVirtualKeyCode=vk; r[i].Event.KeyEvent.wVirtualScanCode=MapVirtualKeyW(vk,0); r[i].Event.KeyEvent.uChar.UnicodeChar=ch; r[i].Event.KeyEvent.dwControlKeyState=fl; }
    if(!WriteConsoleInputW(in,r,ups?2:1,&n)) fprintf(say," write failed %lu",GetLastError());
}
static void put(const char *s){ DWORD n; WriteFile(out,s,strlen(s),&n,0); }
static void some(unsigned i,int extra)
{
    unsigned j; for(j=0;j<N(mods);j++){ WORD vk=extra?more[i].vk:keys[i].vk; DWORD fl=extra?more[i].fl:keys[i].fl; WCHAR ch=letter(vk,mods[j].fl); fprintf(say,"%s %s(%x):",extra?more[i].n:keys[i].n,mods[j].n,ch); press(vk,fl|mods[j].fl,ch,1,1); drain(); fprintf(say,"\n"); }
}
static void all(const char *title,DWORD mode,int few)
{
    unsigned i,j; SetLastError(0); { BOOL r=SetConsoleMode(in,mode); fprintf(say,"%s mode %lx %d\n",title,mode,r); } FlushConsoleInputBuffer(in);
    for(i=0;i<N(keys);i++){ for(j=0;j<(few?1:N(mods));j++){ WCHAR ch=letter(keys[i].vk,mods[j].fl); fprintf(say,"%s %s(%x):",keys[i].n,mods[j].n,ch); press(keys[i].vk,keys[i].fl|mods[j].fl,ch,1,1); drain(); fprintf(say,"\n"); } }
}
/* 不按行读：一次给几个字，剩下的还在不在 */
static int once(const char *how,DWORD room)
{
    char b[64]; DWORD n=0,i,left=0; BOOL r; memset(b,0x55,sizeof b); GetNumberOfConsoleInputEvents(in,&left); fprintf(say," %s %lu of %lu:",how,room,left); if(!left) { fprintf(say," none\n"); return 1; }
    if(!strcmp(how,"file")) r=ReadFile(in,b,room,&n,0); else if(!strcmp(how,"wide")) r=ReadConsoleW(in,b,room,&n,0); else r=ReadConsoleA(in,b,room,&n,0);
    fprintf(say," %d %lu ",r,n); for(i=0;i<(strcmp(how,"wide")?n:n*2);i++) fprintf(say,"%02x",(unsigned char)b[i]); GetNumberOfConsoleInputEvents(in,&left); fprintf(say," left %lu\n",left); return memchr(b,'x',sizeof b)||!r;
}
static void reads(void)
{
    static const DWORD modes[]={0,0x200,1,0x201,0x10}; static const char *hows[]={"file","wide","narrow"}; static const DWORD rooms[]={1,2,3,5,32}; unsigned m,h,r,i,t;
    for(m=0;m<N(modes);m++) for(h=0;h<3;h++) for(r=0;r<N(rooms);r++) for(t=0;t<3;t++)
    {
        SetConsoleCP(t==2?65001:437); SetConsoleMode(in,modes[m]); FlushConsoleInputBuffer(in);
        if(t==0){ press('A',0,'a',1,1); press(38,256,0,1,1); press('B',0,'b',1,1); press(27,0,27,1,1); press(13,8,10,1,1); press('C',0,'c',1,0); }
        if(t==1){ press(16,0x10,0,1,0); press('A',0x10,'A',2,1); press(13,0,13,1,1); press('D',0,'d',1,1); press('Z',8,26,1,1); press('E',0,'e',1,1); }
        if(t==2){ press(0,0,'x',1,0); press(0,0,0xe9,1,0); press(0,0,0x4f60,1,0); press(0,0,0xd83d,1,0); press(0,0,0xde00,1,0); press(0,0,'y',1,0); }
        fprintf(say,"mode %lx text %u\n",modes[m],t); for(i=0;i<8;i++){ DWORD left=0; GetNumberOfConsoleInputEvents(in,&left); if(!left)break; { INPUT_RECORD q[32]; DWORD n=0,k; int words=0; PeekConsoleInputW(in,q,32,&n); for(k=0;k<n;k++) if(q[k].EventType==1&&q[k].Event.KeyEvent.bKeyDown&&q[k].Event.KeyEvent.uChar.UnicodeChar&&q[k].Event.KeyEvent.wVirtualKeyCode!=27&&!(q[k].Event.KeyEvent.uChar.UnicodeChar==10)) words=1; if(!words){ fprintf(say," rest %lu\n",left); break; } } once(hows[h],rooms[r]); }
    }
}
/* 按行读：行首、行中的 Ctrl+Z，一条记录说按了几次 */
static void lines(void)
{
    static const DWORD modes[]={2,3,6,7,0x207,0x202}; static const char *hows[]={"file","wide","narrow"}; static const DWORD rooms[]={1,3,32}; unsigned m,h,r,t;
    SetConsoleCP(437); for(m=0;m<N(modes);m++) for(h=0;h<3;h++) for(r=0;r<N(rooms);r++) for(t=0;t<4;t++)
    {
        SetConsoleMode(in,modes[m]); FlushConsoleInputBuffer(in); if(t==0){ press('Z',8,26,1,1); } if(t==1){ press('A',0,'a',1,1); press('Z',8,26,1,1); } if(t==2){ press('A',0,'a',3,1); press('B',0,'b',1,1); } if(t==3){ press('A',0,'a',1,1); press('B',0,'b',1,1); press(8,0,8,1,1); press('C',0,'c',1,1); }
        press(13,0,13,1,1); press('X',0,'x',1,1); press(13,0,13,1,1); fprintf(say,"mode %lx text %u\n",modes[m],t); if(!once(hows[h],rooms[r])) { int i; for(i=0;i<6&&!once(hows[h],32);i++); }
        SetConsoleMode(in,0); SetConsoleMode(in,modes[m]); FlushConsoleInputBuffer(in);
    }
}
int main(int c,char **v)
{
    DWORD m; say=fdopen(_dup(1),"w"); if(c<2)return 1;
    FreeConsole(); AllocConsole(); in=CreateFileW(L"CONIN$",GENERIC_READ|GENERIC_WRITE,3,0,OPEN_EXISTING,0,0); out=CreateFileW(L"CONOUT$",GENERIC_READ|GENERIC_WRITE,3,0,OPEN_EXISTING,0,0); GetConsoleMode(out,&m); SetConsoleMode(out,m|4|1); ShowWindow(GetConsoleWindow(),SW_HIDE);
    if(!strcmp(v[1],"keys")) all("plain",0x200,0);
    if(!strcmp(v[1],"more")){ unsigned i; SetConsoleMode(in,0x200); FlushConsoleInputBuffer(in); for(i=0;i<N(more);i++) some(i,1); put("\x1b[?1h"); fprintf(say,"cursor\n"); some(0,0); some(4,0); some(10,0); put("\x1b[?1l\x1b="); fprintf(say,"keypad\n"); for(i=0;i<N(keys);i++) if(!strncmp(keys[i].n,"pad",3)) some(i,0); put("\x1b>\x1b[?67h"); fprintf(say,"backspace\n"); some(22,0); put("\x1b[?67l\x1b[?1h\x1b[!p"); fprintf(say,"soft reset\n"); some(0,0); put("\x1b[?1h\x1b" "c"); fprintf(say,"reset\n"); some(0,0); fprintf(say,"char without key:"); press(0,0x10,'Q',1,1); drain(); press(0,2,'q',1,1); drain(); press(0,8,'q',1,1); drain(); press('A',0,0,1,1); drain(); press('A',8,0,1,1); drain(); press('A',8,'a',1,1); drain(); press('A',0,0xe4,1,1); drain(); press('A',2,0xe4,1,1); drain(); press('A',9,0xe4,1,1); drain(); press('A',10,0xe4,1,1); drain(); fprintf(say,"\n"); }
    if(!strcmp(v[1],"modes")){ put("\x1b[?1h"); all("cursor",0x200,1); put("\x1b[?1l\x1b="); all("keypad",0x200,1); put("\x1b>\x1b[?1h\x1b="); all("both",0x200,1); put("\x1b[?1l\x1b>"); all("again",0x200,1); put("\x1b[?67h"); all("backspace",0x200,1); put("\x1b[?67l"); all("off",0,1); }
    if(!strcmp(v[1],"win32")){ put("\x1b[?9001h"); all("win32",0x200,1); press(38,256,0,3,0); drain(); fprintf(say,"\n"); put("\x1b[?9001l"); all("back",0x200,1); }
    if(!strcmp(v[1],"reads")) reads();
    if(!strcmp(v[1],"lines")) lines();
    if(!strcmp(v[1],"odd")){ SetConsoleMode(in,0x200); FlushConsoleInputBuffer(in); fprintf(say,"three:"); press('A',0,'a',3,1); drain(); fprintf(say,"\nthree up:"); press(38,256,0,3,1); drain(); fprintf(say,"\nno vk:"); press(0,0,'q',1,1); drain(); fprintf(say,"\nno vk esc:"); press(0,0,27,1,1); drain(); fprintf(say,"\nwide:"); press(0,0,0x4f60,1,1); drain(); fprintf(say,"\npacket:"); press(0xe7,0,0x4f60,1,1); drain(); fprintf(say,"\nup only:"); { INPUT_RECORD r={0}; DWORD n; r.EventType=1; r.Event.KeyEvent.wVirtualKeyCode=38; r.Event.KeyEvent.wRepeatCount=1; r.Event.KeyEvent.wVirtualScanCode=0x48; r.Event.KeyEvent.dwControlKeyState=256; WriteConsoleInputW(in,&r,1,&n); } drain(); fprintf(say,"\nalt numpad:"); { INPUT_RECORD r={0}; DWORD n; r.EventType=1; r.Event.KeyEvent.wVirtualKeyCode=18; r.Event.KeyEvent.wRepeatCount=1; r.Event.KeyEvent.wVirtualScanCode=0x38; r.Event.KeyEvent.uChar.UnicodeChar=0xe9; WriteConsoleInputW(in,&r,1,&n); } drain();
      SetConsoleMode(in,0x201); fprintf(say,"\nprocessed ctrl-a:"); press('A',8,1,1,1); drain(); fprintf(say,"\nlocks up:"); press(38,256|0x80|0x20,0,1,1); drain(); fprintf(say,"\nlocks a:"); press('A',0x80|0x20,'A',1,1); drain(); SetConsoleMode(in,0); press(38,256,0,1,1); SetConsoleMode(in,0x200); fprintf(say,"\nset after:"); drain(); press(38,256,0,1,1); SetConsoleMode(in,0); fprintf(say,"\ncleared after:"); drain(); SetConsoleMode(in,0x206); press('H',0,'h',1,1); press(38,256,0,1,1); press('I',0,'i',1,1); press(13,0,13,1,1); { char b[64]; DWORD n=0; BOOL r=ReadFile(in,b,64,&n,0); DWORD i; fprintf(say,"\nline: %d",r); for(i=0;i<n;i++)fprintf(say," %x",(unsigned char)b[i]); } SetConsoleMode(in,0x200); press(38,256,0,1,1); press('B',8,2,1,1); { char b[64]; DWORD n=0; BOOL r=ReadFile(in,b,64,&n,0); DWORD i; fprintf(say,"\nraw: %d",r); for(i=0;i<n;i++)fprintf(say," %x",(unsigned char)b[i]); } fprintf(say,"\n"); }
    fprintf(say,"done\n"); fflush(say); TerminateProcess(GetCurrentProcess(),0); return 0;
}
