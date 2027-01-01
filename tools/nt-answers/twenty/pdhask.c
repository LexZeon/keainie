/* SPDX-License-Identifier: MIT */
/* PDH：加计数器、取值、通配、列对象、拼拆路径、各种类型怎么算。文档「Performance Counters」pdh.h、winperf.h */
#include <windows.h>
#include <winperf.h>
#include <pdh.h>
#include <pdhmsg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static const WCHAR *paths[]={L"\\Processor(_Total)\\% Processor Time",L"\\Processor(0)\\% Processor Time",L"\\Processor(0)\\% Idle Time",L"\\Processor(99)\\% Processor Time",L"\\Processor\\% Processor Time",L"\\Processor(*)\\% Processor Time",
 L"\\processor(_total)\\% processor time",L"\\\\.\\Processor(_Total)\\% Processor Time",L"\\\\nosuchpc\\Processor(_Total)\\% Processor Time",L"Processor(_Total)\\% Processor Time",L"\\Processor(_Total)",L"\\Processor(_Total)\\",L"\\Nope(x)\\y",L"\\Processor(_Total)\\nope",L"",L"\\",L"\\\\",
 L"\\System\\Processor Queue Length",L"\\System(x)\\Processor Queue Length",L"\\System\\System Up Time",L"\\System\\Context Switches/sec",L"\\System\\Processes",L"\\System\\Threads",
 L"\\Memory\\Available Bytes",L"\\Memory\\Available MBytes",L"\\Memory\\Committed Bytes",L"\\Memory\\% Committed Bytes In Use",L"\\Memory\\Pages/sec",L"\\Memory\\Cache Bytes",
 L"\\Process(Idle)\\% Processor Time",L"\\Process(_Total)\\% Processor Time",L"\\Process(pdhask)\\ID Process",L"\\Process(pdhask#0)\\ID Process",L"\\Process(pdhask#1)\\ID Process",L"\\Process(PDHASK)\\Working Set",L"\\Process(nope)\\ID Process",
 L"\\PhysicalDisk(_Total)\\% Disk Time",L"\\PhysicalDisk(_Total)\\Avg. Disk Queue Length",L"\\PhysicalDisk(_Total)\\Avg. Disk sec/Read",L"\\PhysicalDisk(_Total)\\Avg. Disk Bytes/Read",L"\\PhysicalDisk(_Total)\\% Idle Time",L"\\PhysicalDisk(_Total)\\Disk Read Bytes/sec",
 L"\\LogicalDisk(C:)\\% Free Space",L"\\LogicalDisk(C:)\\Free Megabytes",L"\\LogicalDisk(_Total)\\Disk Write Bytes/sec",L"\\Network Interface(*)\\Bytes Total/sec",L"\\Network Interface(*)\\Current Bandwidth",
 L"\\Paging File(_Total)\\% Usage",L"\\TCPv4\\Connections Established",L"\\UDPv4\\Datagrams/sec",L"\\IPv4\\Datagrams/sec",L"\\Objects\\Processes",L"\\Thread(_Total/_Total)\\Context Switches/sec",L"\\Thread(pdhask/0)\\ID Process",L"\\Thread(*)\\ID Thread",
 L"\\Processor Information(_Total)\\% Processor Utility",L"\\Processor Information(0,0)\\Processor Frequency",L"\\Processor Information(_Total)\\% Processor Performance",L"\\238(_Total)\\6",L"\\System\\Processor Queue Length\\x",L" \\System\\Processes",L"\\System\\Processes "};
#define N(a) (sizeof(a)/sizeof*(a))
static void multi(const WCHAR *b,DWORD most){ DWORD n=0; for(;*b;b+=wcslen(b)+1,n++) if(n<most) printf(" [%ls]",b); printf(" n %lu\n",n); }
static void add(int english)
{
    PDH_HQUERY q; PDH_HCOUNTER c; unsigned i; PDH_STATUS s; printf("open %lx\n",PdhOpenQueryW(0,0,&q));
    for(i=0;i<N(paths);i++){ c=(void*)0x1234; s=english?PdhAddEnglishCounterW(q,paths[i],7,&c):PdhAddCounterW(q,paths[i],7,&c); printf("%ls: %lx",paths[i],s);
        if(!s){ DWORD size=0; PDH_COUNTER_INFO_W *f; PdhGetCounterInfoW(c,FALSE,&size,0); f=malloc(size); s=PdhGetCounterInfoW(c,FALSE,&size,f);
            printf(" info %lx type %08lx ver %lu st %lx scale %ld def %ld user %Id qu %Id obj [%ls] inst [%ls] parent [%ls] idx %ld ctr [%ls] dot %d",s,f->dwType,f->CVersion,f->CStatus,f->lScale,f->lDefaultScale,f->dwUserData,f->dwQueryUserData,f->szObjectName,f->szInstanceName?f->szInstanceName:L"-",f->szParentInstance?f->szParentInstance:L"-",f->dwInstanceIndex,f->szCounterName,f->szFullPath&&f->szFullPath[1]=='\\'); PdhRemoveCounter(c); } else printf(" c %d",c==(void*)0x1234);
        printf("\n"); }
    PdhCloseQuery(q);
}
static void values(void)
{
    PDH_HQUERY q; static PDH_HCOUNTER c[64]; PDH_STATUS s[64],r; unsigned i; PDH_FMT_COUNTERVALUE v; DWORD type; PDH_RAW_COUNTER raw; PdhOpenQueryW(0,0,&q); printf("empty %lx\n",PdhCollectQueryData(q));
    for(i=0;i<N(paths);i++) s[i]=PdhAddEnglishCounterW(q,paths[i],0,&c[i]);
    for(i=0;i<N(paths);i++) if(!s[i]){ type=0x77; memset(&v,0x55,sizeof v); r=PdhGetFormattedCounterValue(c[i],PDH_FMT_DOUBLE,&type,&v); if(i<20) printf("before %ls: %lx st %lx type %lx raw %lx\n",paths[i],r,v.CStatus,type,PdhGetRawCounterValue(c[i],&type,&raw)); }
    for(int t=0;t<2;t++){ r=PdhCollectQueryData(q); printf("collect %lx\n",r);
        for(i=0;i<N(paths);i++) if(!s[i]){ type=0x77; memset(&v,0x55,sizeof v); r=PdhGetFormattedCounterValue(c[i],PDH_FMT_DOUBLE,&type,&v); printf("%d %ls: %lx",t,paths[i],r); if(r!=PDH_INVALID_DATA||v.CStatus!=0x55555555)printf(" st %lx",v.CStatus); printf(" type %lx",type); if(!r) printf(" %s",v.doubleValue<0?"neg":v.doubleValue==0?"0":"pos");
            memset(&raw,0x55,sizeof raw); r=PdhGetRawCounterValue(c[i],&type,&raw); printf(" raw %lx st %lx multi %lu second %s\n",r,raw.CStatus,raw.MultiCount,raw.SecondValue?"some":"0"); }
        Sleep(300); }
    PdhCloseQuery(q);
}
static void arrays(void)
{
    static const WCHAR *ps[]={L"\\Processor(*)\\% Processor Time",L"\\Processor(_Total)\\% Processor Time",L"\\System\\Processes",L"\\LogicalDisk(*)\\% Free Space",L"\\Process(pdh*)\\ID Process",L"\\Process(*)\\ID Process",L"\\Thread(pdhask/*)\\ID Process",L"\\Thread(*)\\ID Process",L"\\Processor(*)\\*"}; PDH_HQUERY q; unsigned i,j; PDH_STATUS r;
    PdhOpenQueryW(0,0,&q); for(i=0;i<N(ps);i++){ PDH_HCOUNTER c=0; r=PdhAddEnglishCounterW(q,ps[i],0,&c); printf("%ls add %lx",ps[i],r); if(r){printf("\n");continue;} PdhCollectQueryData(q); Sleep(20); PdhCollectQueryData(q);
        DWORD size=0,n=77; r=PdhGetFormattedCounterArrayW(c,PDH_FMT_DOUBLE,&size,&n,0); printf(" arr0 %lx n %s",r,n==77?"kept":i==5||i==7?"many":n>9?"big":"some"); size+=100; PDH_FMT_COUNTERVALUE_ITEM_W *a=malloc(size); DWORD was=size; r=PdhGetFormattedCounterArrayW(c,PDH_FMT_DOUBLE,&size,&n,a); printf(" arr %lx shrinks %d",r,size<was); if(!r) for(j=0;j<n&&j<6;j++) printf(" %ls:%lx",a[j].szName,a[j].FmtValue.CStatus);
        size=0; r=PdhGetRawCounterArrayW(c,&size,&n,0); printf(" raw0 %lx",r); size=10; r=PdhGetRawCounterArrayW(c,&size,&n,(void*)a); printf(" raw10 %lx\n",r); PdhRemoveCounter(c); }
}
static void wild(void)
{
    static const WCHAR *ps[]={L"\\Processor(*)\\% Processor Time",L"\\Processor(*)\\*",L"\\System\\*",L"\\System\\Proc*",L"\\System\\Processes",L"\\System\\nope",L"\\Nope(*)\\*",L"\\LogicalDisk(*)\\% Free Space",L"\\Processor(_Total)\\% P* Time",L"\\*\\*",L"\\Pro*(0)\\% Idle Time",L"\\Process(pdh*)\\ID Process",L"\\Thread(pdhask/*)\\ID Process",L"\\Thread(*/0#0)\\ID Process",L"Processor(*)\\*",L"",L"\\Processor(*)",L"\\processor(*)\\% idle time",L"\\Processor(9*)\\% Idle Time"}; unsigned i; WCHAR *b=malloc(8000000); DWORD n; PDH_STATUS r;
    for(i=0;i<N(ps);i++){ n=0; r=PdhExpandWildCardPathW(0,ps[i],0,&n,0); printf("%ls size %lx %d",ps[i],r,n>2); n=4000000; memset(b,0,40); r=PdhExpandWildCardPathW(0,ps[i],b,&n,0); printf(" %lx",r); if(!r){ WCHAR *w=b; DWORD k=0; for(;*w;w+=wcslen(w)+1,k++) if(k<4){ WCHAR *x=w; if(x[0]=='\\'&&x[1]=='\\'){ x=wcschr(x+2,'\\'); printf(" [\\\\PC%ls]",x);} else printf(" [%ls]",x);} if(k<30)printf(" n %lu",k); printf(" len %d",n==(DWORD)(w-b)+1); } printf("\n");
        n=4000000; r=PdhExpandWildCardPathW(0,ps[i],b,&n,PDH_NOEXPANDINSTANCES); printf("  noinst %lx",r); if(!r) multi(b,0); else printf("\n"); n=4000000; r=PdhExpandWildCardPathW(0,ps[i],b,&n,PDH_NOEXPANDCOUNTERS); printf("  nocount %lx",r); if(!r) multi(b,0); else printf("\n"); n=4000000; r=PdhExpandCounterPathW(ps[i],b,&n); printf("  old %lx\n",r); }
}
static void lists(void)
{
    DWORD n=0,m; PDH_STATUS r; WCHAR *b=malloc(2000000),*c=malloc(2000000); r=PdhEnumObjectsW(0,0,0,&n,PERF_DETAIL_WIZARD,TRUE); printf("objects %lx %d\n",r,n>100); n=900000; r=PdhEnumObjectsW(0,0,b,&n,PERF_DETAIL_WIZARD,FALSE); printf("objects %lx",r); int have=0; for(WCHAR *w=b;*w;w+=wcslen(w)+1) if(!wcscmp(w,L"Processor")||!wcscmp(w,L"System")||!wcscmp(w,L"Process")||!wcscmp(w,L"Memory")) have++; printf(" have %d\n",have);
    static const WCHAR *os[]={L"Processor",L"System",L"Memory",L"Nope",L"",L"processor",L"Process",L"LogicalDisk",L"Paging File",L"Processor Information",L"Thread"}; static const DWORD lv[]={100,200,300,400};
    for(unsigned i=0;i<N(os);i++){ n=m=0; r=PdhEnumObjectItemsW(0,0,os[i],0,&n,0,&m,PERF_DETAIL_WIZARD,0); printf("%ls size %lx %d %d",os[i],r,n>1,m); if(i==0||i==1||i==7){} printf("\n"); for(int l=0;l<4;l++){ n=m=900000; b[0]=b[1]=c[0]=c[1]=0; r=PdhEnumObjectItemsW(0,0,os[i],b,&n,c,&m,lv[l],0); printf("  %lu %lx",lv[l],r); if(!r){ multi(b,l==3?99:0); if(i==6||i==10) printf("   inst %d\n",m>5); else { printf("   inst"); multi(c,8);} } else printf("\n"); } }
    n=0; r=PdhEnumObjectItemsW(0,0,L"Processor",0,&n,0,0,400,0); printf("null inst %lx\n",r);
}
static void path(void)
{
    WCHAR b[2000]; DWORD n; PDH_STATUS r; unsigned i; PDH_COUNTER_PATH_ELEMENTS_W e; static const struct { const WCHAR *m,*o,*i,*p; int x; const WCHAR *c; } t[]={{0,L"Processor",L"0",0,-1,L"% Idle Time"},{0,L"System",0,0,-1,L"Processes"},{L"\\\\pc",L"System",0,0,-1,L"Processes"},{L"pc",L"System",0,0,0,L"Processes"},{0,L"Process",L"a",0,0,L"ID Process"},{0,L"Process",L"a",0,1,L"ID Process"},{0,L"Thread",L"0",L"a",0,L"ID Process"},{0,L"Thread",L"0",L"a",2,L"ID Process"},{0,L"Thread",0,L"a",2,L"ID Process"},{0,0,L"a",0,0,L"b"},{0,L"a",0,0,0,0},{0,L"",L"",L"",0,L""},{0,L"Process",L"",0,-1,L"x"}}; static const DWORD fl[]={0,PDH_PATH_WBEM_RESULT,PDH_PATH_WBEM_INPUT,3};
    for(i=0;i<N(t);i++){ e.szMachineName=(WCHAR*)t[i].m;e.szObjectName=(WCHAR*)t[i].o;e.szInstanceName=(WCHAR*)t[i].i;e.szParentInstance=(WCHAR*)t[i].p;e.dwInstanceIndex=t[i].x;e.szCounterName=(WCHAR*)t[i].c; printf("make %u",i); for(int k=0;k<4;k++){ n=2000; b[0]=0; r=PdhMakeCounterPathW(&e,b,&n,fl[k]); printf(" %lx [%ls] %lu",r,b,n); } n=0; r=PdhMakeCounterPathW(&e,0,&n,0); printf(" size %lx %lu",r,n); n=3; r=PdhMakeCounterPathW(&e,b,&n,0); printf(" small %lx %lu\n",r,n); }
    static const WCHAR *ps[]={L"\\Processor(0)\\% Idle Time",L"\\System\\Processes",L"\\\\pc\\System\\Processes",L"\\Process(a#3)\\x",L"\\Process(a#0)\\x",L"\\Thread(a/b)\\x",L"\\Thread(a/b#2)\\x",L"\\Thread(a#1/b#2)\\x",L"\\Process(a(b))\\x",L"\\Process(a)b)\\x",L"\\Process(a\\b)\\x",L"\\Process()\\x",L"\\Process(a#b)\\x",L"\\Process(*)\\*",L"Process(a)\\x",L"\\Process(a)",L"\\Process",L"",L"\\a\\b\\c",L"\\Process(a#)\\x",L"\\Network Interface(Intel[R] PRO_1000)\\Bytes/sec",L"\\\\pc",L"\\\\pc\\a"};
    for(i=0;i<N(ps);i++){ PDH_COUNTER_PATH_ELEMENTS_W *o=(void*)b; n=sizeof b; memset(b,0,sizeof b); r=PdhParseCounterPathW(ps[i],o,&n,0); printf("parse %ls %lx",ps[i],r); if(!r){ const WCHAR *mm=o->szMachineName; printf(" m %ls o [%ls] i [%ls] p [%ls] x %ld c [%ls]",mm?(wcscmp(mm,L"\\\\pc")?L"LOCAL":mm):L"-",o->szObjectName?o->szObjectName:L"-",o->szInstanceName?o->szInstanceName:L"-",o->szParentInstance?o->szParentInstance:L"-",(long)o->dwInstanceIndex,o->szCounterName?o->szCounterName:L"-"); } n=0; r=PdhParseCounterPathW(ps[i],0,&n,0); printf(" size %lx valid %lx\n",r,PdhValidatePathW(ps[i])); }
    static const WCHAR *is[]={L"a",L"a#1",L"p/a",L"p/a#2",L"p#1/a",L"",L"a#",L"#1",L"a/b/c",L"a#b"}; for(i=0;i<N(is);i++){ WCHAR x[100]=L"",p[100]=L""; DWORD nx=100,np=100,ix=77; r=PdhParseInstanceNameW(is[i],x,&nx,p,&np,&ix); printf("inst %ls %lx [%ls] %lu [%ls] %lu %ld\n",is[i],r,x,nx,p,np,(long)ix); }
}
static void calc(void)
{
    static const DWORD types[]={PERF_COUNTER_COUNTER,PERF_COUNTER_TIMER,PERF_COUNTER_QUEUELEN_TYPE,PERF_COUNTER_LARGE_QUEUELEN_TYPE,PERF_COUNTER_100NS_QUEUELEN_TYPE,PERF_COUNTER_OBJ_TIME_QUEUELEN_TYPE,PERF_COUNTER_BULK_COUNT,PERF_COUNTER_TEXT,PERF_COUNTER_RAWCOUNT,PERF_COUNTER_LARGE_RAWCOUNT,PERF_COUNTER_RAWCOUNT_HEX,PERF_COUNTER_LARGE_RAWCOUNT_HEX,PERF_SAMPLE_FRACTION,PERF_SAMPLE_COUNTER,PERF_COUNTER_NODATA,PERF_COUNTER_TIMER_INV,PERF_SAMPLE_BASE,PERF_AVERAGE_TIMER,PERF_AVERAGE_BASE,PERF_AVERAGE_BULK,PERF_OBJ_TIME_TIMER,PERF_100NSEC_TIMER,PERF_100NSEC_TIMER_INV,PERF_COUNTER_MULTI_TIMER,PERF_COUNTER_MULTI_TIMER_INV,PERF_COUNTER_MULTI_BASE,PERF_100NSEC_MULTI_TIMER,PERF_100NSEC_MULTI_TIMER_INV,PERF_RAW_FRACTION,PERF_LARGE_RAW_FRACTION,PERF_RAW_BASE,PERF_LARGE_RAW_BASE,PERF_ELAPSED_TIME,PERF_COUNTER_HISTOGRAM_TYPE,PERF_COUNTER_DELTA,PERF_COUNTER_LARGE_DELTA,PERF_PRECISION_SYSTEM_TIMER,PERF_PRECISION_100NS_TIMER,PERF_PRECISION_OBJECT_TIMER,PERF_PRECISION_TIMESTAMP,0x40030500,0x12345678};
    static const LONGLONG r[][4]={{5000000,20000000,1000000,10000000},{1000000,20000000,5000000,10000000},{15000000,20000000,1000000,10000000},{5000000,10000000,1000000,10000000},{30,40,10,20},{10,0,5,0},{0,30000000,0,10000000}}; unsigned i,j; LONGLONG base=10000000;
    for(i=0;i<N(types);i++) for(j=0;j<N(r);j++){ PDH_RAW_COUNTER a={0},b={0}; PDH_FMT_COUNTERVALUE v; a.FirstValue=r[j][0];a.SecondValue=r[j][1];a.MultiCount=2;b.FirstValue=r[j][2];b.SecondValue=r[j][3];b.MultiCount=2; a.TimeStamp.dwLowDateTime=20000000; b.TimeStamp.dwLowDateTime=10000000; a.TimeStamp.dwHighDateTime=b.TimeStamp.dwHighDateTime=30000000;
        memset(&v,0x55,sizeof v); base=10000000; PDH_STATUS s=PdhFormatFromRawValue(types[i],PDH_FMT_DOUBLE,&base,&a,&b,&v); printf("%08lx %u: %lx",types[i],j,s); if(!s||v.CStatus!=0x55555555) printf(" st %lx",v.CStatus); if(!s) printf(" %.9g",v.doubleValue); if(j==0||j==2){ s=PdhFormatFromRawValue(types[i],PDH_FMT_LONG,&base,&a,&b,&v); printf(" long %lx",s); if(!s)printf(" %ld",v.longValue); s=PdhFormatFromRawValue(types[i],PDH_FMT_LARGE|PDH_FMT_1000,&base,&a,&b,&v); printf(" large1000 %lx",s); if(!s)printf(" %lld",v.largeValue); s=PdhFormatFromRawValue(types[i],PDH_FMT_DOUBLE|PDH_FMT_NOCAP100,&base,&a,&b,&v); printf(" nocap %lx",s); if(!s)printf(" %.9g",v.doubleValue); s=PdhFormatFromRawValue(types[i],PDH_FMT_DOUBLE,&base,&a,0,&v); printf(" alone %lx",s); if(!s)printf(" %.9g",v.doubleValue); s=PdhFormatFromRawValue(types[i],PDH_FMT_DOUBLE,0,&a,&b,&v); printf(" nobase %lx",s); if(!s)printf(" %.9g",v.doubleValue);} printf("\n"); }
    PDH_RAW_COUNTER a={0},b={0}; PDH_FMT_COUNTERVALUE v; static const DWORD st[]={0,1,0xc0000bba,0x800007d1}; a.FirstValue=5;b.FirstValue=2; for(i=0;i<4;i++)for(j=0;j<4;j++){ a.CStatus=st[i];b.CStatus=st[j]; memset(&v,0x55,sizeof v); PDH_STATUS s=PdhFormatFromRawValue(PERF_COUNTER_RAWCOUNT,PDH_FMT_LONG,0,&a,&b,&v); printf("status %lx %lx: %lx %lx\n",st[i],st[j],s,v.CStatus); }
    a.CStatus=b.CStatus=0; static const DWORD fm[]={0,PDH_FMT_LONG,PDH_FMT_LONG|PDH_FMT_DOUBLE,PDH_FMT_LARGE,PDH_FMT_DOUBLE,PDH_FMT_LONG|PDH_FMT_NOSCALE,PDH_FMT_NOSCALE,PDH_FMT_ANSI,PDH_FMT_RAW,0x80000000|PDH_FMT_LONG,PDH_FMT_NODATA|PDH_FMT_LONG}; for(i=0;i<N(fm);i++) printf("fmt %lx: %lx\n",fm[i],PdhFormatFromRawValue(PERF_COUNTER_RAWCOUNT,fm[i],0,&a,&b,&v)); printf("nulls %lx %lx\n",PdhFormatFromRawValue(PERF_COUNTER_RAWCOUNT,PDH_FMT_LONG,0,0,&b,&v),PdhFormatFromRawValue(PERF_COUNTER_RAWCOUNT,PDH_FMT_LONG,0,&a,&b,0));
}
static void misc(void)
{
    PDH_HQUERY q=0; PDH_HCOUNTER c; PDH_STATUS r; PDH_FMT_COUNTERVALUE v; DWORD n; WCHAR b[300]; unsigned i; LONGLONG t; printf("open null %lx\n",PdhOpenQueryW(0,0,0)); printf("open file %lx\n",PdhOpenQueryW(L"C:\\nope.blg",0,&q)); printf("close 0 %lx junk %lx\n",PdhCloseQuery(0),PdhCloseQuery((void*)0x10)); PdhOpenQueryW(0,5,&q);
    printf("add null %lx %lx %lx\n",PdhAddCounterW(0,paths[0],0,&c),PdhAddCounterW(q,0,0,&c),PdhAddCounterW(q,paths[0],0,0)); printf("collect 0 %lx\n",PdhCollectQueryData(0)); r=PdhAddEnglishCounterW(q,L"\\System\\Processes",0,&c); printf("add %lx\n",r);
    for(int s=-9;s<=9;s++) printf("scale %d %lx\n",s,PdhSetCounterScaleFactor(c,s)); PdhSetCounterScaleFactor(c,2); PdhCollectQueryData(q); r=PdhGetFormattedCounterValue(c,PDH_FMT_LONG,0,&v); printf("scaled %lx %d",r,v.longValue%100); r=PdhGetFormattedCounterValue(c,PDH_FMT_LONG|PDH_FMT_NOSCALE,0,&v); printf(" noscale %lx %d\n",r,v.longValue>5&&v.longValue<2000);
    PdhSetCounterScaleFactor(c,PDH_MAX_SCALE); r=PdhGetCounterTimeBase(c,&t); printf("timebase %lx %lld\n",r,t); r=PdhCollectQueryDataWithTime(q,&t); printf("withtime %lx %d\n",r,t>0); HANDLE ev=CreateEventA(0,0,0,0); r=PdhCollectQueryDataEx(q,1,ev); printf("ex %lx wait %lx\n",r,WaitForSingleObject(ev,3000)); printf("ex again %lx\n",PdhCollectQueryDataEx(q,1,ev)); printf("ex bad %lx %lx\n",PdhCollectQueryDataEx(q,0,ev),PdhCollectQueryDataEx(q,1,0));
    printf("remove %lx again %lx get %lx\n",PdhRemoveCounter(c),PdhRemoveCounter(c),PdhGetFormattedCounterValue(c,PDH_FMT_LONG,0,&v)); printf("collect none %lx\n",PdhCollectQueryData(q)); printf("close %lx again %lx\n",PdhCloseQuery(q),PdhCloseQuery(q));
    static const DWORD ix[]={2,4,6,230,238,0,1,3,99999,1847}; for(i=0;i<N(ix);i++){ n=300; b[0]=0; r=PdhLookupPerfNameByIndexW(0,ix[i],b,&n); printf("name %lu %lx [%ls] %lu",ix[i],r,ix[i]==3?L"":b,ix[i]==3?0:n); n=0; r=PdhLookupPerfNameByIndexW(0,ix[i],0,&n); printf(" size %lx %lu",r,ix[i]==3?0:n); n=2; r=PdhLookupPerfNameByIndexW(0,ix[i],b,&n); printf(" small %lx %lu\n",r,ix[i]==3?0:n); }
    static const WCHAR *nm[]={L"System",L"system",L"% Processor Time",L"nope",L"",L"Processor Time",L"Threads"}; for(i=0;i<N(nm);i++){ n=77; r=PdhLookupPerfIndexByNameW(0,nm[i],&n); printf("index %ls %lx %lu\n",nm[i],r,n); } r=PdhGetDllVersion(&n); printf("ver %lx %lx\n",r,n);
}
int main(int ac,char**av)
{
    const char *m=av[1]; if(!strcmp(m,"add")) add(1); if(!strcmp(m,"addw")) add(0); if(!strcmp(m,"values")) values(); if(!strcmp(m,"arrays")) arrays(); if(!strcmp(m,"wild")) wild(); if(!strcmp(m,"lists")) lists(); if(!strcmp(m,"path")) path(); if(!strcmp(m,"calc")) calc(); if(!strcmp(m,"misc")) misc();
    printf("done\n"); fflush(stdout); TerminateProcess(GetCurrentProcess(),0);
}
