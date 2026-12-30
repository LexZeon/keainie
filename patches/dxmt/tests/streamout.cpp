// SPDX-License-Identifier: LGPL-2.1-or-later
// tools/nt-answers/streamout.c 的输入。用手工生成的 VS、GS 记录替换显卡，
// 实际执行补丁的写回、查询、绑定、DrawAuto 和光栅化选择。由 streamout.py 编。
#include "d3d11_stream_output.hpp"
#include <cstdio>
#include <mutex>
using namespace dxmt;
using UINT=unsigned;
using HRESULT=uint32_t;
using BOOL=int;
using D3D11_QUERY=unsigned;
enum : unsigned {
  FALSE=0, TRUE=1, S_OK=0, S_FALSE=1, E_INVALIDARG=0x80070057,
  D3D11_QUERY_SO_STATISTICS=6, D3D11_QUERY_SO_OVERFLOW_PREDICATE,
  D3D11_QUERY_SO_STATISTICS_STREAM0, D3D11_QUERY_SO_OVERFLOW_PREDICATE_STREAM0,
  D3D11_QUERY_SO_STATISTICS_STREAM1, D3D11_QUERY_SO_OVERFLOW_PREDICATE_STREAM1,
  D3D11_QUERY_SO_OVERFLOW_PREDICATE_STREAM3=15,
  D3D11_SO_BUFFER_SLOT_COUNT=4, D3D11_BIND_STREAM_OUTPUT=16,
  D3D11_DEVICE_CONTEXT_IMMEDIATE=0, D3D11_SO_NO_RASTERIZED_STREAM=~0u
};
struct D3D11_QUERY_DESC { D3D11_QUERY Query; };
struct D3D11_QUERY_DATA_SO_STATISTICS { uint64_t written, needed; };
struct ID3D11Query1 {};
template<class T> struct MTLD3DQueryBase {
  D3D11_QUERY_DESC desc_{};
  virtual UINT GetDataSize()=0;
};
#define STDMETHODCALLTYPE
#include "query.inc"
using ID3D11Query=SOQuery;
using ID3D11Predicate=SOQuery;
struct ID3D11Buffer {
  unsigned so_filled=0, size=64;
  uint32_t bytes[16];
  ID3D11Buffer() { memset(bytes,0xcd,sizeof(bytes)); }
  unsigned bindFlags() { return D3D11_BIND_STREAM_OUTPUT; }
  ID3D11Buffer *buffer() { return this; }
};
struct Slots {
  struct Entry { ID3D11Buffer *Buffer; unsigned Offset,Stride; } slots[4]{};
  Entry &bind(unsigned i,Entry v,bool &changed) {
    changed=slots[i].Buffer!=v.Buffer;
    return slots[i];
  }
  void unbind(unsigned i) { slots[i]={}; }
  bool test_bound(unsigned i) { return slots[i].Buffer; }
  Entry &operator[](unsigned i) { return slots[i]; }
};
struct Context {
  struct { struct { Slots Targets; } StreamOutput; struct { Slots VertexBuffers; } InputAssembler; } state_;
  using mutex_t=std::mutex;
  mutex_t mutex;
  unsigned count=0;
  SOQuery queries[6];
  unsigned GetType() { return D3D11_DEVICE_CONTEXT_IMMEDIATE; }
  void SOResolveSRVHazard(ID3D11Buffer *) {}
  void ResolveIAHazard(ID3D11Buffer *) {}
  bool SOLayout() { return true; }
  void DrawBody(unsigned n,int,int,int) { count=n; }
  void SODraw(bool,unsigned n,int,int,int,int) { count=n; }
  ID3D11Buffer *GetResourceCommon(ID3D11Buffer *b) { return b; }
  void InitReturnPtr(ID3D11Predicate **p) { if (p) *p=nullptr; }
  HRESULT CreateQuery(const D3D11_QUERY_DESC *d,ID3D11Query **p) {
    if (!SOQuery::accepts(d->Query)) return E_INVALIDARG;
    *p=&queries[d->Query-6]; (*p)->desc_=*d;
    return S_OK;
  }
#include "context.inc"
};
static int failed;
#define CHECK(expr) do { if (!(expr)) { fprintf(stderr,"失败 %d %s\n",__LINE__,#expr); failed=1; } } while(0)
static void dump(const char *name,unsigned slot,ID3D11Buffer &b) {
  printf("%s 槽%u %u字节 ",name,slot,b.size);
  for (unsigned j=0;j<b.size;j++) printf("%02x",reinterpret_cast<uint8_t*>(b.bytes)[j]);
  puts("");
}
enum Mode { Split, Short, Reset, VS, GS, Full, Multi, Gap, Missing, Instances, Auto, Chain, Off, On };
static void run(const char *name,Mode mode) {
  Context ctx;
  SOCounts totals{};
  SOQuery *q[6]{};
  if (mode<Off) for (unsigned i=0;i<6;i++) {
    D3D11_QUERY_DESC d{6+i};
    HRESULT hr=i%2 ? ctx.CreatePredicate(&d,&q[i]) : ctx.CreateQuery(&d,&q[i]);
    if (hr || i==3 || i==5) printf("%s 建查询%u %08x\n",name,i,hr);
    if (!hr) q[i]->begin(totals);
  }
  ID3D11Buffer a,b,input,*targets[]={&a,&b};
  unsigned offsets[]={0,0},strides[]={4,8},fields=1,slots=1;
  MTL_SHADER_STREAM_OUTPUT_ELEMENT_DESC e[]={{0,0,0,0,0},{~0u,1,0,4,0},{0,2,0,8,0},{0,3,0,12,0},{0,1,1,0,0}};
  if (mode==Split || mode==Short) {
    fields=5; slots=2; offsets[0]=4; offsets[1]=8; strides[0]=20; b.size=mode==Short?20:48;
  } else if (mode==Gap) {
    fields=4; e[1].Component=5; e[2].Offset=24; e[3].Offset=28; strides[0]=32;
  } else if (mode==Multi || mode==Missing) {
    fields=2; e[1]={0,1,1,0,unsigned(mode==Multi)};
    if (mode==Multi) { slots=2; b.size=36; }
  } else if (mode==Full) a.size=44;
  else if (mode>=Off) a.size=16;
  SOCollector so{totals,e,fields,strides};
  so.prepare();
  auto bind=[&](unsigned n,ID3D11Buffer **buffers,unsigned *at) {
    ctx.SOSetTargets(n,buffers,at);
    for (unsigned i=0;i<2;i++) {
      auto buf=ctx.state_.StreamOutput.Targets[i].Buffer;
      so.slots[i]=buf ? SODestination{(uint8_t*)buf->bytes,&buf->so_filled,buf->size} : SODestination{};
    }
  };
  if (mode==Auto || mode==Chain) {
    unsigned filled=mode==Auto?20:4;
    ID3D11Buffer *src=&input;
    bind(1,&src,&filled);
    if (mode==Chain) {
      SOCounts producer{};
      SOCollector first{producer,e,1,strides}; first.prepare(); first.slots[0]=so.slots[0];
      uint32_t vs[]={1,0,1,1,1,2,1,3};
      first.vertex(vs,4,nullptr,0,1,false,false);
    }
    bind(0,nullptr,nullptr);
    auto &v=ctx.state_.InputAssembler.VertexBuffers[0];
    v={src,8,0}; ctx.DrawAuto(); CHECK(!ctx.count);
    v.Stride=4; ctx.DrawAuto(); CHECK(ctx.count==3);
  }
  bind(slots,targets,offsets);
  if (mode==GS || mode==Full) {
    uint32_t strip[]={9,0,1,1,1,2,1,3,1,4,9,50,1,51,1,52};
    so.geometry(strip,8,3);
  } else if (mode==Multi) {
    for (unsigned i=0;i<3;i++) {
      uint32_t streams[]={10,0,110+i,1,i,0,2,0,210+i};
      so.geometry(streams,3,1);
    }
  } else if (mode>=Off) {
    struct Layout { unsigned stream; unsigned RasterizedStream() { return stream; } } layout{mode==Off?~0u:0};
    struct { Layout *SOLayout; bool RasterizationEnabled; } Desc{&layout,false};
    bool PS=true,ds_enabled=false;
#include "raster.inc"
    CHECK(Desc.RasterizationEnabled==(mode==On));
    uint32_t positions[]={1,0xbf800000,1,0x40400000,1,0xbf800000};
    so.vertex(positions,3,nullptr,0,3,false,false);
  } else {
    unsigned draws=mode==Instances?2:(mode==Split || mode==Reset)?3:1;
    for (unsigned j=0;j<draws;j++) {
      if (j==2) {
        if (mode==Split) { bind(0,nullptr,nullptr); offsets[0]=offsets[1]=~0u; }
        bind(slots,targets,offsets);
      }
      unsigned n=draws==3?1:mode==VS?5:mode==Auto || mode==Chain?ctx.count:3;
      uint32_t row[30]{};
      for (unsigned i=0;i<n && i<5;i++) {
        auto v=row+i*(fields+1);
        v[0]=1;
        v[1]=mode==Auto || mode==Chain?input.bytes[i+2]+1:i;
        if (fields==5) v[5]=10+i;
        if (fields>=4) { v[3]=20+i; v[4]=30+i; }
        if (fields==2) v[2]=10+i;
      }
      if (n<=5) so.vertex(row,n,nullptr,0,mode==VS?3:1,mode==VS,false);
    }
  }
  for (unsigned i:{0u,1u,2u,4u}) if (q[i]) {
    q[i]->end(totals);
    if (i==1) {
      BOOL over=0;
      CHECK(q[i]->read(&over)==S_OK);
      printf("%s 查询1 溢出 %d\n",name,over);
    } else {
      D3D11_QUERY_DATA_SO_STATISTICS result{};
      CHECK(q[i]->read(&result)==S_OK);
      printf("%s 查询%u 写入 %llu 需要 %llu\n",name,i,(unsigned long long)result.written,(unsigned long long)result.needed);
    }
  }
  dump(name,0,a);
  if (slots==2) dump(name,1,b);
}
// D3D11.3 §14.3、§14.5。声明检查已挡住零步长，这里直接给写回段异常输入。
// 逻辑缓冲只有 4 字节，后面留一个哨兵。即使上游漏检也不应改动它。
static void bounds() {
  MTL_SHADER_STREAM_OUTPUT_ELEMENT_DESC e{0,0,0,0,0};
  uint32_t v[]={1,123};
  for (unsigned stride:{0u,4u}) for (unsigned start:{1u,4u,5u,~1u}) {
    uint32_t words[]={42,43}, filled=start;
    SOCounts totals{};
    SOCollector so{totals,&e,1,&stride};
    so.prepare();
    so.slots[0]={(uint8_t*)words,&filled,4};
    so.vertex(v,1,nullptr,0,1,false,false);
    CHECK(words[0]==42 && words[1]==43 && filled==start && !totals[0].written);
  }
}
int main() {
  bounds();
  const char *names[]={"分槽续写","短槽","同址重置","顶点带","几何带","差一个顶点","双流","大空洞","缺槽","实例","只设偏移自动","写后自动","光栅关","光栅开"};
  for (int i=0;i<=On;i++) run(names[i],Mode(i));
  return failed;
}
