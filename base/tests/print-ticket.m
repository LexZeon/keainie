// SPDX-License-Identifier: LGPL-2.1-or-later
// Print Schema Framework、Apple NSXMLDocument。用内存流、两张假纸、XML 事件替身跑转换函数。
// 这里不加载 Wine，不验证 XmlLite、COM 登记或真实驱动。
#import <Foundation/Foundation.h>
#include <wchar.h>
typedef int HRESULT,INT,EDefaultDevmodeType,EPrintTicketScope,XmlNodeType;
typedef unsigned int UINT,DWORD,ULONG;
typedef unsigned short WORD;
typedef wchar_t WCHAR;
typedef void *BSTR;
typedef NSMutableData IStream;
typedef struct {int x,y;} POINT;
typedef struct {
    WORD dmSize,dmDriverExtra;
    DWORD dmFields;
    int dmPaperSize,dmOrientation,dmCopies,dmColor,dmDuplex,dmPaperWidth,dmPaperLength;
    WCHAR dmFormName[32];
} DEVMODEW;
struct prn_provider {WCHAR *name;int hprn;};
typedef struct prn_provider *HPTPROVIDER;
enum { S_OK, S_FALSE, S_PT_NO_CONFLICT, E_FAIL=-1,E_HANDLE=-2,E_INVALIDARG=-3,E_OUTOFMEMORY=-4,
       STG_E_WRITEFAULT=-5,E_PRINTTICKET_FORMAT=-6 };
enum { DM_ORIENTATION=1,DM_PAPERSIZE=2,DM_COPIES=256,DM_COLOR=2048,DM_DUPLEX=4096,DM_FORMNAME=65536 };
enum { DC_PAPERS,DC_PAPERSIZE,DC_DUPLEX,DC_COLORDEVICE,DC_COPIES };
enum { XmlNodeType_Element,XmlNodeType_EndElement,XmlNodeType_Text,XmlNodeType_CDATA };
#define WINAPI
#define TRUE 1
#define FALSE 0
#define ARRAY_SIZE(x) (sizeof(x)/sizeof(*x))
#define FAILED(x) ((x)<0)
#define SUCCEEDED(x) ((x)>=0)
#define kPTJobScope 2
#define is_valid_provider(h) ((h)!=NULL)
/* 真 Windows print/merged 与 print2d/mode。模拟可切换颜色和双面的驱动，以及固定输出的驱动。 */
#define DocumentPropertiesW(a,h,n,d,b,m) fake_defaults(h,n,d,b)
static int fake_defaults(int h,const WCHAR *name,DEVMODEW *d,const DEVMODEW *in){
    if(in){
        *d=*in;
        if(h==2){d->dmColor=2;d->dmDuplex=1;}
        return 1;
    }
    *d=(DEVMODEW){sizeof(*d),0,0,1,1,1,2,1,2159,2794};
    return 1;
}
static int DeviceCapabilitiesW(const WCHAR *name,void *port,int cap,WCHAR *out,void *in){
    WORD ids[]={1,9};
    POINT sizes[]={{2159,2794},{2100,2970}};
    if(out && cap==DC_PAPERS)memcpy(out,ids,sizeof(ids));
    if(out && cap==DC_PAPERSIZE)memcpy(out,sizes,sizeof(sizes));
    return cap==DC_COPIES?99:2;
}
static int IStream_Write(NSMutableData *data,const char *s,int n,ULONG *written){
    [data appendBytes:s length:n];*written=n;return 0;
}
@interface TicketReader:NSObject
@property NSMutableArray *events;
@property NSInteger pos;
@property NSString *attr;
@end
@implementation TicketReader
@end
typedef TicketReader IXmlReader;
#define CreateXmlReader(id,out,p) ((void)(r=[TicketReader new]),S_OK)
#define IXmlReader_SetProperty(r,k,v) S_OK
#define IXmlReader_SetInput(r,x) parse_xml(r,s)
#define IXmlReader_Release(r) ((void)0)
static void visit(TicketReader *r,NSXMLNode *node,int depth){
    if(node.kind==NSXMLElementKind){
        [r.events addObject:@[node,@(depth),@(XmlNodeType_Element)]];
        for(NSXMLNode *child in node.children)visit(r,child,depth+1);
        if(node.childCount)[r.events addObject:@[node,@(depth),@(XmlNodeType_EndElement)]];
    }else if(node.kind==NSXMLTextKind)[r.events addObject:@[node,@(depth),@(XmlNodeType_Text)]];
}
static int parse_xml(TicketReader *r,NSData *data){
    NSXMLDocument *doc=[[NSXMLDocument alloc] initWithData:data options:NSXMLNodeLoadExternalEntitiesNever error:nil];
    if(!doc)return E_FAIL;
    r.events=[NSMutableArray array];r.pos=-1;
    visit(r,doc.rootElement,0);
    return S_OK;
}
static int IXmlReader_Read(TicketReader *r,int *type){
    r.pos++;
    if(r.pos>=r.events.count)return S_FALSE;
    *type=[r.events[r.pos][2] intValue];return S_OK;
}
static const WCHAR *ticket_wide(NSString *s){
    static WCHAR buf[4][256];static int i;
    WCHAR *p=buf[i++%4];
    NSUInteger n=MIN(255,s.length);
    for(NSUInteger j=0;j<n;j++)p[j]=[s characterAtIndex:j];
    p[n]=0;return p;
}
#define NODE(r) ((NSXMLElement *)r.events[r.pos][0])
#define IXmlReader_GetDepth(r,d) (*(d)=[r.events[r.pos][1] intValue])
#define IXmlReader_IsEmptyElement(r) (!NODE(r).childCount)
#define IXmlReader_GetNamespaceUri(r,u,n) (*(u)=ticket_wide(NODE(r).URI),S_OK)
#define IXmlReader_GetLocalName(r,u,n) (*(u)=ticket_wide(NODE(r).localName),S_OK)
#define IXmlReader_GetValue(r,u,n) (*(u)=ticket_wide(r.attr?:NODE(r).stringValue),S_OK)
#define IXmlReader_MoveToElement(r) (r.attr=nil)
static int IXmlReader_MoveToAttributeByName(TicketReader *r,const WCHAR *key,void *ns){
    r.attr=[NODE(r) attributeForName:!wcscmp(key,L"name")?@"name":@"version"].stringValue;
    return r.attr?S_OK:S_FALSE;
}
#include "schema-test.h"
int main(void){@autoreleasepool{
    struct prn_provider h={L"",1};
    int cases=0;
    for(int p=1;p<=9;p+=8)for(int o=1;o<=2;o++)for(int n=1;n<=3;n+=2)
    for(int c=1;c<=2;c++)for(int d=1;d<=3;d++)@autoreleasepool{
        DEVMODEW dm={sizeof(dm),0,0xffff,p,o,n,c,d},*out=NULL;
        NSMutableData *s=[NSMutableData data];
        ULONG size=0;
        if(PTConvertDevModeToPrintTicket(&h,sizeof(dm),&dm,2,s))return 1;
        if(PTConvertPrintTicketToDevMode(&h,s,0,2,&size,&out,NULL) || !out || size!=sizeof(dm))return 2;
        if(out->dmPaperSize!=p||out->dmOrientation!=o||out->dmCopies!=n||out->dmColor!=c||out->dmDuplex!=d)return 3;
        free(out);cases++;
    }
    NSMutableData *caps=[NSMutableData data],*s=[NSMutableData data];
    const char root[]="<psf:PrintTicket" XMLNS "</psf:PrintTicket>";
    [s appendBytes:root length:sizeof(root)-1];
    if(PTGetPrintCapabilities(&h,s,caps,NULL))return 4;
    NSXMLDocument *doc=[[NSXMLDocument alloc] initWithData:caps options:NSXMLNodeLoadExternalEntitiesNever error:nil];
    if(![doc.rootElement.localName isEqualToString:@"PrintCapabilities"] || doc.rootElement.childCount!=5)return 5;
    [s setData:[@"<bad/>" dataUsingEncoding:NSUTF8StringEncoding]];
    if(PTGetPrintCapabilities(&h,s,caps,NULL)!=E_PRINTTICKET_FORMAT)return 6;
    DEVMODEW dm={sizeof(dm),0,0xffff,9,2,3,1,3},*out=NULL;
    ULONG size=123;
    if(PTConvertPrintTicketToDevMode(&h,s,0,2,&size,&out,NULL)!=E_OUTOFMEMORY || out || size)return 7;
    h.hprn=2;
    s=[NSMutableData data];
    if(PTConvertDevModeToPrintTicket(&h,sizeof(dm),&dm,2,s) ||
       PTConvertPrintTicketToDevMode(&h,s,0,2,&size,&out,NULL) || !out)return 8;
    if(out->dmPaperSize!=9 || out->dmOrientation!=2 || out->dmCopies!=3 || out->dmColor!=2 || out->dmDuplex!=1)return 9;
    printf("roundtrip=%d capabilities=5 bad_root=rejected fixed=%d,%d,%d,%d,%d\n",cases,
           out->dmPaperSize,out->dmOrientation,out->dmCopies,out->dmColor,out->dmDuplex);
    free(out);
    return 0;
}}
