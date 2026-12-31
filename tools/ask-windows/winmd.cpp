// SPDX-License-Identifier: MIT
// winmd <命名空间文件，如 Windows.Storage> <名字开头> [名字开头…]
// 把系统自带的接口元数据（System32\WinMetadata\*.winmd）照公开的 IMetaDataImport 读出来，打成 IDL 的样子：接口的号、每一格的名字和参数、
// 枚举、结构、一个系统类有哪些接口。写系统类以前先跑它，格子的先后和号都不用猜。只在真 Windows 上用。
#include <windows.h>
#include <cor.h>
#include <rometadata.h>
#include <stdio.h>
#include <string>
#pragma comment(lib, "rometadata.lib")
#pragma comment(lib, "ole32.lib")
typedef std::string S;
static IMetaDataImport2 *md;
static S narrow(const WCHAR *w) { char b[1024]; WideCharToMultiByte(CP_UTF8, 0, w, -1, b, sizeof b, 0, 0); return b; }
static S name(mdToken t, bool *value = 0)
{
    WCHAR w[512] = L"?"; ULONG n; mdToken scope;
    if (TypeFromToken(t) == mdtTypeRef) md->GetTypeRefProps(t, &scope, w, 512, &n); else if (TypeFromToken(t) == mdtTypeDef) { DWORD f; mdToken e; md->GetTypeDefProps(t, w, 512, &n, &f, &e); }
    S s = narrow(w); size_t k = s.find('`'); return k == S::npos ? s : s.substr(0, k);
}
static S type(const COR_SIGNATURE *&p, bool abi);
static S spec(mdToken t) { if (TypeFromToken(t) != mdtTypeSpec) return name(t); const COR_SIGNATURE *p; ULONG n; md->GetTypeSpecFromToken(t, &p, &n); return type(p, false); }
static S type(const COR_SIGNATURE *&p, bool abi)
{
    mdToken t; ULONG n;
    switch (CorElementType e = (CorElementType)*p++)
    {
    case ELEMENT_TYPE_VOID: return "void"; case ELEMENT_TYPE_BOOLEAN: return "boolean"; case ELEMENT_TYPE_CHAR: return "WCHAR"; case ELEMENT_TYPE_I1: return "INT8"; case ELEMENT_TYPE_U1: return "BYTE"; case ELEMENT_TYPE_I2: return "INT16"; case ELEMENT_TYPE_U2: return "UINT16";
    case ELEMENT_TYPE_I4: return "INT32"; case ELEMENT_TYPE_U4: return "UINT32"; case ELEMENT_TYPE_I8: return "INT64"; case ELEMENT_TYPE_U8: return "UINT64"; case ELEMENT_TYPE_R4: return "FLOAT"; case ELEMENT_TYPE_R8: return "DOUBLE"; case ELEMENT_TYPE_STRING: return "HSTRING"; case ELEMENT_TYPE_OBJECT: return "IInspectable *";
    case ELEMENT_TYPE_BYREF: return type(p, abi) + "*"; case ELEMENT_TYPE_SZARRAY: return type(p, abi) + "[]"; case ELEMENT_TYPE_CMOD_OPT: case ELEMENT_TYPE_CMOD_REQD: p += CorSigUncompressToken(p, &t); return type(p, abi);
    case ELEMENT_TYPE_VAR: p += CorSigUncompressData(p, &n); { char b[8]; sprintf(b, "T%lu", n); return b; }
    case ELEMENT_TYPE_VALUETYPE: p += CorSigUncompressToken(p, &t); { S s = name(t); return s == "System.Guid" ? "GUID" : s; }
    case ELEMENT_TYPE_CLASS: p += CorSigUncompressToken(p, &t); return name(t) + " *";
    case ELEMENT_TYPE_GENERICINST: { bool v = *p++ == ELEMENT_TYPE_VALUETYPE; p += CorSigUncompressToken(p, &t); p += CorSigUncompressData(p, &n); S s = name(t) + "<"; for (ULONG i = 0; i < n; i++) s += (i ? ", " : "") + type(p, false); return s + (v ? ">" : "> *"); }
    default: { char b[16]; sprintf(b, "?%x", e); return b; }
    }
}
static S guid(mdToken t)
{
    const BYTE *b; ULONG n; char s[64]; if (md->GetCustomAttributeByName(t, L"Windows.Foundation.Metadata.GuidAttribute", (const void **)&b, &n) != S_OK || n < 18) return ""; b += 2;
    sprintf(s, "%08lx-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x", *(DWORD *)b, *(WORD *)(b + 4), *(WORD *)(b + 6), b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]); return s;
}
static S text(mdToken t, const WCHAR *attribute) { const BYTE *b; ULONG n, k; if (md->GetCustomAttributeByName(t, attribute, (const void **)&b, &n) != S_OK || n < 4) return ""; b += 2; if (*b == 0xff) return ""; b += CorSigUncompressData(b, &k); return S((const char *)b, k); }
static void method(mdMethodDef m)
{
    WCHAR w[512]; ULONG n, rva, size, args, g; DWORD attr, impl; const COR_SIGNATURE *p; mdToken c; md->GetMethodProps(m, &c, w, 512, &n, &attr, &p, &size, &rva, &impl); S s = narrow(w), o = text(m, L"Windows.Foundation.Metadata.OverloadAttribute"), head = "";
    if (s == ".ctor") return; if (*p++ & IMAGE_CEE_CS_CALLCONV_GENERIC) p += CorSigUncompressData(p, &g); p += CorSigUncompressData(p, &args); S ret = type(p, true), list;
    if (!s.compare(0, 4, "get_")) head = "[propget] ", s = s.substr(4); else if (!s.compare(0, 4, "put_")) head = "[propput] ", s = s.substr(4); else if (!s.compare(0, 4, "add_")) head = "[eventadd] ", s = s.substr(4); else if (!s.compare(0, 7, "remove_")) head = "[eventremove] ", s = s.substr(7);
    if (!o.empty() && o != s) head += "[overload(\"" + s + "\")] ", s = o;
    for (ULONG i = 0; i < args; i++)
    {
        S t = type(p, true); mdParamDef d; WCHAR a[256] = L"a"; ULONG q; DWORD f = 0, cp; const void *v; ULONG cv; if (md->GetParamForMethodIndex(m, i + 1, &d) == S_OK) md->GetParamProps(d, 0, &q, a, 256, &n, &f, &cp, &v, &cv);
        S an = narrow(a); bool out = f & pdOut; size_t k = t.find("[]"); if (k != S::npos) { bool by = t.back() == '*' && k + 2 < t.size(); t = t.substr(0, k); t = by ? "[out] UINT32 *" + an + "_size, [out, size_is(, *" + an + "_size)] " + t + " **" : S("[in] UINT32 ") + an + "_size, [" + (out ? "out" : "in") + ", size_is(" + an + "_size)] " + t + " *"; } else t = (out ? "[out] " : "[in] ") + t + (t.back() == '*' ? "" : " ");
        list += (list.empty() ? "" : ", ") + t + an;
    }
    if (ret != "void") { size_t k = ret.find("[]"); if (k != S::npos) ret = "[out] UINT32 *result_size, [out, retval, size_is(, *result_size)] " + ret.substr(0, k) + " **result"; else ret = "[out, retval] " + ret + (ret.back() == '*' ? "*" : " *") + "result"; list += (list.empty() ? "" : ", ") + ret; }
    printf("    %sHRESULT %s(%s);\n", head.c_str(), s.c_str(), list.c_str());
}
static void one(mdTypeDef t)
{
    WCHAR w[512]; ULONG n; DWORD f; mdToken base; md->GetTypeDefProps(t, w, 512, &n, &f, &base); S me = narrow(w), b = base && base != mdTypeRefNil && base != mdTypeDefNil ? name(base) : "";
    HCORENUM e = 0; if (IsTdInterface(f) || b == "System.MulticastDelegate")
    {
        printf("[uuid(%s)] %s %s", guid(t).c_str(), IsTdInterface(f) ? "interface" : "delegate", me.c_str()); S x = text(t, L"Windows.Foundation.Metadata.ExclusiveToAttribute"); if (!x.empty()) printf(" /* %s */", x.c_str());
        mdInterfaceImpl i; S r; while (md->EnumInterfaceImpls(&e, t, &i, 1, &n) == S_OK) { mdToken c, k; md->GetInterfaceImplProps(i, &c, &k); r += (r.empty() ? " requires " : ", ") + spec(k); } md->CloseEnum(e); e = 0; printf("%s\n{\n", r.c_str());
        mdMethodDef m; while (md->EnumMethods(&e, t, &m, 1, &n) == S_OK) method(m); md->CloseEnum(e); printf("}\n");
    }
    else if (b == "System.Enum" || b == "System.ValueType")
    {
        printf("%s %s {", b == "System.Enum" ? "enum" : "struct", me.c_str()); mdFieldDef d; while (md->EnumFields(&e, t, &d, 1, &n) == S_OK)
        { mdToken c; DWORD at, cp; const COR_SIGNATURE *p; ULONG np, nv; const void *v = 0; WCHAR a[256]; md->GetFieldProps(d, &c, a, 256, &n, &at, &p, &np, &cp, &v, &nv); if (b == "System.Enum") { if (v) printf(" %s = %d,", narrow(a).c_str(), *(int *)v); } else { p++; printf(" %s %s;", type(p, true).c_str(), narrow(a).c_str()); } } md->CloseEnum(e); printf(" }\n");
    }
    else
    {
        printf("runtimeclass %s {", me.c_str()); mdInterfaceImpl i; while (md->EnumInterfaceImpls(&e, t, &i, 1, &n) == S_OK) { mdToken c, k; md->GetInterfaceImplProps(i, &c, &k); const void *v; printf("%s %s;", md->GetCustomAttributeByName(i, L"Windows.Foundation.Metadata.DefaultAttribute", &v, &n) == S_OK ? " [default]" : "", spec(k).c_str()); } md->CloseEnum(e); e = 0;
        mdCustomAttribute a; while (md->EnumCustomAttributes(&e, t, 0, &a, 1, &n) == S_OK)
        {
            mdToken o, k, c; const BYTE *v; ULONG nv, len; md->GetCustomAttributeProps(a, &o, &k, (const void **)&v, &nv); if (TypeFromToken(k) == mdtMemberRef) { const COR_SIGNATURE *p; md->GetMemberRefProps(k, &c, 0, 0, &n, &p, &len); } else { DWORD x, y; const COR_SIGNATURE *p; ULONG r; md->GetMethodProps(k, &c, 0, 0, &n, &x, &p, &len, &r, &y); }
            S an = name(c); const char *s = an == "Windows.Foundation.Metadata.StaticAttribute" ? "static" : an == "Windows.Foundation.Metadata.ActivatableAttribute" ? "activatable" : an == "Windows.Foundation.Metadata.MarshalingBehaviorAttribute" ? "marshaling" : an == "Windows.Foundation.Metadata.ThreadingAttribute" ? "threading" : 0; if (!s) continue; v += 2; if (*s == 'm' || *s == 't') { printf(" %s %d;", s, *(int *)v); continue; }
            if (*v < 0x80 && nv > 8 && v[1] == 'W') { v += CorSigUncompressData(v, &len); printf(" %s %s;", s, S((const char *)v, len).c_str()); } else printf(" %s;", s);
        } md->CloseEnum(e); printf(" }\n");
    }
}
int main(int argc, char **argv)
{
    IMetaDataDispenserEx *d = 0; HRESULT hr = MetaDataGetDispenser(CLSID_CorMetaDataDispenser, IID_IMetaDataDispenserEx, (void **)&d); WCHAR path[MAX_PATH]; if (argc < 3) return 0; swprintf(path, MAX_PATH, L"C:\\Windows\\System32\\WinMetadata\\%hs.winmd", argv[1]);
    if (FAILED(hr) || FAILED(hr = d->OpenScope(path, ofRead, IID_IMetaDataImport2, (IUnknown **)&md))) { printf("%08lx %s\n", hr, argv[1]); return 0; }
    HCORENUM e = 0; mdTypeDef t; ULONG n; while (md->EnumTypeDefs(&e, &t, 1, &n) == S_OK) { S s = name(t); for (int i = 2; i < argc; i++) { size_t k = strlen(argv[i]); bool exact = argv[i][k - 1] == '!'; if (exact ? s == S(argv[i], k - 1) : !s.compare(0, k, argv[i])) { one(t); break; } } } return 0;
}
