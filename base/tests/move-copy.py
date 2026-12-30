# SPDX-License-Identifier: LGPL-2.1-or-later
"""据 ADR 0294 和 keep.c，从本地打过补丁的 Wine 取函数。只在题里指定哪一步失败。"""
from pathlib import Path

source = Path("wine/src/dlls/kernelbase/file.c").read_text()


def function(signature, source=source):
    start = source.index(signature)
    print(source[start:source.index("\n}", start) + 2])


print(r'''
#include <stdio.h>
#include <stddef.h>
#include "winerror.h"
#include "ntstatus.h"
#define WIN32_NO_STATUS
#include "windef.h"
#include "winbase.h"
#include "winternl.h"
#include "winioctl.h"
#define TRACE(...)
#define FIXME(...)
#define WARN(...)
#define add_boot_rename_entry(a,b,c) FALSE
static BOOL set_ntstatus(NTSTATUS status)
{
    if (status) SetLastError(RtlNtStatusToDosError(status));
    return !status;
}
enum trial { normal, readonly, exists, replace, before, during, read_error, write_error,
             short_write, cannot_delete, last_swap, empty, direct_read, copy2_read, alias, linked, modified,
             shrink_out, no_progress, deny_readonly, replaced_before, self, overwrite, move_alias,
             move_continue, move_cancel, move_stop, move_quiet, move_last, move_source_swap,
             move_target_swap, move_deny, move_short, move_error, move_ansi, quiet_cancel, cancel_changed,
             restored_before_open,
             msg_read, msg_write, msg_zero, msg_short, msg_flag, msg_quiet, msg_partial,
             late_alias, late_alias2, late_move, unknown_src, unknown_dst, unknown_alias, no_truncate,
             appeared, held_target, shorter, zero_over, protected_hidden, protected_ro, exclusive, cancel_check, cancel_create,
             alias_at_open, alias_copy2, alias_progress, alias_move, swapped_target, missing_id,
             missing_writer_id, cannot_shorten, keep_links,
             sync_move, sync_empty, sync_over, sync_fault, sync_full, sync_ansi, sync_ro, sync_cancel,
             sync_stop, sync_read, sync_write, sync_delete, sync_swap, sync_dest, sync_access,
             edit_source, edit_dest, edit_middle, edit_tail, edit_flush, verify_open, verify_id,
             verify_source, verify_dest, verify_short, verify_seek, verify_late, verify_rename,
             verify_same, verify_one, verify_exact };
static enum trial trial;
static BOOL cancel;

static BOOL needs_flush(void)
{
    return (trial >= sync_move && trial <= sync_access) || trial == edit_flush;
}

static unsigned reads, writes, changes, denials;
static unsigned flushes, deletes, attributes, wrong_order;
static WCHAR src[] = L"from.bin", dst[] = L"to.bin", saved[] = L"saved.bin";
static char data[131079];

static BOOL put(const WCHAR *path, const char *p, DWORD size)
{
    DWORD n;
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    BOOL ok = WriteFile(h, p, size, &n, NULL) && n == size;
    return CloseHandle(h) && ok;
}

static void swap_source(void)
{
    if (MoveFileW(src, saved) && put(src, "new", 3) &&
        SetFileAttributesW(src, FILE_ATTRIBUTE_READONLY)) ++changes;
}

/* 只让第一次改名答跨卷，换稿在真文件上做。删除前最后一步换稿也不能删到新稿。 */
static NTSTATUS set_file(HANDLE h, IO_STATUS_BLOCK *io, void *info, ULONG len, FILE_INFORMATION_CLASS cls)
{
    if (cls == FileRenameInformation)
    {
        if (trial == before || trial == replaced_before || trial == restored_before_open) swap_source();
        return STATUS_NOT_SAME_DEVICE;
    }
    if (cls == FileDispositionInformationEx || cls == FileDispositionInformation)
    {
        ++deletes;
        if (needs_flush() && trial != sync_cancel && flushes != 1) ++wrong_order;
        if (trial == sync_delete) { ++denials; return STATUS_ACCESS_DENIED; }
        if (trial == cannot_delete || trial == deny_readonly || trial == move_deny) { ++denials; return STATUS_ACCESS_DENIED; }
        if (trial == last_swap && !changes) swap_source();
    }
    if (cls == FileBasicInformation) ++attributes;
    return NtSetInformationFile(h, io, info, len, cls);
}

/* 真机 basic_nomtime_then_write 和微软 SetFileTime。另一把句柄只写三个字节，
 * 写回原时间，保证比较长度和最后写入时间都看不出变化。 */
static void edit(const WCHAR *name, DWORD offset, BOOL restore)
{
    HANDLE h = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
    FILETIME time, check;
    /* 读回开头后才改这一段的题，故意放一个不同的时间，避免依赖卷的时钟粒度。 */
    const FILETIME other = {12345678, 30000000};
    DWORD n;
    if (h == INVALID_HANDLE_VALUE) return;
    if (GetFileTime(h, NULL, NULL, &time) && SetFilePointer(h, offset, NULL, FILE_BEGIN) == offset &&
        WriteFile(h, trial == verify_same ? data + offset : "new", 3, &n, NULL) && n == 3 &&
        SetFileTime(h, NULL, NULL, restore ? &time : &other) && GetFileTime(h, NULL, NULL, &check) &&
        !CompareFileTime(&check, restore ? &time : &other)) ++changes;
    CloseHandle(h);
}

static HANDLE verifier;
static inline BOOL rewind_part(HANDLE h, LARGE_INTEGER pos, LARGE_INTEGER *result, DWORD how)
{
    if (trial == verify_seek) { ++denials; SetLastError(ERROR_SEEK); return FALSE; }
    return SetFilePointerEx(h, pos, result, how);
}

static BOOL read_part(HANDLE h, void *p, DWORD size, DWORD *n, OVERLAPPED *ov)
{
    if (++reads == 2)
    {
        if (trial == during) swap_source();
        if (trial == sync_read || trial == read_error || trial == direct_read || trial == copy2_read ||
            trial == move_error || trial == msg_read)
        {
            SetLastError(ERROR_READ_FAULT);
            return FALSE;
        }
    }
    /* 在最后一块已交给库以后，另一个句柄改源稿开头，或者截短目标。 */
    if (reads == 4 && (trial == modified || trial == shrink_out))
    {
        HANDLE other = CreateFileW(trial == modified ? src : dst, GENERIC_WRITE, 7,
                                   NULL, OPEN_EXISTING, 0, NULL);
        if (other != INVALID_HANDLE_VALUE)
        {
            DWORD done;
            FILETIME stamp = {12345678, 30000000};
            if (trial == shrink_out ? SetEndOfFile(other) :
                WriteFile(other, "new", 3, &done, NULL) && done == 3 && SetFileTime(other, NULL, NULL, &stamp))
                ++changes;
            CloseHandle(other);
        }
    }
    /* 回读打开以后才让一头报错，和复制时真正的读错分开。 */
    if (verifier != INVALID_HANDLE_VALUE &&
        ((trial == verify_source && h != verifier) || (trial == verify_dest && h == verifier)))
    {
        ++denials;
        SetLastError(ERROR_READ_FAULT);
        return FALSE;
    }
    if (trial == verify_short && h == verifier && !denials && size > 1) { ++denials; --size; }
    BOOL ok = ReadFile(h, p, size, n, ov);
    if (ok && h == verifier && !changes)
    {
        if (trial == verify_late) edit(dst, 0, FALSE);
        if (trial == verify_rename && MoveFileW(dst, saved) && put(dst, "new", 3)) ++changes;
    }
    return ok;
}

static BOOL write_part(HANDLE h, const void *p, DWORD size, DWORD *n, OVERLAPPED *ov)
{
    ++writes;
    if (writes == 2)
    {
        if (trial == quiet_cancel || trial == msg_flag) cancel = TRUE;
        if (trial == sync_write || trial == write_error || trial == msg_write || trial == msg_quiet || trial == msg_partial)
        {
            SetLastError(ERROR_DISK_FULL);
            return FALSE;
        }
        if (trial == no_progress || trial == msg_zero) { *n = 0; return TRUE; }
    }
    if (size > 4096 && (trial == short_write || trial == move_short || trial == msg_short ||
                        trial == msg_partial || trial == msg_flag)) size = 4096;
    return WriteFile(h, p, size, n, ov);
}
/* 微软 FILE_ID_INFO。读到新稿，第一次核对源名也看到新稿，再把旧稿放回。
 * 两次按名查都能对上，但改名和读用的是两份普通文件，不能清空已有目标。 */
static HANDLE input, output;
/* 微软 MoveFileWithProgressW 的 MOVEFILE_WRITE_THROUGH、FlushFileBuffers，真机
 * NtFlushBuffersFile/read_only。只在刷盘时换名，另测刷盘报设备错、盘满和真只读句柄。
 * 写完属性后用同一把写句柄刷，成功后才核对两头和删源，空文件也算。 */
static inline BOOL flush_part(HANDLE h)
{
    LARGE_INTEGER size;
    ++flushes;
    if (h != output || deletes || attributes != 1 || !GetFileSizeEx(h, &size) ||
        size.QuadPart != (trial == sync_empty ? 0 : sizeof(data))) ++wrong_order;
    if (trial == sync_fault || trial == sync_full)
    {
        SetLastError(trial == sync_full ? ERROR_DISK_FULL : ERROR_IO_DEVICE);
        return FALSE;
    }
    if (trial == sync_access) return FlushFileBuffers(input);
    if (trial == edit_flush) edit(dst, 0, TRUE);
    if (trial == sync_swap) swap_source();
    if (trial == sync_dest && MoveFileW(dst, saved) && put(dst, "new", 3)) ++changes;
    return FlushFileBuffers(h);
}
static HANDLE open_part(const WCHAR *name, DWORD access, DWORD share, SECURITY_ATTRIBUTES *sa,
                        DWORD how, DWORD flags, HANDLE template_file)
{
    if (trial == restored_before_open && changes == 1 && (flags & FILE_FLAG_OPEN_REPARSE_POINT) &&
        !wcscmp(name, src) && MoveFileW(src, L"new.bin") && MoveFileW(saved, src)) ++changes;
    /* 微软 CreateFileW、CreateHardLinkW。用真文件模拟打开前一刻的换名，
     * 或先看到空位，到创建时另一个程序已经存了新稿。 */
    BOOL target = !wcscmp(name, dst) && (access & GENERIC_WRITE);
    if (target && !changes && (trial == late_alias || trial == late_alias2 || trial == late_move)
        && MoveFileW(dst, saved) && CreateHardLinkW(dst, src, NULL)) ++changes;
    if (target && !changes && trial == appeared && (how == CREATE_NEW || how == CREATE_ALWAYS)
        && put(dst, "new", 3)) ++changes;
    /* 微软 CreateFileW、FILE_ID_INFO。第一次查名后、写打开前，新添的源文件硬链接
     * 和替换旧目标的独立新稿都不能被盖掉。 */
    if (target && !changes && trial >= alias_at_open && trial <= alias_move &&
        CreateHardLinkW(dst, src, NULL)) ++changes;
    if (target && !changes && trial == swapped_target &&
        MoveFileW(dst, saved) && put(dst, "new", 3)) ++changes;
    BOOL checking = !wcscmp(name, dst) && (access & GENERIC_READ);
    if (checking && trial == verify_open) { ++denials; SetLastError(ERROR_ACCESS_DENIED); return INVALID_HANDLE_VALUE; }
    HANDLE h = CreateFileW(name, access, share, sa, how, flags, template_file);
    if (checking) verifier = h;
    if (!wcscmp(name, src) && (access & GENERIC_READ)) input = h;
    if (target) output = h;
    if (target && trial == cancel_create && how == CREATE_NEW) ++changes;
    if (trial == cancel_create && !wcscmp(name, dst) && how == OPEN_EXISTING && h == INVALID_HANDLE_VALUE)
        cancel = TRUE;
    return h;
}

/* 微软 FILE_ID_INFO。查不到身份与查到两份不同文件须分开。
 * 查到后换上源件的另一名，检查清空和写是否还在同一把句柄上。 */
static BOOL query_part(HANDLE h, FILE_INFO_BY_HANDLE_CLASS cls, void *buf, DWORD len)
{
    if (cls == FileIdInfo)
    {
        if (trial == cancel_check && h == input) cancel = TRUE;
        if ((trial == unknown_src && h == input) || (trial == unknown_dst && h != input) ||
            trial == unknown_alias)
        {
            ++denials;
            SetLastError(ERROR_NOT_SUPPORTED);
            return FALSE;
        }
        if ((trial == verify_id && h == verifier) || trial == missing_id || (trial == missing_writer_id && h == output))
        {
            ++denials;
            SetLastError(ERROR_ACCESS_DENIED);
            return FALSE;
        }
        if (trial == held_target && h == output && !changes &&
            MoveFileW(dst, saved) && CreateHardLinkW(dst, src, NULL)) ++changes;
    }
    return GetFileInformationByHandleEx(h, cls, buf, len);
}

static inline BOOL truncate_part(HANDLE h)
{
    if (trial == no_truncate || trial == cannot_shorten)
    {
        ++denials;
        SetLastError(trial == no_truncate ? ERROR_ACCESS_DENIED : ERROR_USER_MAPPED_FILE);
        return FALSE;
    }
    return SetEndOfFile(h);
}
#define GetFileInformationByHandleEx query_part
#define SetEndOfFile truncate_part
#define CreateFileW open_part
#define NtSetInformationFile set_file
#define SetFilePointerEx rewind_part
#define ReadFile read_part
#define WriteFile write_part
#define FlushFileBuffers flush_part
#define CopyFileExW test_copy
#define CopyFile2 test_copy2
#define MoveFileWithProgressW test_move
#define MoveFileWithProgressA test_move_ansi
''')
function("static BOOL query_same_file(")
function("static BOOL is_same_file(")
function("static BOOL copy_name_matches(")
function("static BOOL move_source_matches(")
function("static BOOL move_data_matches(")
function("static void finish_copy_move(")
function("static void cancel_copy(")
print(source[source.index("struct copy2_progress\n{"):source.index("static BOOL copy_file(")])
function("static BOOL copy_file(")
function("HRESULT WINAPI CopyFile2(")
function("BOOL WINAPI CopyFileExW(")
function("BOOL WINAPI DECLSPEC_HOTPATCH MoveFileWithProgressW(")
function("WCHAR *FILE_name_AtoW(", Path("wine/src/dlls/kernel32/file.c").read_text())
function("BOOL WINAPI MoveFileWithProgressA(", Path("wine/src/dlls/kernel32/path.c").read_text())
print(r'''
#undef SetFilePointerEx
#undef ReadFile
#undef WriteFile
#undef FlushFileBuffers
#undef CreateFileW
#undef GetFileInformationByHandleEx
#undef SetEndOfFile

/* 据 keep.windows-2025.txt 828～833 核对正文、只读和两边名字。 */
static int contents(const WCHAR *path)
{
    static char buf[sizeof(data) + 1];
    DWORD n;
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? -1 : -2;
    BOOL ok = ReadFile(h, buf, sizeof(buf), &n, NULL);
    if (!CloseHandle(h) || !ok) return -2;
    if (n == 3 && !memcmp(buf, "new", 3)) return 3;
    if (n == sizeof(data) && !memcmp(buf, "new", 3) && !memcmp(buf + 3, data + 3, n - 3)) return -3;
    if (n == sizeof(data) && (trial == edit_middle || trial == edit_tail))
    {
        unsigned at = trial == edit_middle ? 65535 : sizeof(data) - 3;
        if (!memcmp(buf, data, at) && !memcmp(buf + at, "new", 3) &&
            !memcmp(buf + at + 3, data + at + 3, n - at - 3)) return -3;
    }
    if (n > sizeof(data) || memcmp(buf, data, n)) return -2;
    return n;
}

/* 微软 MoveFileWithProgressW、CopyProgressRoutine。改名答跨卷后才进入回调。
 * 读、写和删除都走原接口。换目标时核对新稿，不能按名字直接删。 */
static unsigned starts, chunks, bad;
static LONGLONG last;
static DWORD CALLBACK progress(LARGE_INTEGER total, LARGE_INTEGER done, LARGE_INTEGER stream,
                               LARGE_INTEGER part, DWORD number, DWORD reason, HANDLE in, HANDLE out, void *arg)
{
    if (arg != &trial || total.QuadPart != sizeof(data) || stream.QuadPart != total.QuadPart ||
        part.QuadPart != done.QuadPart || number != 1 || GetFileType(in) != FILE_TYPE_DISK ||
        GetFileType(out) != FILE_TYPE_DISK) ++bad;
    if (reason == CALLBACK_STREAM_SWITCH)
    {
        if (starts++ || done.QuadPart || chunks) ++bad;
        /* 再借一次线程的转换缓冲区，不能冲掉移动的源名。 */
        if (trial == move_ansi && !FILE_name_AtoW("other", FALSE)) ++bad;
        return trial == move_quiet || trial == quiet_cancel ? PROGRESS_QUIET : PROGRESS_CONTINUE;
    }
    if (reason != CALLBACK_CHUNK_FINISHED || !starts || done.QuadPart <= last ||
        done.QuadPart > total.QuadPart) ++bad;
    last = done.QuadPart;
    ++chunks;
    if (last == total.QuadPart)
    {
        if (trial == edit_source) edit(src, 0, TRUE);
        if (trial == edit_dest || trial == verify_same) edit(dst, 0, TRUE);
        if (trial == edit_middle) edit(dst, 65535, TRUE);
        if (trial == edit_tail) edit(dst, sizeof(data) - 3, TRUE);
    }
    if (trial == cancel_changed)
    {
        HANDLE other = CreateFileW(dst, GENERIC_WRITE, 7, NULL, OPEN_EXISTING, 0, NULL);
        if (other != INVALID_HANDLE_VALUE)
        {
            DWORD n;
            if (WriteFile(other, "new", 3, &n, NULL) && n == 3 && SetEndOfFile(other)) ++changes;
            CloseHandle(other);
        }
        return PROGRESS_CANCEL;
    }
    if (trial == move_source_swap && chunks == 1) swap_source();
    if (trial == move_target_swap && MoveFileW(dst, saved) && put(dst, "new", 3)) ++changes;
    if (trial == sync_cancel || trial == move_cancel || trial == move_deny || trial == move_target_swap ||
        (trial == move_last && last == total.QuadPart)) return PROGRESS_CANCEL;
    return trial == move_stop || trial == sync_stop ? PROGRESS_STOP : PROGRESS_CONTINUE;
}

/* 微软 COPYFILE2_MESSAGE.Error。第二次读写失败时按实际写进的字节计数，
 * 不能把短写当成一块已完，也不能把回调里的 LastError 当成本次失败原因。 */
static unsigned errors, finishes;
static COPYFILE2_MESSAGE_ACTION CALLBACK message(const COPYFILE2_MESSAGE *m, void *arg)
{
    if (trial == late_alias2 || trial == no_truncate)
    {
        if (arg != &trial || m->Type != COPYFILE2_CALLBACK_ERROR ||
            m->Info.Error.CopyPhase != COPYFILE2_PHASE_PREPARE_DEST ||
            m->Info.Error.hrFailure != HRESULT_FROM_WIN32(trial == late_alias2 ?
                ERROR_SHARING_VIOLATION : ERROR_ACCESS_DENIED) ||
            m->Info.Error.uliTotalBytesTransferred.QuadPart || m->Info.Error.uliTotalFileSize.QuadPart != sizeof(data))
            ++bad;
        ++errors;
        SetLastError(1234);
        return COPYFILE2_PROGRESS_CONTINUE;
    }
    BOOL partial = trial == msg_partial;
    DWORD error = trial == msg_read ? ERROR_READ_FAULT : trial == msg_zero ? ERROR_WRITE_FAULT : ERROR_DISK_FULL;
    ULONGLONG written = partial ? 4096 : 65536;
    if (arg != &trial) ++bad;
    switch (m->Type)
    {
    case COPYFILE2_CALLBACK_STREAM_STARTED:
        ++starts;
        if (trial == msg_quiet || trial == msg_flag) return COPYFILE2_PROGRESS_QUIET;
        break;
    case COPYFILE2_CALLBACK_CHUNK_FINISHED:
        if (m->Info.ChunkFinished.uliChunkNumber.QuadPart != chunks++) ++bad;
        last += m->Info.ChunkFinished.uliChunkSize.QuadPart;
        if (m->Info.ChunkFinished.uliTotalBytesTransferred.QuadPart != (ULONGLONG)last) ++bad;
        break;
    case COPYFILE2_CALLBACK_STREAM_FINISHED: ++finishes; break;
    case COPYFILE2_CALLBACK_ERROR:
        ++errors;
        if (m->Info.Error.CopyPhase != (trial == msg_read ? COPYFILE2_PHASE_READ_SOURCE : COPYFILE2_PHASE_WRITE_DESTINATION) ||
            m->Info.Error.hrFailure != HRESULT_FROM_WIN32(error) || m->Info.Error.dwStreamNumber != 1 ||
            m->Info.Error.uliChunkNumber.QuadPart != (partial ? 0 : 1) ||
            m->Info.Error.uliStreamSize.QuadPart != sizeof(data) || m->Info.Error.uliTotalFileSize.QuadPart != sizeof(data) ||
            m->Info.Error.uliStreamBytesTransferred.QuadPart != written ||
            m->Info.Error.uliTotalBytesTransferred.QuadPart != written) ++bad;
        break;
    case COPYFILE2_CALLBACK_CHUNK_STARTED: break;
    default: ++bad;
    }
    SetLastError(1234);
    return COPYFILE2_PROGRESS_CONTINUE;
}

static BOOL one(void)
{
    const int size = trial == empty || trial == zero_over || trial == sync_empty ? 0 : trial == shorter ? 17 :
                     trial == verify_one ? 1 : trial == verify_exact ? 65536 : sizeof(data);
    DWORD flags = MOVEFILE_COPY_ALLOWED;
    if (needs_flush()) flags |= MOVEFILE_WRITE_THROUGH;
    if (trial == sync_over || trial == sync_full) flags |= MOVEFILE_REPLACE_EXISTING;
    if (trial == late_move || trial == alias_move || trial == replace || trial == replaced_before ||
        trial == move_alias || trial == restored_before_open)
        flags |= MOVEFILE_REPLACE_EXISTING;
    const BOOL moving = trial >= move_continue && trial <= cancel_changed;
    const BOOL messaging = trial >= msg_read && trial <= msg_partial;
    BOOL ok, pass;
    HRESULT hr = S_OK;
    DWORD error;
    errors = finishes = 0;
    flushes = deletes = attributes = wrong_order = 0;
    reads = writes = changes = denials = starts = chunks = bad = 0;
    last = 0;
    cancel = FALSE;
    verifier = input = output = INVALID_HANDLE_VALUE;
    BOOL long_target = trial == shorter || trial == zero_over || trial == swapped_target;
    if (long_target && !put(dst, data, sizeof(data))) return FALSE;
    if (((trial >= late_alias && trial <= cancel_check && !long_target && trial != appeared && trial != unknown_alias) ||
         trial == missing_writer_id || trial == cannot_shorten || trial == keep_links) && !put(dst, "new", 3))
        return FALSE;
    if (trial == keep_links && !CreateHardLinkW(saved, dst, NULL)) return FALSE;
    if (trial == protected_hidden && !SetFileAttributesW(dst, FILE_ATTRIBUTE_HIDDEN)) return FALSE;
    if (trial == protected_ro && !SetFileAttributesW(dst, FILE_ATTRIBUTE_READONLY)) return FALSE;
    if (!put(src, data, size) ||
        ((trial == readonly || trial == deny_readonly || trial == sync_ro) && !SetFileAttributesW(src, FILE_ATTRIBUTE_READONLY)) ||
        ((trial == sync_over || trial == sync_full) && !put(dst, "new", 3)) ||
        (trial == linked && !CreateHardLinkW(saved, src, NULL)) ||
        ((trial == alias || trial == move_alias || trial == unknown_alias || trial == missing_id) &&
         !CreateHardLinkW(dst, src, NULL)) ||
        ((trial == exists || trial == replace || trial == replaced_before || trial == overwrite) &&
         !put(dst, "new", 3)) || (trial == restored_before_open && !put(dst, data, size))) return FALSE;
    if (trial >= edit_source)
        ok = test_move(src, dst, trial <= edit_tail || trial == verify_same || trial == verify_rename ?
                       progress : NULL, &trial, flags);
    else if (trial == sync_ansi) ok = test_move_ansi("from.bin", "to.bin", progress, &trial, flags);
    else if (trial >= sync_move)
        ok = test_move(src, dst, trial == sync_cancel || trial == sync_stop || trial == sync_dest ?
                       progress : NULL, &trial, flags);
    else if (trial == self) ok = test_copy(src, src, NULL, NULL, NULL, 0);
    else if (trial == direct_read || trial == alias || trial == overwrite) ok = test_copy(src, dst, NULL, NULL, NULL, 0);
    else if (trial == copy2_read || trial == alias_copy2)
    {
        hr = test_copy2(src, dst, NULL);
        ok = SUCCEEDED(hr);
    }
    else if (trial == cancel_check || trial == cancel_create)
        ok = test_copy(src, dst, NULL, NULL, &cancel, 0);
    else if (trial == late_move || trial == alias_move) ok = test_move(src, dst, NULL, NULL, flags);
    else if (trial >= late_alias && trial != late_alias2 && trial != no_truncate)
        ok = test_copy(src, dst, trial == held_target || trial == alias_progress ? progress : NULL, &trial, NULL,
                       trial == exclusive ? COPY_FILE_FAIL_IF_EXISTS : 0);
    else if (messaging || trial == late_alias2 || trial == no_truncate)
    {
        COPYFILE2_EXTENDED_PARAMETERS params = { sizeof(params), 0, &cancel, message, &trial };
        hr = test_copy2(src, dst, &params);
        ok = SUCCEEDED(hr);
    }
    else if (trial == move_ansi) ok = test_move_ansi("from.bin", "to.bin", progress, &trial, flags);
    else if (trial == quiet_cancel) ok = test_copy(src, dst, progress, &trial, &cancel, 0);
    else if (moving) ok = test_move(src, dst, progress, &trial, flags);
    else ok = test_move(src, dst, NULL, NULL, flags);
    error = GetLastError();
    int from = contents(src), to = contents(dst), old = contents(saved);
    switch (trial)
    {
    case edit_source: case edit_dest: case edit_middle: case edit_tail: case edit_flush: case verify_late:
        pass = ok && changes == 1 && !deletes && from == (trial == edit_source ? -3 : size) &&
               to == (trial == edit_source ? size : -3) && (trial > edit_tail || (chunks == 3 && !bad)); break;
    case verify_rename:
        pass = ok && changes == 1 && !deletes && from == size && to == 3 && old == size; break;
    case verify_open: case verify_id: case verify_source: case verify_dest: case verify_short: case verify_seek:
        pass = ok && denials == 1 && !deletes && from == size && to == size; break;
    case verify_one: case verify_exact: case verify_same:
        pass = ok && deletes == 1 && from == -1 && to == size &&
               (trial != verify_same || (changes == 1 && chunks == 3 && !bad)); break;
    case sync_move: case sync_empty: case sync_over: case sync_ro: case sync_ansi:
        pass = ok && from == -1 && to == size && deletes == 1 &&
               (trial != sync_ro || (GetFileAttributesW(dst) & FILE_ATTRIBUTE_READONLY)) &&
               (trial != sync_ansi || (starts == 1 && chunks == 3 && last == size)); break;
    case sync_fault: case sync_full: case sync_access:
        pass = !ok && deletes == (trial == sync_full) && from == size && to == (trial == sync_full ? -1 : size) &&
               error == (trial == sync_fault ? ERROR_IO_DEVICE :
                         trial == sync_full ? ERROR_DISK_FULL : ERROR_ACCESS_DENIED); break;
    case sync_swap: case sync_dest:
        pass = ok && changes == 1 && !deletes && old == size &&
               from == (trial == sync_swap ? 3 : size) && to == (trial == sync_swap ? size : 3); break;
    case sync_delete:
        pass = ok && denials == 1 && from == size && to == size; break;
    case sync_cancel: case sync_stop:
        pass = !ok && error == ERROR_REQUEST_ABORTED && from == size && chunks == 1 &&
               to == (trial == sync_stop ? 65536 : -1); break;
    case sync_read: case sync_write:
        pass = !ok && error == (trial == sync_read ? ERROR_READ_FAULT : ERROR_DISK_FULL) &&
               from == size && to == (trial == sync_read ? 65536 : -1) && deletes == (trial == sync_write); break;
    case alias_at_open: case alias_copy2: case alias_progress: case alias_move: case swapped_target:
        pass = changes == 1 && !ok && error && !reads && !writes && !starts && from == size &&
               to == (trial == swapped_target ? 3 : size) && old == (trial == swapped_target ? size : -1) &&
               (trial != alias_copy2 || FAILED(hr)); break;
    case missing_id: case missing_writer_id: case cannot_shorten:
        pass = denials == 1 && !ok && error == (trial == cannot_shorten ? ERROR_USER_MAPPED_FILE : ERROR_ACCESS_DENIED)
               && !reads && !writes && from == size && to == (trial == missing_id ? size : 3); break;
    case keep_links:
        pass = ok && from == size && to == size && old == size; break;
    case late_alias: case late_alias2: case late_move:
        pass = changes == 1 && !ok && error == ERROR_SHARING_VIOLATION && !reads && !writes &&
               from == size && to == size && old == 3 && (trial != late_alias2 ||
               (errors == 1 && !bad && hr == HRESULT_FROM_WIN32(ERROR_SHARING_VIOLATION))); break;
    case unknown_src: case unknown_dst: case unknown_alias:
        pass = denials == 1 && !ok && error == ERROR_NOT_SUPPORTED && !reads && !writes &&
               from == size && to == (trial == unknown_alias ? size : 3); break;
    case no_truncate:
        pass = denials == 1 && !ok && hr == HRESULT_FROM_WIN32(ERROR_ACCESS_DENIED) && errors == 1 &&
               !bad && !reads && !writes && from == size && to == 3; break;
    case cancel_check: case cancel_create:
        pass = cancel && !changes && !ok && error == ERROR_REQUEST_ABORTED && !reads && !writes &&
               from == size && to == (trial == cancel_check ? 3 : -1); break;
    case appeared:
        pass = changes == 1 && !ok && !reads && !writes && from == size && to == 3; break;
    case held_target:
        pass = changes == 1 && ok && starts == 1 && !bad && from == size && to == size && old == size; break;
    case shorter: case zero_over:
        pass = ok && from == size && to == size; break;
    case protected_hidden: case protected_ro: case exclusive:
        pass = !ok && error == (trial == exclusive ? ERROR_FILE_EXISTS : ERROR_ACCESS_DENIED) &&
               !reads && !writes && from == size && to == 3; break;
    case restored_before_open:
        pass = changes == 2 && !ok && from == size && old == -1 && to == size && contents(L"new.bin") == 3; break;
    case msg_short:
        pass = hr == S_OK && !errors && chunks == 3 && last == size && finishes == 1 &&
               writes > chunks && from == size && to == size; break;
    case msg_flag:
        pass = hr == HRESULT_FROM_WIN32(ERROR_REQUEST_ABORTED) && from == size && to == -1 &&
               !chunks && !finishes && !errors && writes == 2; break;
    case msg_read: case msg_write: case msg_zero: case msg_partial: case msg_quiet:
        pass = hr == HRESULT_FROM_WIN32(trial == msg_read ? ERROR_READ_FAULT :
                                         trial == msg_zero ? ERROR_WRITE_FAULT : ERROR_DISK_FULL) &&
               from == size && to == (trial == msg_read || trial == msg_zero ? 65536 : -1) && !finishes &&
               errors == (trial != msg_quiet) && chunks == (trial != msg_partial && trial != msg_quiet); break;
    case cancel_changed:
        pass = !ok && error == ERROR_REQUEST_ABORTED && changes && from == size && to == 3; break;
    case quiet_cancel:
        pass = !ok && error == ERROR_REQUEST_ABORTED && from == size && to == -1 && !chunks && writes == 2; break;
    case move_continue: case move_short: case move_ansi:
        pass = ok && from == -1 && to == size && last == size && chunks == 3; break;
    case move_quiet: pass = ok && from == -1 && to == size && !chunks; break;
    case move_source_swap: pass = changes && ok && from == 3 && old == size && to == size; break;
    case move_error:
        pass = !ok && error == ERROR_READ_FAULT && from == size && to == last && chunks == 1; break;
    case move_cancel: case move_stop: case move_last: case move_target_swap: case move_deny:
        pass = !ok && error == ERROR_REQUEST_ABORTED && from == size &&
               (trial == move_last ? last == size : chunks == 1 && last < size);
        if (trial == move_target_swap) pass = pass && changes && to == 3 && old == last;
        else if (trial == move_stop || trial == move_deny) pass = pass && to == last;
        else pass = pass && to == -1;
        if (trial == move_deny) pass = pass && denials == 1;
        break;
    case self: pass = !ok && from == size && to == -1; break;
    case overwrite: pass = ok && from == size && to == size; break;
    case move_alias: case alias: pass = !ok && from == size && to == size; break;
    case linked: pass = ok && from == -1 && to == size && old == size; break;
    case modified: pass = changes && ok && from == -3 && to == size; break;
    case shrink_out: pass = changes && ok && from == size && to == 0; break;
    case no_progress: pass = !ok && error == ERROR_WRITE_FAULT && from == size && to == 65536; break;
    case replaced_before: pass = changes && !ok && from == 3 && old == size && to == 3; break;
    case before: pass = changes && !ok && from == 3 && old == size && to == -1; break;
    case during: pass = changes && ok && from == 3 && old == size && to == size; break;
    case last_swap: pass = changes && ok && from == 3 && to == size; break;
    case deny_readonly: case cannot_delete: pass = denials && ok && from == size && to == size; break;
    case exists: pass = !ok && from == size && to == 3; break;
    case write_error: pass = !ok && error == ERROR_DISK_FULL && from == size && to == -1; break;  // 真机 fulldisk
    case copy2_read:
        pass = hr == HRESULT_FROM_WIN32(ERROR_READ_FAULT) && from == size && to == 65536; break;
    case read_error: case direct_read:
        pass = !ok && error == ERROR_READ_FAULT && from == size && to == 65536; break;
    default: pass = ok && from == -1 && to == size &&
                    !!(GetFileAttributesW(dst) & FILE_ATTRIBUTE_READONLY) == (trial == readonly);
    }
    if ((moving || messaging) && (bad || starts != 1)) pass = FALSE;
    if ((from == 3 || trial == deny_readonly) &&
        (GetFileAttributesW(src) == INVALID_FILE_ATTRIBUTES || !(GetFileAttributesW(src) & FILE_ATTRIBUTE_READONLY)))
        pass = FALSE;
    if (needs_flush())
    {
        BOOL need = trial < sync_cancel || trial > sync_write;
        if (flushes != (unsigned)need || (wrong_order && trial != sync_write) || bad) pass = FALSE; // 写满时删的是半截目标
        printf("flush=%u delete=%u order=%u ", flushes, deletes, wrong_order);
    }
    else if (flushes) pass = FALSE;
    printf("%u ok=%d err=%lu from=%d to=%d saved=%d swap=%u deny=%u %s\n",
           trial, ok, error, from, to, old, changes, denials, pass ? "PASS" : "FAIL");
    const WCHAR *names[] = {src, dst, saved, L"new.bin"};
    for (unsigned i = 0; i < sizeof(names) / sizeof(names[0]); ++i)
        if (GetFileAttributesW(names[i]) != INVALID_FILE_ATTRIBUTES &&
            (!SetFileAttributesW(names[i], FILE_ATTRIBUTE_NORMAL) || !DeleteFileW(names[i]))) return FALSE;
    return pass;
}

int main(void)
{
    unsigned failed = 0;
    if (!CreateDirectoryW(L"move-copy", NULL) || !SetCurrentDirectoryW(L"move-copy")) return 2;
    for (unsigned i = 0; i < sizeof(data); ++i) data[i] = i % 251;
    for (trial = normal; trial <= verify_exact; ++trial) if (!one()) failed++;
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(L"move-copy")) return 3;
    printf("move-copy failed=%u/%u\n", failed, trial);
    return failed != 0;
}
''')
