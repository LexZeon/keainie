/* SPDX-License-Identifier: MIT
 * 微软 Windows Commands「certutil」的 -hashfile、-encode、-decode、-encodehex、-decodehex。
 * 只处理文件。摘要交给 BCrypt，Base64 交给 Crypt32，不打开证书库。 */
#include "common.h"
#include <bcrypt.h>
#include <wincrypt.h>

/* 微软 BCryptOpenAlgorithmProvider、BCryptCreateHash、BCryptHashData、BCryptFinishHash。
 * 每次只读 64 KiB，摘要长度从提供程序取。 */
static DWORD digest(HANDLE file, const WCHAR *name, const WCHAR *path)
{
    static const WCHAR *const algorithms[] = {
        BCRYPT_MD5_ALGORITHM, BCRYPT_SHA1_ALGORITHM, BCRYPT_SHA256_ALGORITHM,
        BCRYPT_SHA384_ALGORITHM, BCRYPT_SHA512_ALGORITHM
    };
    const WCHAR *alg = NULL;
    for (size_t i = 0; i < ARRAYSIZE(algorithms); i++)
        if (same(name, algorithms[i])) alg = algorithms[i];
    if (!alg) return ERROR_INVALID_PARAMETER;
    BCRYPT_ALG_HANDLE provider = NULL;
    BCRYPT_HASH_HANDLE hash = NULL;
    BYTE block[65536], result[64];
    DWORD size, n, err = ERROR_NOT_SUPPORTED;
    if (BCryptOpenAlgorithmProvider(&provider, alg, NULL, 0)) return err;
    if (BCryptGetProperty(provider, BCRYPT_HASH_LENGTH, (BYTE *)&size, sizeof(size), &n, 0) ||
        !size || size > sizeof(result) ||
        BCryptCreateHash(provider, &hash, NULL, 0, NULL, 0, 0)) goto done;
    for (;;) {
        if (!ReadFile(file, block, sizeof(block), &n, NULL)) { err = GetLastError(); goto done; }
        if (!n) break;
        if (BCryptHashData(hash, block, n, 0)) goto done;
    }
    if (BCryptFinishHash(hash, result, size, 0)) goto done;
    WCHAR hex[129];
    const WCHAR *digits = L"0123456789abcdef";
    for (DWORD i = 0; i < size; i++) {
        hex[2*i] = digits[result[i] >> 4];
        hex[2*i+1] = digits[result[i] & 15];
    }
    hex[2*size] = 0;
    err = put(alg) && put(L" ") && put(path) && put(L"\r\n") && put(hex) && put(L"\r\n")
        ? ERROR_SUCCESS : ERROR_WRITE_FAULT;
done:
    if (hash) BCryptDestroyHash(hash);
    BCryptCloseAlgorithmProvider(provider, 0);
    return err;
}

/* 微软 CryptBinaryToStringA、CryptStringToBinaryA 和 Key Vault「Certificate scenarios」。
 * 用带证书首尾行的 Base64。先转换成功再建目标；输入只共享读，-f 也不能截掉输入。
 * 首版编解码只收 64 MiB 以内的文件，给 32 位进程留出空间。 */
static DWORD convert(HANDLE file, const WCHAR *dest, BOOL encode, DWORD type, BOOL force)
{
    LARGE_INTEGER size;
    if (!GetFileSizeEx(file, &size)) return GetLastError();
    if (size.QuadPart < 0 || size.QuadPart > 64*1024*1024) return ERROR_FILE_TOO_LARGE;
    DWORD len = size.LowPart, n = 0, count = 0, err = ERROR_SUCCESS;
    BYTE *input = malloc(len+1), *data = NULL;
    if (!input) return ERROR_OUTOFMEMORY;
    if (!ReadFile(file, input, len, &n, NULL)) { err = GetLastError(); goto done; }
    if (len != n) { err = ERROR_HANDLE_EOF; goto done; }
    input[len] = 0;
    if (!encode && (!len || memchr(input, 0, len))) { err = ERROR_INVALID_DATA; goto done; }
    if (!encode && type == CRYPT_STRING_HEX) {
        /* CRYPT_STRING_HEX 的字节间可有空白。底座的 Crypt32 只接收连写的整字节。 */
        DWORD digits = 0;
        for (DWORD i = 0; i < len; i++) {
            if (strchr(" \r\n\t", input[i])) {
                if (digits & 1) { err = ERROR_INVALID_DATA; goto done; }
                continue;
            }
            if (!strchr("0123456789abcdefABCDEF", input[i])) { err = ERROR_INVALID_DATA; goto done; }
            input[digits++] = input[i];
        }
        if (!digits || (digits & 1)) { err = ERROR_INVALID_DATA; goto done; }
        len = digits;
        input[len] = 0;
    }
    for (int pass = 0; pass < 2; pass++) {
        BOOL ok = encode
            ? CryptBinaryToStringA(input, len, type, (char *)data, &count)
            : CryptStringToBinaryA((char *)input, len, type, data, &count, NULL, NULL);
        if (!ok) { err = GetLastError(); goto done; }
        if (!pass) {
            /* CryptBinaryToStringA 的空输入也会写一对换行，给末行和终止符留余量。 */
            if (encode) count += 8;
            data = calloc((size_t)count + 1, 1);
            if (!data) { err = ERROR_OUTOFMEMORY; goto done; }
        }
    }
    if (encode) count = (DWORD)strlen((char *)data);
    HANDLE out = CreateFileW(dest, GENERIC_WRITE, 0, NULL, force ? CREATE_ALWAYS : CREATE_NEW,
                             FILE_ATTRIBUTE_NORMAL, NULL);
    if (out == INVALID_HANDLE_VALUE) { err = GetLastError(); goto done; }
    if (!bytes(out, data, count)) err = ERROR_WRITE_FAULT;
    if (!CloseHandle(out) && !err) err = GetLastError();
done:
    free(input);
    free(data);
    return err;
}

int wmain(int argc, WCHAR **argv)
{
    BOOL force = FALSE;
    DWORD flags = 0;
    int n = 0;
    for (int i = 1; i < argc; i++) {
        if (same(argv[i], L"-f")) force = TRUE;
        else if (same(argv[i], L"-nocrlf")) flags |= CRYPT_STRING_NOCRLF;
        else if (same(argv[i], L"-nocr")) flags |= CRYPT_STRING_NOCR;
        else argv[++n] = argv[i];
    }
    if (n == 1 && (same(argv[1], L"-?") || same(argv[1], L"/?")))
        return !put(L"certutil -hashfile <file> MD5|SHA1|SHA256|SHA384|SHA512\r\n"
                    L"certutil [-f] -encode|-decode <in> <out>\r\n"
                    L"certutil [-f] [-nocr|-nocrlf] -encodehex <in> <out> 12\r\n"
                    L"certutil [-f] -decodehex <in> <out> 4|12\r\n");
    BOOL hash = n == 3 && same(argv[1], L"-hashfile") && !force;
    BOOL encode = FALSE;
    DWORD type = 0;
    if (n == 4 && same(argv[1], L"-encodehex") && same(argv[4], L"12") &&
        flags != (CRYPT_STRING_NOCRLF | CRYPT_STRING_NOCR)) {
        encode = TRUE;
        type = CRYPT_STRING_HEXRAW | flags;
    } else if (flags) {
        report(ERROR_INVALID_PARAMETER, NULL);
        return 1;
    } else if (n == 4 && same(argv[1], L"-decodehex") && (same(argv[4], L"4") || same(argv[4], L"12"))) {
        /* 微软 CryptStringToBinaryA。这里的 Crypt32 读取 12 会失败，
         * 无分隔符的十六进制串也是 4 能读的格式。 */
        type = CRYPT_STRING_HEX;
    } else if (n == 3 && same(argv[1], L"-encode")) {
        encode = TRUE;
        type = CRYPT_STRING_BASE64HEADER;
    } else if (n == 3 && same(argv[1], L"-decode")) type = CRYPT_STRING_BASE64_ANY;
    else if (!hash) {
        report(ERROR_INVALID_PARAMETER, NULL);
        return 1;
    }
    HANDLE file = CreateFileW(argv[2], GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING,
                              FILE_FLAG_SEQUENTIAL_SCAN, NULL);
    if (file == INVALID_HANDLE_VALUE) { report(GetLastError(), argv[2]); return 1; }
    DWORD err = hash ? digest(file, argv[3], argv[2]) : convert(file, argv[3], encode, type, force);
    CloseHandle(file);
    if (err) report(err, argv[3]);
    return !!err;
}
