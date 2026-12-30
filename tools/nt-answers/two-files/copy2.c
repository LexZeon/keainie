// SPDX-License-Identifier: MIT
// 微软 CopyFile2、COPYFILE2_MESSAGE、COPYFILE2_MESSAGE_ACTION。问普通文件的消息和两头内容。
// 在空目录跑。不定义 KEAINIE_TEST 时只记答案，块大小、消息次数和出错时机按实输出。
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <string.h>

enum mode { full, empty, exact, quiet, before, cancel_stream, cancel_begin, cancel_end, stop_begin,
            stop_end, pause_end, pause_complete, flag, quiet_flag, nested, exists, missing, swap, count };
static const char *const tags[] = {
    "full", "empty", "exact", "quiet", "before", "cancel-stream", "cancel-begin", "cancel-end",
    "stop-begin", "stop-end", "pause-end", "pause-complete", "flag", "quiet-flag", "nested",
    "exists", "missing", "swap"
};
static unsigned char data[1048583], buf[sizeof(data) + 1];
struct state {
    enum mode mode;
    BOOL cancel;
    unsigned starts, begins, ends, finishes, errors, polls, bad, inner;
    ULONGLONG size, chunk, last;
    HRESULT failure;
    int phase;
};

static BOOL put(const WCHAR *path, DWORD n)
{
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return FALSE;
    DWORD written;
    BOOL ok = WriteFile(h, data, n, &written, NULL) && n == written;
    return CloseHandle(h) && ok;
}

/* -1 没这名字，-2 读不出，-3 和源的同长前缀不同。 */
static int contents(const WCHAR *path)
{
    HANDLE h = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND ? -1 : -2;
    DWORD n;
    BOOL ok = ReadFile(h, buf, sizeof(buf), &n, NULL);
    if (!CloseHandle(h) || !ok) return -2;
    return n > sizeof(data) || memcmp(buf, data, n) ? -3 : (int)n;
}

static BOOL valid(struct state *s, DWORD stream, HANDLE in, HANDLE out, ULARGE_INTEGER size, ULARGE_INTEGER total)
{
    LARGE_INTEGER n;
    return stream == 1 && size.QuadPart == s->size && total.QuadPart == s->size &&
           GetFileSizeEx(in, &n) && (ULONGLONG)n.QuadPart == s->size && GetFileType(out) == FILE_TYPE_DISK;
}

#define VALID(x) valid(s, (x).dwStreamNumber, (x).hSourceFile, (x).hDestinationFile, (x).uliStreamSize, (x).uliTotalFileSize)
static COPYFILE2_MESSAGE_ACTION CALLBACK progress(const COPYFILE2_MESSAGE *msg, void *arg)
{
    struct state *s = arg;
    if (!s || !msg) return COPYFILE2_PROGRESS_CANCEL;
    const __typeof__(msg->Info) *i = &msg->Info;
    if (s->finishes) ++s->bad;
    switch (msg->Type)
    {
    case COPYFILE2_CALLBACK_STREAM_STARTED:
        if (s->starts++ || !VALID(i->StreamStarted)) ++s->bad;
        if (s->mode == quiet) return COPYFILE2_PROGRESS_QUIET;
        if (s->mode == cancel_stream) return COPYFILE2_PROGRESS_CANCEL;
        if (s->mode == nested)
        {
            struct state child = { .mode = cancel_begin, .size = s->size };
            COPYFILE2_EXTENDED_PARAMETERS p = { sizeof(p), 0, NULL, progress, &child };
            HRESULT hr = CopyFile2(L"from", L"inner", &p);
            s->inner = hr == HRESULT_FROM_WIN32(ERROR_REQUEST_ABORTED) && child.begins == 1 &&
                       !child.bad && contents(L"inner") == -1;
        }
        break;
    case COPYFILE2_CALLBACK_CHUNK_STARTED:
        s->chunk = i->ChunkStarted.uliChunkSize.QuadPart;
        if (s->starts != 1 || s->begins != s->ends || !VALID(i->ChunkStarted) ||
            i->ChunkStarted.uliChunkNumber.QuadPart != s->begins || !s->chunk) ++s->bad;
        ++s->begins;
        if (s->mode == cancel_begin) return COPYFILE2_PROGRESS_CANCEL;
        if (s->mode == stop_begin) return COPYFILE2_PROGRESS_STOP;
        break;
    case COPYFILE2_CALLBACK_CHUNK_FINISHED:
        s->last += s->chunk;
        if (s->begins != s->ends + 1 || !VALID(i->ChunkFinished) ||
            i->ChunkFinished.uliChunkNumber.QuadPart != s->ends ||
            i->ChunkFinished.uliChunkSize.QuadPart != s->chunk ||
            i->ChunkFinished.uliStreamBytesTransferred.QuadPart != s->last ||
            i->ChunkFinished.uliTotalBytesTransferred.QuadPart != s->last || s->last > s->size) ++s->bad;
        ++s->ends;
        if (s->mode == swap)
        {
            s->inner = MoveFileW(L"to", L"saved") && put(L"to", 3);
            return COPYFILE2_PROGRESS_CANCEL;
        }
        if (s->mode == cancel_end) return COPYFILE2_PROGRESS_CANCEL;
        if (s->mode == stop_end) return COPYFILE2_PROGRESS_STOP;
        if (s->mode == pause_end) return COPYFILE2_PROGRESS_PAUSE;
        if (s->mode == flag || s->mode == quiet_flag) s->cancel = TRUE;
        if (s->mode == quiet_flag) return COPYFILE2_PROGRESS_QUIET;
        break;
    case COPYFILE2_CALLBACK_STREAM_FINISHED:
        ++s->finishes;
        if (s->starts != 1 || !VALID(i->StreamFinished) ||
            i->StreamFinished.uliStreamBytesTransferred.QuadPart != s->last ||
            i->StreamFinished.uliTotalBytesTransferred.QuadPart != s->last) ++s->bad;
        if (s->mode == pause_complete) return COPYFILE2_PROGRESS_PAUSE;
        break;
    case COPYFILE2_CALLBACK_ERROR:
        ++s->errors;
        s->failure = i->Error.hrFailure;
        s->phase = i->Error.CopyPhase;
        break;
    case COPYFILE2_CALLBACK_POLL_CONTINUE: ++s->polls; break;
    default: ++s->bad;
    }
    SetLastError(1234);
    return COPYFILE2_PROGRESS_CONTINUE;
}

#ifdef KEAINIE_TEST
/* 底座回归只针对单流顺序复制。真机是否有准备阶段消息、如何暂停等另记。 */
static unsigned failed;
static BOOL check(const struct state *s, HRESULT hr, int from, int to, int saved)
{
    if (s->bad || from != (s->mode == missing ? -1 : (int)s->size)) return FALSE;
    if (s->mode == exists || s->mode == missing)
        return !s->starts && s->errors == 1 && s->failure == hr &&
            (s->mode == exists ? hr == HRESULT_FROM_WIN32(ERROR_FILE_EXISTS) && to == 3 &&
                                 s->phase == COPYFILE2_PHASE_PREPARE_DEST :
                                 hr == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND) && to == -1 &&
                                 s->phase == COPYFILE2_PHASE_PREPARE_SOURCE);
    if (s->errors) return FALSE;
    if (s->mode == before) return hr == HRESULT_FROM_WIN32(ERROR_REQUEST_ABORTED) && to == 3 && !s->starts;
    if (s->starts != 1) return FALSE;
    switch (s->mode)
    {
    case full: case exact: case nested: case empty: case pause_complete:
        return !hr && to == from && s->last == s->size && s->finishes == 1 &&
               s->begins == s->ends && (s->mode != nested || s->inner);
    case quiet: return !hr && to == from && !s->begins && !s->finishes;
    case pause_end: return hr == HRESULT_FROM_WIN32(ERROR_REQUEST_PAUSED) && s->finishes == 1 &&
                           s->ends == 1 && to == (int)s->last && to < from;
    default: break;
    }
    if (hr != HRESULT_FROM_WIN32(ERROR_REQUEST_ABORTED)) return FALSE;
    if (s->mode == stop_begin) return s->begins == 1 && !s->ends && to == 0 && s->finishes == 1;
    if (s->mode == stop_end) return s->ends == 1 && to == (int)s->last && to < from && s->finishes == 1;
    if (s->mode == swap) return s->inner && to == 3 && saved == (int)s->last && s->ends == 1;
    if (to != -1 || s->finishes) return FALSE;
    if (s->mode == cancel_stream) return !s->begins;
    if (s->mode == cancel_begin) return s->begins == 1 && !s->ends;
    return s->ends == 1;
}
#endif

static BOOL one(enum mode mode)
{
    struct state s = { .mode = mode, .size = mode == empty ? 0 : mode == exact ? 131072 : sizeof(data),
                       .cancel = mode == before };
    if ((mode != missing && !put(L"from", (DWORD)s.size)) ||
        ((mode == before || mode == exists) && !put(L"to", 3))) return FALSE;
    COPYFILE2_EXTENDED_PARAMETERS p = { sizeof(p), mode == exists ? COPY_FILE_FAIL_IF_EXISTS : 0,
                                       &s.cancel, mode == before ? NULL : progress, &s };
    HRESULT hr = CopyFile2(L"from", L"to", &p);
    int from = contents(L"from"), to = contents(L"to"), saved = contents(L"saved");
    printf("%s hr=%08lx from=%d to=%d saved=%d stream=%u/%u chunks=%u/%u last=%llu errors=%u/%d/%08lx polls=%u bad=%u inner=%u\n",
           tags[mode], (DWORD)hr, from, to, saved, s.starts, s.finishes, s.begins, s.ends, s.last,
           s.errors, s.phase, (DWORD)s.failure, s.polls, s.bad, s.inner);
#ifdef KEAINIE_TEST
    if (!check(&s, hr, from, to, saved)) ++failed;
#endif
    const WCHAR *names[] = { L"from", L"to", L"saved", L"inner" };
    for (unsigned j = 0; j < sizeof(names)/sizeof(*names); ++j)
        if (!DeleteFileW(names[j]) && GetLastError() != ERROR_FILE_NOT_FOUND) return FALSE;
    return TRUE;
}

int main(void)
{
    if (!CreateDirectoryW(L"copy2-test", NULL) || !SetCurrentDirectoryW(L"copy2-test")) return 2;
    for (unsigned j = 0; j < sizeof(data); ++j) data[j] = j % 251;
    for (enum mode m = full; m < count; ++m) if (!one(m)) return 3;
    if (!SetCurrentDirectoryW(L"..") || !RemoveDirectoryW(L"copy2-test")) return 4;
#ifdef KEAINIE_TEST
    printf("copy2 failed=%u/%d\n", failed, count);
    if (failed) return 1;
#endif
    return 0;
}
