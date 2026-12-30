// SPDX-License-Identifier: MIT
/* 借 Unity 自带的 mono（开源）问 File.Exists：不存在的文件答没有吗。monoexist.exe <mono 的 dll> <Managed 夹> */
#include <windows.h>
#include <stdio.h>
#include <intrin.h>
#define F(r, n, ...) typedef r (*T_##n)(__VA_ARGS__); static T_##n n
F(void, mono_set_assemblies_path, const char *); F(void *, mono_jit_init, const char *); F(void *, mono_get_corlib, void); F(void *, mono_class_from_name, void *, const char *, const char *); F(void *, mono_class_get_method_from_name, void *, const char *, int); F(void *, mono_runtime_invoke, void *, void *, void **, void **); F(void *, mono_string_new, void *, const char *); F(void *, mono_object_unbox, void *);
int main(int c, char **v) {
    SetDllDirectoryA(0); HMODULE m = LoadLibraryA(v[1]); if (!m) { printf("load %lu\n", GetLastError()); return 1; }
#define G(n) n = (T_##n)GetProcAddress(m, #n)
    G(mono_set_assemblies_path); G(mono_jit_init); G(mono_get_corlib); G(mono_class_from_name); G(mono_class_get_method_from_name); G(mono_runtime_invoke); G(mono_string_new); G(mono_object_unbox);
    mono_set_assemblies_path(v[2]); void *d = mono_jit_init("t"); void *k = mono_class_from_name(mono_get_corlib(), "System.IO", "File"), *e = mono_class_get_method_from_name(k, "Exists", 1), *dk = mono_class_from_name(mono_get_corlib(), "System.IO", "Directory"), *de = mono_class_get_method_from_name(dk, "Exists", 1), *mk = mono_class_from_name(mono_get_corlib(), "System.Runtime.InteropServices", "Marshal"), *le = mono_class_get_method_from_name(mk, "GetLastWin32Error", 0);
    const char *p[] = { "C:\\nothing-here.txt", "C:\\nothing-here.txt", "C:\\nodir\\x.txt", "C:\\windows\\win.ini", "C:\\windows", "C:\\nothing-here.txt", "Z:\\nothing.bin" };
    for (int i = 0; i < 7; i++) { void *a[1] = { mono_string_new(d, p[i]) }, *x = 0; void *r = mono_runtime_invoke(e, 0, a, &x), *r2 = mono_runtime_invoke(de, 0, a, 0), *r3 = mono_runtime_invoke(le, 0, 0, 0); printf("%-24s File.Exists %d Directory.Exists %d last error %d%s\n", p[i], *(char *)mono_object_unbox(r), *(char *)mono_object_unbox(r2), *(int *)mono_object_unbox(r3), x ? " threw" : "");
        WIN32_FILE_ATTRIBUTE_DATA q; SetLastError(77); BOOL b = GetFileAttributesExA(p[i], 0, &q); printf("%24s GetFileAttributesEx %d error %lu\n", "", b, GetLastError()); fflush(stdout); }
    puts("-- put 2 into gs:[68] by hand, ask again"); for (int i = 0; i < 4; i++) { void *a[1] = { mono_string_new(d, p[i]) }; __writegsdword(0x68, 2); void *r = mono_runtime_invoke(e, 0, a, 0), *r3 = mono_runtime_invoke(le, 0, 0, 0); printf("%-24s File.Exists %d last error %d\n", p[i], *(char *)mono_object_unbox(r), *(int *)mono_object_unbox(r3)); }
    fflush(stdout); __writegsdword(0x68, 0); ExitProcess(0);
}
