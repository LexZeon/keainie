/* SPDX-License-Identifier: MIT
 * 微软 BITMAPINFOHEADER、StretchDIBits、SetDIBitsToDevice、EnumEnhMetaFile。
 * 只用内存 DC。GDI+ 编一张红上蓝下的图，查录制时头、压缩流和扫描范围。
 * MinGW-w64 -std=c11 -O1 -static -lgdiplus -lole32 -lgdi32 */
#define COBJMACROS
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#include <stdio.h>

int WINAPI GdiplusStartup(ULONG_PTR *,const void *,void *);
void WINAPI GdiplusShutdown(ULONG_PTR);
int WINAPI GdipCreateBitmapFromScan0(int,int,int,int,BYTE *,void **);
int WINAPI GdipDisposeImage(void *);
int WINAPI GdipSaveImageToStream(void *,IStream *,const CLSID *,const void *);
enum { W=5100,H=6600 };
static FILE *logfile;
static const BYTE *source;
static DWORD size;

static int CALLBACK visit(HDC dc,HANDLETABLE *table,const ENHMETARECORD *record,int count,LPARAM param)
{
    (void)dc;
    const BYTE *p=(const BYTE *)record;
    DWORD n=record->nSize;
    if(record->iType==EMR_STRETCHDIBITS || record->iType==EMR_SETDIBITSTODEVICE){
        /* [MS-EMF] 两种记录从 xSrc 到 iUsageSrc 的偏移相同。 */
        DWORD fields[11];
        if(n<76)return 0;
        memcpy(fields,p+32,sizeof(fields));
        fprintf(logfile," type=%lu src=%ld,%ld,%ld,%ld bytes=%lu",record->iType,
                (LONG)fields[0],(LONG)fields[1],(LONG)fields[2],(LONG)fields[3],fields[7]);
        if(record->iType==EMR_SETDIBITSTODEVICE)fprintf(logfile," scans=%lu,%lu",fields[9],fields[10]);
        if(fields[4]<=n-sizeof(BITMAPINFOHEADER)){
            BITMAPINFOHEADER h;
            memcpy(&h,p+fields[4],sizeof(h));
            fprintf(logfile," image=%ld,%ld,%u,%lu,%lu",h.biWidth,h.biHeight,h.biBitCount,h.biCompression,h.biSizeImage);
        }
        fprintf(logfile," same=%d",fields[7]>=size && fields[6]<=n && fields[7]<=n-fields[6] && !memcmp(p+fields[6],source,size));
    }else if(record->iType!=EMR_SETSTRETCHBLTMODE)return 1;
    return PlayEnhMetaFileRecord((HDC)param,table,record,count);
}

static int sample(HDC dc,int png,int kind,int emit)
{
    BITMAPINFO info={0};
    BITMAPINFOHEADER *b=&info.bmiHeader;
    b->biSize=sizeof(*b);b->biWidth=W;b->biHeight=H;b->biPlanes=1;
    b->biCompression=png?BI_PNG:BI_JPEG;b->biSizeImage=size;
    HDC rec=CreateEnhMetaFileW(dc,NULL,NULL,NULL);
    if(!rec)return 0;
    fprintf(logfile,"Photo/%d_%d",png,kind);
    for(int j=0;j<2;j++){
        HDC out=j?rec:dc;
        if(!j)PatBlt(dc,0,0,8,8,WHITENESS);
        SetStretchBltMode(out,COLORONCOLOR);
        SetLastError(0xdeadbeef);
        int lines=kind<2?StretchDIBits(out,0,0,8,8,7,kind?0:H-16,16,16,source,&info,DIB_RGB_COLORS,SRCCOPY):
            SetDIBitsToDevice(out,0,0,8,8,7,kind==2?H-8:0,0,H,source,&info,DIB_RGB_COLORS);
        fprintf(logfile," %s=%d/%08lx",j?"record":"direct",lines,GetLastError());
        if(!j)fprintf(logfile," rgb=%06lx",GetPixel(dc,4,4));
    }
    HENHMETAFILE emf=CloseEnhMetaFile(rec);
    if(!emf)return 0;
    PatBlt(dc,0,0,8,8,WHITENESS);
    int played=EnumEnhMetaFile(NULL,emf,visit,dc,NULL);
    fprintf(logfile," play=%d rgb=%06lx\n",played,GetPixel(dc,4,4));
    int ok=1;
    if(emit){
        UINT n=GetEnhMetaFileBits(emf,0,NULL);
        BYTE *bytes=n?malloc(n):NULL;
        ok=bytes && GetEnhMetaFileBits(emf,n,bytes)==n && fwrite(&n,4,1,stdout)==1 && fwrite(bytes,1,n,stdout)==n;
        free(bytes);
    }
    DeleteEnhMetaFile(emf);
    return ok;
}

static int picture(HDC dc,int png,int emit)
{
    CLSID cls={0x557cf401,0x1a04,0x11d3,{0x9a,0x73,0,0,0xf8,0x1e,0xf3,0x2e}};
    if(png)cls.Data1=0x557cf406;
    IStream *stream=NULL;
    HGLOBAL mem=NULL;
    STATSTG stat;
    void *bitmap=NULL;
    DWORD *pixels=malloc(W*H*4);
    int ok=0;
    if(!pixels)return 0;
    for(int k=0;k<W*H;k++)pixels[k]=k<W*H/2?0xffff0000:0xff0000ff;
    if(GdipCreateBitmapFromScan0(W,H,4*W,0x26200a,(BYTE *)pixels,&bitmap) ||
       FAILED(CreateStreamOnHGlobal(NULL,TRUE,&stream)) || GdipSaveImageToStream(bitmap,stream,&cls,NULL) ||
       FAILED(IStream_Stat(stream,&stat,STATFLAG_NONAME)) || stat.cbSize.HighPart || !(size=stat.cbSize.LowPart) ||
       FAILED(GetHGlobalFromStream(stream,&mem)) || GlobalSize(mem)<size || !(source=GlobalLock(mem)))goto done;
    ok=1;
    for(int k=0;k<(emit?3:4);k++)if(!sample(dc,png,k,emit))ok=0;
    GlobalUnlock(mem);
done:
    if(stream)IStream_Release(stream);
    if(bitmap)GdipDisposeImage(bitmap);
    free(pixels);
    return ok;
}

int main(int argc,char **argv)
{
    int emit=argc==2 && !strcmp(argv[1],"--emit");
    logfile=emit?stderr:stdout;
    if(emit && _setmode(_fileno(stdout),_O_BINARY)<0)return 1;
    ULONG_PTR token;
    struct { UINT version; void *callback; BOOL background,codecs; } input={1,NULL,FALSE,FALSE};
    if(GdiplusStartup(&token,&input,NULL))return 1;
    HDC dc=CreateCompatibleDC(NULL);
    HBITMAP bitmap=CreateBitmap(8,8,1,32,NULL);
    HGDIOBJ old=dc && bitmap?SelectObject(dc,bitmap):NULL;
    int ok=old && picture(dc,0,emit) && picture(dc,1,emit);
    if(old)SelectObject(dc,old);
    if(bitmap)DeleteObject(bitmap);
    if(dc)DeleteDC(dc);
    GdiplusShutdown(token);
    return !ok;
}
