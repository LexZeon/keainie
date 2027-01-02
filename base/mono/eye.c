// SPDX-License-Identifier: LGPL-2.1-or-later
// marshal.cs 调的那一头：收到什么字节照样说出来，再往里写东西
#include <windows.h>
#include <oleauto.h>
#include <stdio.h>
#define X __declspec(dllexport)
/* 把收到的东西写成字，交给 C# 印：每个函数答一段 BSTR */
static WCHAR out[4000];
static BSTR say(const char *f, ...) { char t[4000]; va_list a; va_start(a,f); vsnprintf(t,4000,f,a); va_end(a); MultiByteToWideChar(CP_ACP,0,t,-1,out,4000); return SysAllocString(out); }
static const char *hex(const void *p, int n) { static char b[8][900]; static int k; char *s=b[k++&7]; if(!p) return "null"; for(int i=0;i<n;i++) sprintf(s+i*2,"%02x",((const BYTE*)p)[i]); if(!n) *s=0; return s; }
X BSTR WINAPI bytes(const void *p, int n) { return say("%s",hex(p,n)); }
X BSTR WINAPI inner(void **p, int n) { return !p?say("null"):say("-> %s",hex(*p,n)); }
X BSTR WINAPI list(void **p, int count, int n) { char t[900]=""; if(!p) return say("null"); for(int i=0;i<count;i++) { strcat(t,hex(p[i],n)); strcat(t," "); } return say("%s",t); }
X void WINAPI fill(BYTE *p, int n, int v) { if(p) memset(p,v,n); }
X void WINAPI setptr(void **p, int kind) { WCHAR *w; char *c; switch(kind) { case 0:*p=NULL;break; case 1:w=CoTaskMemAlloc(8);lstrcpyW(w,L"abc");*p=w;break; case 2:c=CoTaskMemAlloc(4);lstrcpyA(c,"abc");*p=c;break; case 3:*p=SysAllocString(L"abc");break; } }
X void *WINAPI retptr(int kind) { void *p; setptr(&p,kind); return p; }
X int WINAPI ints(int a, short b, signed char c, unsigned char d, unsigned short e) { return a+b*2+c*3+d*5+e*7; }
X BOOL WINAPI retbool(int v) { return v; }
X unsigned char WINAPI retbyte(int v) { return (unsigned char)v; }
X int WINAPI retint(int v) { return v; }
X void WINAPI putint(int *p, int v) { *p=v; }
X void WINAPI putbyte(BYTE *p, int v) { *p=(BYTE)v; }
X void WINAPI putshort(short *p, int v) { *p=(short)v; }
X int WINAPI seterr(int e) { SetLastError(e); return e; }
typedef int (WINAPI *Cb)(void *a, int n);
X int WINAPI call(Cb f, int kind, int n) { void *p; int r; setptr(&p,kind); r=f?f(p,n):-77; if(p) { if(kind==3) SysFreeString(p); else CoTaskMemFree(p); } return r; }
typedef void *(WINAPI *Cs)(int n);
X BSTR WINAPI callstr(Cs f, int n, int take) { void *p=f(n); return say("%s",hex(p,take)); }
typedef struct { int a; WCHAR b[8]; } Small;
typedef int (WINAPI *Cst)(Small *s);
X int WINAPI callstruct(Cst f) { Small s={5,L"hey"}; int r=f(&s); return r*1000+s.a*10+(s.b[0]=='Q'); }
X void WINAPI array(int *p, int n) { for(int i=0;p&&i<n;i++) p[i]=p[i]*2+1; }
X void WINAPI makearray(int **p, int *n) { int *a=CoTaskMemAlloc(12); a[0]=7;a[1]=8;a[2]=9; *p=a; *n=3; }
X double WINAPI floats(float a, double b) { return a*2+b; }
X BSTR WINAPI eightbytes(double d, float f) { return say("%s %s",hex(&d,8),hex(&f,4)); }
X BSTR WINAPI variant(VARIANT v) { return say("vt %x %s",v.vt,v.vt==VT_BSTR?hex(v.bstrVal,v.bstrVal?SysStringByteLen(v.bstrVal):0):hex(&v.llVal,v.vt==VT_EMPTY||v.vt==VT_NULL?0:v.vt==VT_I4||v.vt==VT_R4||v.vt==VT_ERROR||v.vt==VT_UI4||v.vt==VT_INT||v.vt==VT_UINT?4:v.vt==VT_BOOL||v.vt==VT_I2||v.vt==VT_UI2?2:v.vt==VT_I1||v.vt==VT_UI1?1:v.vt&VT_ARRAY||v.vt==VT_DISPATCH||v.vt==VT_UNKNOWN?0:8)); }
X void WINAPI putvariant(VARIANT *v, int kind) { VariantInit(v); switch(kind) { case 1:v->vt=VT_I4;v->lVal=-5;break; case 2:v->vt=VT_BSTR;v->bstrVal=SysAllocString(L"v!");break; case 3:v->vt=VT_BOOL;v->boolVal=-1;break; case 4:v->vt=VT_NULL;break; case 5:v->vt=VT_DATE;v->date=45000.5;break; case 6:v->vt=VT_R8;v->dblVal=1.5;break; case 7:v->vt=VT_CY;v->cyVal.int64=12345;break; case 8:v->vt=VT_ERROR;v->scode=0x80020004;break; case 9:v->vt=VT_UI1;v->bVal=200;break; case 10:v->vt=VT_I2;v->iVal=-3;break; } }
/* h é € 一共三个字节（代码页 1252），再加结尾 */
static const char odd[] = "h\xe9\x80";
X void WINAPI putodd(char *p) { memcpy(p,odd,4); }
X void WINAPI setodd(char **p) { char *c=CoTaskMemAlloc(4); memcpy(c,odd,4); *p=c; }
X void *WINAPI retodd(void) { char *c; setodd(&c); return c; }
typedef int (WINAPI *Co)(const char *s);
X int WINAPI callodd(Co f) { return f(odd); }
typedef struct { int a; char b[5]; char *c; } Odd;
X void WINAPI putoddst(Odd *o) { o->a=7; memcpy(o->b,odd,4); setodd(&o->c); }
typedef int (WINAPI *Cos)(Odd *s);
X BSTR WINAPI calloddst(Cos f) { Odd o={1,"",NULL}; putoddst(&o); f(&o); return say("%d %s %s",o.a,hex(o.b,5),hex(o.c,o.c?lstrlenA(o.c)+1:0)); }
X void WINAPI listodd(char **p, int n) { for(int i=0;i<n;i++) setodd(&p[i]); }
X BSTR WINAPI twice(const void *p, int n, const void *q, int m) { return say("%s %s",hex(p,n),hex(q,m)); }
X double WINAPI retdate(void) { return 36526.25; }
X void WINAPI putdates(double *p, int n) { for(int i=0;i<n;i++) p[i]=36526.25+i; }
X void WINAPI clearinfo(void) { SetErrorInfo(0,NULL); }
typedef int (WINAPI *Cd)(double d, double *e);
X BSTR WINAPI calldate(Cd f) { double e=36526.5; int r=f(36526.25,&e); return say("%d %.2f",r,e); }
/* 自己的 COM 对象：有号、数得出还有几个人拿着 */
static const GUID IID_IEye = {0x6f1bb5a3,0x4b61,0x4c0e,{0x9a,0x1b,0x2c,0x3d,0x4e,0x5f,0x60,0x71}}, IID_U = {0,0,0,{0xc0,0,0,0,0,0,0,0x46}};
typedef struct Eye Eye;
typedef struct { HRESULT (WINAPI *qi)(Eye*,const GUID*,void**); ULONG (WINAPI *add)(Eye*); ULONG (WINAPI *rel)(Eye*); int (WINAPI *id)(Eye*); } EyeV;
struct Eye { const EyeV *v; LONG refs; int id; };
static Eye eyes[1000];
static ULONG WINAPI eadd(Eye *e) { return InterlockedIncrement(&e->refs); }
static ULONG WINAPI erel(Eye *e) { return InterlockedDecrement(&e->refs); }
static HRESULT WINAPI eqi(Eye *e, const GUID *g, void **o) { if(!memcmp(g,&IID_IEye,16)||!memcmp(g,&IID_U,16)) { eadd(e); *o=e; return 0; } *o=NULL; return E_NOINTERFACE; }
static int WINAPI eid(Eye *e) { return e->id; }
static const EyeV eyev = {eqi,eadd,erel,eid};
X void *WINAPI made(int id) { Eye *e=&eyes[id]; e->v=&eyev; e->id=id; eadd(e); return e; }
X int WINAPI alive(int id) { return eyes[id].refs; }
static int whose(Eye *u) { Eye *e; int n; if(!u) return 0; if(u->v->qi(u,&IID_IEye,(void**)&e)) return -1; n=e->v->id(e); e->v->rel(e); return n; }
/* how：0 不动，1 换成新的，2 清空，3 只看不还（给只进的用） */
X BSTR WINAPI swap(Eye **p, int how, int id) { int saw; if(!p) return say("none"); saw=whose(*p); if(how==1||how==2) { if(*p) (*p)->v->rel(*p); *p=how==1?made(id):NULL; } return say("saw %d",saw); }
X BSTR WINAPI putout(Eye **p, int how, int id) { *p=how==1?made(id):NULL; return say("out"); }
typedef int (WINAPI *Ce)(Eye **p, int how);
X BSTR WINAPI callswap(Ce f, int first, int how) { Eye *p=first?made(first):NULL; int r=f(&p,how), now=whose(p); if(p) p->v->rel(p); return say("%d now %d",r,now); }
X BSTR WINAPI vswap(VARIANT *v, int how, int id) { VARTYPE t; if(!v) return say("none"); t=v->vt; int saw=t==VT_UNKNOWN||t==VT_DISPATCH?whose((Eye*)v->punkVal):t==VT_I4?v->lVal:0; if(how) VariantClear(v); if(how==1) { v->vt=VT_UNKNOWN; v->punkVal=made(id); } if(how==3) { v->vt=VT_I4; v->lVal=id; } if(how==4) { v->vt=VT_BSTR; v->bstrVal=SysAllocString(L"new"); } return say("saw vt %x %d",t,saw); }
typedef struct { int a, b; } Two;
/* how：0 不动，1 原地改，2 换一块，3 清空 */
X BSTR WINAPI twoswap(Two **p, int how) { char t[60]; if(!p) return say("none"); if(*p) sprintf(t,"saw %d %d",(*p)->a,(*p)->b); else strcpy(t,"saw null"); if(how==1&&*p) (*p)->a=9; if(how>=2) { CoTaskMemFree(*p); *p=NULL; } if(how==2) { Two *n=CoTaskMemAlloc(8); n->a=5; n->b=6; *p=n; } return say("%s",t); }
X BSTR WINAPI handswap(void **p, int how) { void *w=p?*p:NULL; if(how==1) *p=(void*)(INT_PTR)0x77; return say("saw %x",(int)(INT_PTR)w); }
typedef struct { int n; Eye *e; } Box;
X BSTR WINAPI boxswap(Box *b, int how, int id) { int saw=whose(b->e); if(how) { if(b->e) b->e->v->rel(b->e); b->e=how==1?made(id):NULL; b->n=id; } return say("%d saw %d",b->n,saw); }
X BSTR WINAPI eyelist(Eye **p, int n, int how) { char t[200]=""; if(!p) return say("none"); for(int i=0;i<n;i++) sprintf(t+strlen(t),"%d ",whose(p[i])); if(how&&n) { if(p[0]) p[0]->v->rel(p[0]); p[0]=made(how); } return say("%s",t); }
/* ref 的数组：how 0 不动，1 改头一个，2 换成三个的，3 清空；n 是大小（可空） */
X BSTR WINAPI numswap(int **p, int *n, int how) { char t[90]; int c=n?*n:1; if(!p) return say("none"); strcpy(t,*p?"saw":"saw null"); for(int i=0;*p&&i<c;i++) sprintf(t+strlen(t)," %d",(*p)[i]); if(how==1&&*p) (*p)[0]=9; if(how>=2) { CoTaskMemFree(*p); *p=NULL; if(n) *n=0; } if(how==2) { int *a=CoTaskMemAlloc(12); a[0]=7;a[1]=8;a[2]=6; *p=a; if(n) *n=3; } return say("%s",t); }
X BSTR WINAPI textswap(WCHAR ***p, int how) { char t[120]; WCHAR **a=*p; strcpy(t,a?"saw ":"saw null"); if(a) sprintf(t+4,"%ls %ls",a[0]?a[0]:L"-",a[1]?a[1]:L"-"); if(how==1&&a) { CoTaskMemFree(a[0]); a[0]=CoTaskMemAlloc(8); memcpy(a[0],L"new",8); } if(how==3) *p=NULL; return say("%s",t); }
X BSTR WINAPI boxval(Box b, int how) { int saw=whose(b.e); if(how) b.e->v->rel(b.e); return say("%d saw %d",b.n,saw); }
X void WINAPI putbox(Box *b, int id) { b->n=id; b->e=made(id); }
X Box WINAPI retbox(int id) { Box b; b.n=id; b.e=made(id); return b; }
typedef int (WINAPI *Cbox)(Box *b, int how);
X BSTR WINAPI callbox(Cbox f, int first, int how) { Box b={4,first?made(first):NULL}; int r=f(&b,how), now=whose(b.e); if(b.e) b.e->v->rel(b.e); return say("%d now %d %d",r,b.n,now); }
typedef int (WINAPI *Ctwo)(Two **p, int how);
X BSTR WINAPI calltwo(Ctwo f, int null, int how) { Two *p=NULL; if(!null) { p=CoTaskMemAlloc(8); p->a=1; p->b=2; } int r=f(&p,how); if(!p) return say("%d now null",r); return say("%d now %d %d",r,p->a,p->b); }
typedef int (WINAPI *Cnums)(int **p, int *n);
X BSTR WINAPI callnums(Cnums f) { int *p=CoTaskMemAlloc(8), n=2; p[0]=3; p[1]=4; int r=f(&p,&n); return say("%d now %d %d",r,n,p?p[0]:-1); }
/* 一串字：看见什么，再把头一个换掉、末一个清空；kind 0 宽字，1 窄字，2 BSTR */
X BSTR WINAPI wordswap(void **p, int n, int kind, int how) { char t[200]=""; if(!p) return say("none"); for(int i=0;i<n;i++) sprintf(t+strlen(t),!p[i]?"- ":kind==1?"%s ":"%ls ",p[i]); if(how) { if(kind==2) { SysFreeString(p[0]); SysFreeString(p[n-1]); p[0]=SysAllocString(L"new"); } else { CoTaskMemFree(p[0]); CoTaskMemFree(p[n-1]); p[0]=CoTaskMemAlloc(8); if(kind) strcpy(p[0],"new"); else memcpy(p[0],L"new",8); } p[n-1]=NULL; } return say("%s",t); }
BOOL WINAPI DllMain(HINSTANCE a, DWORD b, void *c) { (void)a;(void)b;(void)c; return TRUE; }
