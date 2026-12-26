// SPDX-License-Identifier: MIT
/* EN_CHANGE 里父窗口做一件平常的事（拿句柄看字、用 GetWindowText 看、原样放回、收掉多的空格、变大写），文字怎么样。
   每个动作各建一个新框，处理只在那个动作里开着；W 版、A 版各一遍
   库：-lgdi32 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
static HWND ed; static int what, on, busy, wide=1, calls;
static void put(const WCHAR*b){ putchar('['); for(;*b;b++) if(*b=='\r')printf("\\r"); else if(*b=='\n')printf("\\n"); else if(*b<32||*b>126)printf("\\x%x",*b); else putchar(*b); putchar(']'); }
static void text(WCHAR*b,int n){ if(wide) GetWindowTextW(ed,b,n); else { char a[600]; GetWindowTextA(ed,a,600); MultiByteToWideChar(CP_ACP,0,a,-1,b,n);} }
static void set(const WCHAR*b){ if(wide) SetWindowTextW(ed,b); else { char a[600]; WideCharToMultiByte(CP_ACP,0,b,-1,a,600,0,0); SetWindowTextA(ed,a);} }
static LRESULT CALLBACK wp(HWND h, UINT m, WPARAM w, LPARAM l){
  if(m==WM_COMMAND && l && (HWND)l==ed && HIWORD(w)==EN_CHANGE && on && !busy){ WCHAR b[600]; DWORD s,e; busy=1; calls++;
    if(what=='h'){ HLOCAL x=(HLOCAL)SendMessageW(ed,EM_GETHANDLE,0,0); void*p=LocalLock(x); if(wide) lstrcpyW(b,p); else MultiByteToWideChar(CP_ACP,0,p,-1,b,600); LocalUnlock(x); printf(" 看到"); put(b); }
    if(what=='g'){ text(b,600); printf(" 看到"); put(b); }                      /* 只用 GetWindowText 看：对照 */
    if(what=='s'){ text(b,600); SendMessageW(ed,EM_GETSEL,(WPARAM)&s,(LPARAM)&e); set(b); SendMessageW(ed,EM_SETSEL,s,e); } /* 原样放回 */
    if(what=='d'){ WCHAR c[600]; int i,j=0; text(b,600); SendMessageW(ed,EM_GETSEL,(WPARAM)&s,(LPARAM)&e);           /* 两个空格并成一个，变了才放 */
      for(i=0;b[i];i++) if(!(b[i]==' '&&j&&c[j-1]==' ')) c[j++]=b[i]; c[j]=0;
      if(lstrcmpW(b,c)){ set(c); SendMessageW(ed,EM_SETSEL,s,e);} }
    if(what=='u'){ text(b,600); SendMessageW(ed,EM_GETSEL,(WPARAM)&s,(LPARAM)&e); CharUpperW(b); WCHAR c[600]; text(c,600); if(lstrcmpW(b,c)){ set(b); SendMessageW(ed,EM_SETSEL,s,e);} } /* 变大写，变了才放 */
    busy=0; return 0; }
  return DefWindowProcW(h,m,w,l); }
static LONG WINAPI vh(EXCEPTION_POINTERS*p){ printf(" 崩 %08lx 写到 %p\n",p->ExceptionRecord->ExceptionCode,(void*)p->ExceptionRecord->ExceptionInformation[1]); fflush(stdout); ExitProcess(9); }
static void clip(HWND p,const WCHAR*t){ if(OpenClipboard(p)){ HGLOBAL g=GlobalAlloc(GMEM_MOVEABLE,100); EmptyClipboard(); lstrcpyW(GlobalLock(g),t); GlobalUnlock(g); SetClipboardData(CF_UNICODETEXT,g); CloseClipboard(); } else printf(" 剪贴板开不了"); }
static void one(HWND p,int multi,int act){ WCHAR b[600]; DWORD s,e; const char*names[]={"没选中打字","选中打字","选中 REPLACESEL","选中贴","打过再撤回","选中按删除","没选中贴","选中换行"};
  DWORD st=WS_CHILD|WS_VISIBLE|ES_AUTOHSCROLL|(multi?ES_MULTILINE|ES_AUTOVSCROLL|ES_WANTRETURN:0);
  ed=wide?CreateWindowW(L"EDIT",L"hello big world",st,0,0,300,200,p,(HMENU)5,0,0):CreateWindowA("EDIT","hello big world",st,0,0,300,200,p,(HMENU)5,0,0);
  printf("%c %s %s:",what,multi?"多行":"单行",names[act]); on=0; calls=0;
  SendMessageW(ed,EM_SETSEL,6,9); if(act==0||act==6) SendMessageW(ed,EM_SETSEL,9,9);
  if(act==3||act==6) clip(p,L"PST");
  if(act==4) SendMessageW(ed,WM_CHAR,'X',1);
  on=1;
  switch(act){ case 0: case 1: SendMessageW(ed,WM_CHAR,'X',1); break; case 2: SendMessageW(ed,EM_REPLACESEL,1,(LPARAM)L"REP"); break;
    case 3: case 6: SendMessageW(ed,WM_PASTE,0,0); break; case 4: SendMessageW(ed,EM_UNDO,0,0); break; case 5: SendMessageW(ed,WM_KEYDOWN,VK_DELETE,1); break; case 7: SendMessageW(ed,WM_CHAR,'\r',1); break; }
  on=0; text(b,600); SendMessageW(ed,EM_GETSEL,(WPARAM)&s,(LPARAM)&e); printf(" 通知 %d 回，最后",calls); put(b); printf(" 光标 %lu %lu\n",s,e); fflush(stdout); DestroyWindow(ed); }
int main(void){ int i,m,a; const char*hs="hgsdu"; WNDCLASSW k={0};
  setvbuf(stdout,0,_IONBF,0); SetUnhandledExceptionFilter(vh);
  k.lpfnWndProc=wp; k.lpszClassName=L"p"; k.hInstance=GetModuleHandleW(0); RegisterClassW(&k);
  HWND p=CreateWindowW(L"p",L"",WS_OVERLAPPEDWINDOW,0,0,500,400,0,0,0,0);
  for(wide=1;wide>=0;wide--) { printf("%s 版编辑框\n",wide?"W":"A");
  for(m=1;m>=0;m--) for(i=0;i<5;i++) for(a=0;a<=7;a++){ what=hs[i]; if(!m&&(what=='h'||a==7)) continue; one(p,m,a); } }
  return 0; }
