# SPDX-License-Identifier: MIT
# 用法见 docs/research/d3drefl.md。宿主 clang 没有 PE 消毒器，按函数边界取打过补丁的
# Wine 源码编成本机测试程序。输出含 LGPL 源码，只放临时目录，不提交。
from pathlib import Path
import sys

wine = Path(sys.argv[1])
shader = wine / 'libs/vkd3d/libs/vkd3d-shader'
compiler = wine / 'dlls/d3dcompiler_43'


def part(file, first, last):
    text = file.read_text()
    begin = text.index(first)
    end = text.index(last, begin) if last else len(text)
    print(text[begin:end])


print(r'''
#include <assert.h>
#include <stdbool.h>
#include <stdlib.h>
typedef unsigned char BYTE;
typedef unsigned int UINT, DWORD;
typedef int HRESULT, BOOL;
typedef size_t SIZE_T;
#include "dxbc-test.h"
#define WINAPI
#define STATIC_ASSERT(x) _Static_assert(x, #x)
#define VKD3D_ASSERT assert
#define TRUE 1
#define FALSE 0
#define E_FAIL -1
#define E_OUTOFMEMORY -2
#define D3DERR_INVALIDCALL -3
#define SUCCEEDED(x) ((x)>=0)
#define TRACE(...)
#define WARN(...)
#define ARRAY_SIZE(a) (sizeof(a)/sizeof(*(a)))
#define MAKE_TAG(a,b,c,d) ((a)|((b)<<8)|((c)<<16)|((d)<<24))
#define VKD3D_DXBC_HEADER_SIZE DXBC_HEADER_SIZE
#define vkd3d_calloc calloc
#define vkd3d_realloc realloc
#define vkd3d_free free
#define max(a,b) ((a)>(b)?(a):(b))
#define align(a,b) (((a)+(b)-1)&~((size_t)(b)-1))
#define vkd3d_make_u16(a,b) ((uint16_t)((a)|((b)<<8)))
#define vkd3d_make_u32(a,b) ((uint32_t)(a)|((uint32_t)(b)<<16))
#define vkd3d_bound_range(a,b,c) ((a)<=(c) && (b)<=(c)-(a))
#define vkd3d_shader_error(...)
enum vkd3d_md5_variant { VKD3D_MD5_DXBC };
enum { VKD3D_ERROR_INVALID_ARGUMENT=-1, VKD3D_ERROR_OUT_OF_MEMORY=-2,
       VKD3D_OK=0, VKD3D_SHADER_PARSE_DXBC_IGNORE_CHECKSUM=1 };
struct vkd3d_shader_message_context;
struct vkd3d_shader_location { const char *source_name; };
struct vkd3d_shader_code { const void *code; size_t size; };
typedef struct { size_t size; BYTE bytes[]; } ID3DBlob;
#define ID3D10Blob ID3DBlob
#define ID3D10Blob_GetBufferPointer(b) ((b)->bytes)
#define vkd3d_shader_free_shader_code(b) free((void *)(b)->code)
static HRESULT D3DCreateBlob(size_t size, ID3DBlob **out)
{
    *out = malloc(sizeof(**out)+size);
    if (!*out) return E_OUTOFMEMORY;
    (*out)->size = size;
    return 0;
}
''')
for line in (compiler/'d3dcompiler_private.h').read_text().splitlines():
    if line.startswith(('#define TAG_', '#define DXBC_HEADER_SIZE')):
        print(line)
for name in ['D3DCOMPILER_STRIP_FLAGS', 'D3D_BLOB_PART']:
    header = (wine/'include/d3dcompiler.h').read_text()
    start = header.index('typedef enum '+name)
    print(header[start:header.index(';', start)+1])
part(wine/'libs/vkd3d/include/vkd3d_shader.h', 'struct vkd3d_shader_dxbc_section_desc\n{', '/**\n * A mask selecting')
part(shader/'vkd3d_shader_private.h', 'struct vkd3d_bytecode_buffer\n{', 'uint32_t vkd3d_parse_integer')
part(shader.parent/'vkd3d-common/memory.c', 'bool vkd3d_array_reserve(', '\n}\n')
print('}')
part(shader/'checksum.c', '#define DXBC_CHECKSUM_BLOCK_SIZE', None)
part(shader/'vkd3d_shader_main.c', 'size_t bytecode_align(', 'struct shader_dump_data')
part(shader/'dxbc.c', '#define DXBC_CHECKSUM_SKIP_BYTE_COUNT', 'void dxbc_writer_init')
part(shader/'dxbc.c', 'int vkd3d_shader_serialize_dxbc(', 'int dxbc_writer_write')
part(shader/'dxbc.c', 'static bool require_space(', 'static int for_each_dxbc_section')
print('#define vkd3d_shader_parse_dxbc(d,f,o,m) parse_dxbc(d,NULL,NULL,f,o)')
part(compiler/'blob.c', '#define TAG_ISG1', 'HRESULT WINAPI D3DReadFileToBlob')
# 两个签名读取器同名，分开编进同一个翻译单元。
print(r'''
#define ERR(...)
#define E_INVALIDARG -4
#define S_OK 0
#define vkd3d_strdup strdup
#define ascii_strcasecmp strcasecmp
enum vkd3d_shader_sysval_semantic { VKD3D_SHADER_SV_NONE, VKD3D_SHADER_SV_TARGET,
    VKD3D_SHADER_SV_DEPTH, VKD3D_SHADER_SV_COVERAGE, VKD3D_SHADER_SV_DEPTH_GREATER_EQUAL,
    VKD3D_SHADER_SV_DEPTH_LESS_EQUAL, VKD3D_SHADER_SV_STENCIL_REF };
enum vkd3d_shader_component_type { VKD3D_SHADER_COMPONENT_FLOAT=3 };
enum vkd3d_shader_minimum_precision { VKD3D_SHADER_MINIMUM_PRECISION_NONE };
enum vkd3d_shader_interpolation_mode { VKD3DSIM_NONE };
enum wined3d_sysval_semantic { dummy_sysval };
enum wined3d_component_type { dummy_component };
''')
part(shader/'vkd3d_shader_private.h', 'struct signature_element\n{', 'static inline bool vsir_sysval')
part(shader/'vkd3d_shader_main.c', 'void shader_signature_cleanup(', 'int vkd3d_shader_parse_input_signature')
part(shader/'dxbc.c', 'static enum vkd3d_shader_sysval_semantic map_fragment', 'static int isgn_handler')
wined3d = wine/'dlls/wined3d'
part(wined3d/'wined3d_private.h', 'struct wined3d_shader_signature_element\n{', '#define WINED3D_SM1_VS')
print('''#define shader_parse_signature wine_signature
#define shader_get_string wine_string
#define skip_dword_unknown wine_skip
#define require_space wine_space''')
part(wined3d/'shader_sm4.c', 'static unsigned int read_dword(const char **ptr)\n{', 'static HRESULT shader_dxbc_process_section')
print('''#undef shader_parse_signature''')
print(r'''
static unsigned total, cuts, flips, inner, checks;

static void check(ID3DBlob *b, int raw)
{
    BYTE old[16];
    if (!b) return;
    if (!raw) {
        if (b->size < 32 || word(b->bytes+24) != b->size) exit(3);
        memcpy(old,b->bytes+4,16);
        seal(b->bytes,b->size);
        if (memcmp(old,b->bytes+4,16)) exit(4);
        checks++;
    }
    free(b);
}

static void ask(BYTE *p, UINT n, UINT index)
{
    ID3DBlob *b = NULL;
    struct vkd3d_shader_dxbc_desc desc;
    UINT part = index % 13;
    if (!parse_dxbc(&(struct vkd3d_shader_code){p,n},NULL,NULL,0,&desc)) {
        for (UINT i=0; i<desc.section_count; i++) {
            const struct vkd3d_shader_dxbc_section_desc *sec=&desc.sections[i];
            if (!part_mask(sec->tag)) continue;
            struct shader_signature sig={0};
            struct wined3d_shader_signature w={0};
            if (!shader_parse_signature(sec,NULL,&sig)) shader_signature_cleanup(&sig);
            if (!wine_signature(sec->tag,sec->data.code,sec->data.size,&w)) free(w.elements);
        }
        vkd3d_shader_free_dxbc(&desc);
    }
    D3DGetBlobPart(p,n,part,0,&b);
    check(b,part >= 5);
    b = NULL;
    D3DStripShader(p,n,index & 31,&b);
    check(b,0);
    b = NULL;
    D3DSetBlobPart(p,n,10,0,"abc",3,&b);
    check(b,0);
}

static int run(const char *name, BYTE *p, UINT n)
{
    BYTE *q = malloc(n);
    if (!q) return 0;
    memcpy(q,p,n);
    seal(q,n);
    if (memcmp(q,p,n) || word(p+28) > (n-32)/4) return 0;
    for (UINT i=0; i<13; i++) ask(q,n,i);
    for (UINT i=0; i<n; i++) {
        BYTE *cut = malloc(i ? i : 1);
        if (!cut) return 0;
        memcpy(cut,p,i);
        // 原样截一次，再修总长和校验码，让段表也有机会读到。
        ask(cut,i,i);
        if (i>=28) put(cut+24,i);
        seal(cut,i);
        ask(cut,i,i);
        free(cut);
        cuts++;
        memcpy(q,p,n);
        q[i] ^= 255;
        ask(q,n,i);
        if (i>=4 && i<20) {
            ID3DBlob *b=NULL;
            if (SUCCEEDED(D3DStripShader(q,n,0,&b))) return 0;
        }
        seal(q,n);
        ask(q,n,i);
        flips++;
    }
    for (UINT i=0; i<word(p+28); i++) {
        UINT off=word(p+32+4*i);
        if (off > n-8 || off < 36+4*i || word(p+off+4)>n-off-8) return 0;
        for (UINT j=0; j<word(p+off+4); j++) {
            UINT len=off+8+j;
            BYTE *cut=malloc(len);
            if (!cut) return 0;
            memcpy(cut,p,len);
            put(cut+24,len);
            put(cut+28,i+1);
            put(cut+off+4,j);
            seal(cut,len);
            ask(cut,len,j);
            free(cut);
            inner++;
        }
    }
    free(q);
    total++;
    return 1;
}
int main(int argc,char **argv)
{
    if (argc<2) return 2;
    for (int i=1; i<argc; i++) if (!replay(argv[i],run)) return 2;
    printf("原样=%u 截断=%u 翻转=%u 段内截断=%u 输出校验=%u\n",total,cuts,flips,inner,checks);
}
''')
