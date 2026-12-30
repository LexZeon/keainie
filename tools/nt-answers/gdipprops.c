/* SPDX-License-Identifier: MIT
 * 据微软 Image::SetPropertyItem、RemovePropertyItem、GetAllPropertyItems、
 * PropertyItem、Native Image Format Metadata Queries 及 TIFF 6.0、CIPA Exif。
 * WIC 造图，GDI+ 编辑，再分别用 WIC 和 GDI+ 打开。默认问真机，--check 验底座，另加 --nested 验换页读流重入。
 * gcc -std=c11 -O1 -static gdipprops.c -lgdiplus -lwindowscodecs -lole32 -luuid -o gdipprops.exe */
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <wincodec.h>
#include <stdio.h>
#include <string.h>

typedef struct { PROPID id; ULONG length; WORD type; void *value; } Item;
#define API(name, ...) int WINAPI Gdip##name(__VA_ARGS__)
int WINAPI GdiplusStartup(ULONG_PTR *, const void *, void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
API(LoadImageFromStream, IStream *, void **);
API(SaveImageToStream, void *, IStream *, const CLSID *, const void *);
API(DisposeImage, void *);
API(ImageSelectActiveFrame, void *, const GUID *, UINT);
API(CloneImage, void *, void **);
API(GetPropertyCount, void *, UINT *);
API(GetPropertyIdList, void *, UINT, PROPID *);
API(GetPropertySize, void *, UINT *, UINT *);
API(GetPropertyItemSize, void *, PROPID, UINT *);
API(GetPropertyItem, void *, PROPID, UINT, Item *);
API(GetAllPropertyItems, void *, UINT, UINT, Item *);
API(SetPropertyItem, void *, const Item *);
API(RemovePropertyItem, void *, PROPID);
API(CreateBitmapFromScan0, int, int, int, int, BYTE *, void **);

static IWICImagingFactory *factory;
static int check, tests, failed;
static const struct { PROPID id; const char *text; } tags[] = {
    {315,"new artist"}, {274,NULL}, {36867,"2026:12:28 11:10:00"},
    {270,"landscape"}, {271,"maker"}, {272,"model"}, {305,"editor"},
    {306,"2026:12:28 13:15:17"}, {33432,"rights"}, {36868,"2026:12:28 11:11:00"}
};
enum { N = sizeof(tags)/sizeof(*tags), ALL = (1<<N)-1 };
static const char *old[] = {"old",NULL,"2020:01:02 03:04:05"};
static WORD before = 6, after = 3;

static Item expected(int i, int initial)
{
    const char *s = initial ? old[i] : tags[i].text;
    Item it = {tags[i].id, s ? (ULONG)strlen(s)+1 : 2, s ? 2 : 3,
               s ? (void *)s : initial ? &before : &after};
    return it;
}

static LPCWSTR path(int jpeg, int i, WCHAR *buf)
{
    swprintf(buf, 64, L"%ls/ifd%ls/{ushort=%lu}", jpeg ? L"/app1" : L"",
             tags[i].id >= 36867 ? L"/exif" : L"", tags[i].id);
    return buf;
}

#define DROP(p) do { if (p) IUnknown_Release((IUnknown *)(p)); } while (0)
#define OK(expr) do { HRESULT result_=(expr); if (result_ != 0) { \
    printf("line=%d status=%08lx\n",__LINE__,result_); ++failed; goto end; } } while (0)
static void verify(const char *stage, int id, int ok)
{
    ++tests;
    if (!ok) {
        if (failed < 24) printf("mismatch %s %d\n",stage,id);
        ++failed;
    }
}

static void seed(IStream *s, int jpeg, int pages)
{
    IWICBitmapEncoder *enc = NULL;
    IWICBitmapFrameEncode *f = NULL;
    IWICMetadataQueryWriter *q = NULL;
    GUID fmt = GUID_WICPixelFormat24bppBGR;
    BYTE pixels[48] = {1,2,3};
    int i, page;
    OK(IWICImagingFactory_CreateEncoder(factory, jpeg ? &GUID_ContainerFormatJpeg :
            &GUID_ContainerFormatTiff,NULL,&enc));
    OK(IWICBitmapEncoder_Initialize(enc,s,WICBitmapEncoderNoCache));
    for (page=0; page<pages; ++page) {
        OK(IWICBitmapEncoder_CreateNewFrame(enc,&f,NULL));
        OK(IWICBitmapFrameEncode_Initialize(f,NULL));
        OK(IWICBitmapFrameEncode_SetSize(f,4,4));
        OK(IWICBitmapFrameEncode_SetPixelFormat(f,&fmt));
        OK(IWICBitmapFrameEncode_GetMetadataQueryWriter(f,&q));
        for (i=0; i<(page ? 1 : 3); ++i) {
            PROPVARIANT v = {0};
            WCHAR key[64];
            if (old[i]) { v.vt = VT_LPSTR; v.pszVal = (char *)(page ? tags[i].text : old[i]); }
            else { v.vt = VT_UI2; v.uiVal = before; }
            OK(IWICMetadataQueryWriter_SetMetadataByName(q,path(jpeg,i,key),&v));
        }
        OK(IWICBitmapFrameEncode_WritePixels(f,4,12,sizeof(pixels),pixels));
        OK(IWICBitmapFrameEncode_Commit(f));
        DROP(q); q=NULL;
        DROP(f); f=NULL;
    }
    OK(IWICBitmapEncoder_Commit(enc));
end:
    DROP(q); DROP(f); DROP(enc);
}

static void inspect_stream(IStream *s, int jpeg, int mask, int initial)
{
    LARGE_INTEGER zero = {0};
    IWICBitmapDecoder *d = NULL;
    IWICBitmapFrameDecode *f = NULL;
    IWICMetadataQueryReader *q = NULL;
    int i;
    OK(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    OK(IWICImagingFactory_CreateDecoderFromStream(factory,s,NULL,WICDecodeMetadataCacheOnLoad,&d));
    OK(IWICBitmapDecoder_GetFrame(d,0,&f));
    OK(IWICBitmapFrameDecode_GetMetadataQueryReader(f,&q));
    for (i=0; i<N; ++i) {
        WCHAR key[64];
        PROPVARIANT v = {0};
        HRESULT hr = IWICMetadataQueryReader_GetMetadataByName(q,path(jpeg,i,key),&v);
        int ok = hr == WINCODEC_ERR_PROPERTYNOTFOUND;
        if (mask & (1<<i)) {
            Item it = expected(i,initial);
            ok = hr == S_OK && (it.type == 2 ? v.vt == VT_LPSTR && !strcmp(it.value,v.pszVal) :
                 v.vt == VT_UI2 && v.uiVal == *(WORD *)it.value);
        }
        if (!check) printf("wic %lu hr=%08lx vt=%u ok=%d\n",tags[i].id,hr,v.vt,ok);
        verify("wic",tags[i].id,ok);
        PropVariantClear(&v);
    }
end:
    DROP(q); DROP(f); DROP(d);
}

static int matches(Item *item, Item want, void *buf, UINT length)
{
    UINT_PTR p = (UINT_PTR)item->value, start = (UINT_PTR)buf;
    return item->id == want.id && item->length == want.length && item->type == want.type &&
           p >= start && p-start <= length && item->length <= length-(p-start) &&
           !memcmp(item->value,want.value,item->length);
}

static void inspect_image(void *im, const char *stage, int mask, int initial)
{
    UINT count=0, size=0, n=0, i, j;
    PROPID ids[128];
    union { Item align; BYTE bytes[8192]; } all, single;
    Item *items = (Item *)all.bytes;
    int rc = GdipGetPropertyCount(im,&count);
    if (!rc) rc = GdipGetPropertySize(im,&size,&n);
    if (!check) printf("%s rc=%d count=%u n=%u bytes=%u\n",stage,rc,count,n,size);
    verify("size",0,!rc && n==count && n<=128 && size>=n*sizeof(Item) && size<sizeof(all));
    if (rc || n!=count || n>128 || size<n*sizeof(Item) || size>=sizeof(all)) return;
    memset(&all,0,sizeof(all));
    all.bytes[size]=0x59;
    if (n) {
        OK(GdipGetPropertyIdList(im,count,ids));
        OK(GdipGetAllPropertyItems(im,size,count,items));
        verify("guard",0,all.bytes[size]==0x59);
    }
    for (i=0; i<N; ++i) {
        UINT len=0, listed=0, found=0;
        PROPID id=tags[i].id;
        int present=mask&(1<<i);
        rc=GdipGetPropertyItemSize(im,id,&len);
        for (j=0; j<n; ++j) {
            listed+=ids[j]==id;
            if (items[j].id==id) {
                ++found;
                if (present) verify("all",id,matches(items+j,expected(i,initial),items,size));
            }
        }
        if (!check) printf("%s %lu listed=%u found=%u size=%d/%u\n",stage,id,listed,found,rc,len);
        verify("list",id,listed==!!present && found==listed);
        if (present) {
            Item it=expected(i,initial);
            memset(&single,0,sizeof(single));
            verify(stage,id,!rc && len==sizeof(Item)+it.length && len<sizeof(single) &&
                   !GdipGetPropertyItem(im,id,len,(Item *)single.bytes) &&
                   matches((Item *)single.bytes,it,single.bytes,len));
        } else verify("absent",id,rc==19);
    }
end:
    return;
}

static void roundtrip(void *im, int jpeg, int mask)
{
    CLSID cls={0x557cf401,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
    IStream *s=NULL;
    void *again=NULL;
    LARGE_INTEGER zero={0};
    if (!jpeg) cls.Data1=0x557cf405;
    OK(CreateStreamOnHGlobal(NULL,TRUE,&s));
    OK(GdipSaveImageToStream(im,s,&cls,NULL));
    inspect_stream(s,jpeg,mask,0);
    OK(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    OK(GdipLoadImageFromStream(s,&again));
    inspect_image(again,"reopen",mask,0);
end:
    if (again) GdipDisposeImage(again);
    DROP(s);
}

static void edit(int jpeg)
{
    IStream *s=NULL;
    LARGE_INTEGER zero={0};
    void *im=NULL, *clone=NULL;
    int i, rc, begin=failed;
    OK(CreateStreamOnHGlobal(NULL,TRUE,&s));
    seed(s,jpeg,1);
    inspect_stream(s,jpeg,7,1);
    OK(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    OK(GdipLoadImageFromStream(s,&im));
    inspect_image(im,"input",7,1);
    for (i=0; i<N; ++i) {
        BYTE temp[64];
        Item it=expected(i,0);
        memcpy(temp,it.value,it.length);
        it.value=temp;
        rc=GdipSetPropertyItem(im,&it);
        memset(temp,0x55,sizeof(temp));
        if (!check) printf("set %lu rc=%d\n",it.id,rc);
        verify("set",it.id,!rc);
    }
    inspect_image(im,"edited",ALL,0);
    roundtrip(im,jpeg,ALL);
    roundtrip(im,!jpeg,ALL);
    OK(GdipCloneImage(im,&clone));
    for (i=0; i<N; i+=2) {
        rc=GdipRemovePropertyItem(im,tags[i].id);
        if (!check) printf("remove %lu rc=%d\n",tags[i].id,rc);
        verify("remove",tags[i].id,!rc);
    }
    inspect_image(im,"removed",ALL&0xaaa,0);
    roundtrip(im,jpeg,ALL&0xaaa);
    for (i=1; i<N; i+=2) verify("remove",tags[i].id,!GdipRemovePropertyItem(im,tags[i].id));
    inspect_image(im,"empty",0,0);
    roundtrip(im,jpeg,0);
    GdipDisposeImage(im);
    im=NULL;
    inspect_image(clone,"copy",ALL,0);
    roundtrip(clone,jpeg,ALL);
    if (!check) {
        Item it=expected(0,0);
        it.length=2;
        printf("unterminated=%d\n",GdipSetPropertyItem(clone,&it));
        it.id=274;
        printf("wrong-type=%d\n",GdipSetPropertyItem(clone,&it));
        printf("missing=%d\n",GdipRemovePropertyItem(clone,0x4321));
    }
end:
    if (clone) GdipDisposeImage(clone);
    if (im) GdipDisposeImage(im);
    DROP(s);
    printf("%s failed=%d\n",jpeg?"jpeg":"tiff",failed-begin);
}

/* IStream::Read 期间再查当前页属性，只在底座核对锁的范围。 */
typedef struct {
    IStream iface;
    IStream *mem;
    LONG refs;
    void *image;
    int calls, bad;
} Source;

static ULONG WINAPI add(IStream *s) { return InterlockedIncrement(&((Source *)s)->refs); }
static ULONG WINAPI release(IStream *s)
{
    return InterlockedDecrement(&((Source *)s)->refs);
}
static HRESULT WINAPI query(IStream *s, REFIID id, void **out)
{
    *out = NULL;
    if (!IsEqualIID(id,&IID_IUnknown) && !IsEqualIID(id,&IID_IStream) &&
        !IsEqualIID(id,&IID_ISequentialStream)) return E_NOINTERFACE;
    add(s);
    *out = s;
    return S_OK;
}
#define MEM(s) (((Source *)(s))->mem)
static HRESULT WINAPI get(IStream *s, void *p, ULONG n, ULONG *r)
{
    Source *src=(Source *)s;
    if (src->image) {
        UINT len=0;
        ++src->calls;
        if (GdipGetPropertyItemSize(src->image,315,&len) || len<=sizeof(Item)) ++src->bad;
    }
    return IStream_Read(MEM(s),p,n,r);
}
static HRESULT WINAPI put(IStream *s, const void *p, ULONG n, ULONG *r) { return IStream_Write(MEM(s),p,n,r); }
static HRESULT WINAPI seek(IStream *s, LARGE_INTEGER n, DWORD whence, ULARGE_INTEGER *pos)
{ return IStream_Seek(MEM(s),n,whence,pos); }
static HRESULT WINAPI resize(IStream *s, ULARGE_INTEGER n) { return IStream_SetSize(MEM(s),n); }
static HRESULT WINAPI copy(IStream *s, IStream *d, ULARGE_INTEGER n, ULARGE_INTEGER *r, ULARGE_INTEGER *w)
{ return IStream_CopyTo(MEM(s),d,n,r,w); }
static HRESULT WINAPI commit(IStream *s, DWORD flags) { return IStream_Commit(MEM(s),flags); }
static HRESULT WINAPI revert(IStream *s) { return IStream_Revert(MEM(s)); }
static HRESULT WINAPI lock(IStream *s, ULARGE_INTEGER a, ULARGE_INTEGER b, DWORD f)
{ return IStream_LockRegion(MEM(s),a,b,f); }
static HRESULT WINAPI unlock(IStream *s, ULARGE_INTEGER a, ULARGE_INTEGER b, DWORD f)
{ return IStream_UnlockRegion(MEM(s),a,b,f); }
static HRESULT WINAPI info(IStream *s, STATSTG *st, DWORD flags) { return IStream_Stat(MEM(s),st,flags); }
static HRESULT WINAPI clone(IStream *s, IStream **out) { return IStream_Clone(MEM(s),out); }

/* 目录里的方向和拍摄时间只写在第一页，作者两页各有自己的值。 */
static void pages(int nested)
{
    static IStreamVtbl vt={query,add,release,get,put,seek,resize,copy,commit,revert,lock,unlock,info,clone};
    Source src={{&vt},NULL,1,NULL,0,0};
    static const GUID page={0x7462dc86,0x6180,0x4c7e,{0x8e,0x3f,0xee,0x73,0x33,0xa7,0xa4,0x83}};
    IStream *s=NULL;
    LARGE_INTEGER zero={0};
    void *im=NULL, *copy=NULL;
    int begin=failed;
    OK(CreateStreamOnHGlobal(NULL,TRUE,&s));
    seed(s,0,2);
    OK(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    src.mem=s;
    OK(GdipLoadImageFromStream(nested ? &src.iface : s,&im));
    inspect_image(im,"first",7,1);
    if (nested) src.image=im;
    OK(GdipImageSelectActiveFrame(im,&page,1));
    inspect_image(im,"second",1,0);
    OK(GdipCloneImage(im,&copy));
    OK(GdipImageSelectActiveFrame(im,&page,0));
    inspect_image(im,"back",7,1);
    roundtrip(copy,0,1);
end:
    src.image=NULL;
    if (copy) GdipDisposeImage(copy);
    if (im) GdipDisposeImage(im);
    DROP(s);
    if (nested) {
        printf("nested=%d bad=%d refs=%ld\n",src.calls,src.bad,src.refs);
        verify("nested",0,src.calls && !src.bad && src.refs==1);
    }
    printf("pages failed=%d\n",failed-begin);
}

/* 0573 的 WIC 写入器限制字符串合计 60000 字节。只验底座不会漏项报成功，
 * 超限失败后可在新流重存。真机不假定这个限额。 */
static void retry(int jpeg)
{
    CLSID cls={0x557cf401,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
    IStream *s=NULL, *out=NULL;
    LARGE_INTEGER zero={0};
    void *im=NULL;
    char text[31000];
    Item it={315,sizeof(text),2,text};
    int rc, begin=failed;
    if (!jpeg) cls.Data1=0x557cf405;
    OK(CreateStreamOnHGlobal(NULL,TRUE,&s));
    seed(s,jpeg,1);
    OK(IStream_Seek(s,zero,STREAM_SEEK_SET,NULL));
    OK(GdipLoadImageFromStream(s,&im));
    memset(text,'a',sizeof(text)-1);
    text[sizeof(text)-1]=0;
    OK(GdipSetPropertyItem(im,&it));
    it.id=270;
    OK(GdipSetPropertyItem(im,&it));
    OK(CreateStreamOnHGlobal(NULL,TRUE,&out));
    rc=GdipSaveImageToStream(im,out,&cls,NULL);
    printf("limit jpeg=%d save=%d\n",jpeg,rc);
    verify("limit",jpeg,rc!=0);
    OK(GdipRemovePropertyItem(im,270));
    it=expected(0,1);
    OK(GdipSetPropertyItem(im,&it));
    it.length=2;
    verify("unterminated",315,!GdipSetPropertyItem(im,&it));
    it=expected(0,1);
    OK(GdipSetPropertyItem(im,&it));
    inspect_image(im,"retained",7,1);
    it=expected(0,0);
    OK(GdipSetPropertyItem(im,&it));
    OK(GdipRemovePropertyItem(im,274));
    OK(GdipRemovePropertyItem(im,36867));
    roundtrip(im,jpeg,1);
end:
    if (im) GdipDisposeImage(im);
    DROP(out); DROP(s);
    printf("retry failed=%d\n",failed-begin);
}

int main(int argc, char **argv)
{
    struct { UINT version; void *hook; BOOL thread,codecs; } start={1,NULL,FALSE,FALSE};
    ULONG_PTR token;
    check=argc>1 && !strcmp(argv[1],"--check");
    if (FAILED(CoInitialize(NULL)) || GdiplusStartup(&token,&start,NULL)) return 2;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory,NULL,CLSCTX_INPROC_SERVER,
                                &IID_IWICImagingFactory,(void **)&factory))) return 2;
    edit(1);
    edit(0);
    pages(check && argc>2 && !strcmp(argv[2],"--nested"));
    if (check) { retry(1); retry(0); }
    if (!check) {
        Item it=expected(0,0);
        void *im=NULL;
        if (!GdipCreateBitmapFromScan0(4,4,0,0x26200a,NULL,&im)) {
            printf("memory set=%d\n",GdipSetPropertyItem(im,&it));
            printf("memory remove=%d\n",GdipRemovePropertyItem(im,it.id));
            GdipDisposeImage(im);
        }
    }
    printf("checks=%d failed=%d\n",tests,failed);
    DROP(factory);
    GdiplusShutdown(token);
    CoUninitialize();
    return check && failed;
}
