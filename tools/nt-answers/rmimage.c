// SPDX-License-Identifier: MIT
// 据微软 LoadLibraryW、FreeLibrary。给 rmfiles.c 的 images 题一份只供装卸的 DLL。
// gcc -shared -O1 -static rmimage.c -o rmimage.dll
__declspec(dllexport) int probe(void)
{
    return 1;
}
