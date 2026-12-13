/* SPDX-License-Identifier: MIT
 * 给文件系统下命令（NtFsControlFile，ADR 0180）。原来只写在 probe.c 里（整卷才问），现在 probe.c 和 single.c 共用，单题和整卷问的一样。
 * 用到的人先备好：pNtFsControlFile、pNtWriteFile、pNtReadFile、pNtClose；准备动作 open_pipe、pipe_reader、set_file、open_file、new_handle。
 * 依据：文档「NtFsControlFile function (ntifs.h)」：10 个参数（句柄、事件、APC、APC 的参数、IO_STATUS_BLOCK、控制码、
 * 给的东西和长度、放回答的地方和长度）；
 * [MS-FSCC]「FSCTL_PIPE_PEEK Request」「FSCTL_PIPE_PEEK Reply」：看一眼管道里的数据、不取走。回答是管道的状态（3 连着、
 * 4 对面关了但还有数据）、能读的字节数、消息数、第一条消息的长度（字节流的管道后两个是 0），然后是数据；
 * 文档「FSCTL_GET_REPARSE_POINT」：0x900A8。控制码不认得、对这种文件不能用、放回答的地方不够、对面关了，各答什么都问。 */

#define FS_PEEK 0x0011400C
#define FS_REPARSE 0x000900A8
#define FS_FRESH() (memset(&io, 0xcc, sizeof(io)), memset(buf, 0, sizeof(buf)))
#define FS_CONTROL(h, code, out, len) (FS_FRESH(), pNtFsControlFile(h, NULL, NULL, NULL, &io, code, NULL, 0, out, len))
#define FS_IOSB() (memcmp(&io, &untouched, sizeof(io)) ? "written" : "untouched")
/* 回答的头 16 个字节按 4 个 ULONG 读，数据从第 16 个字节开始 */
/* ULONG 在 Mac 上是 32 位、long 是 64 位：转成 unsigned long 再给 %lx（Windows 上两个一样，答案不变） */
#define FS_ULONG(i) ((unsigned long)((ULONG *)buf)[i])
#define FS_PEEKED(id) SAY(id, "%08lX iosb=%s info=%llx state=%lx available=%lx messages=%lx length=%lx data=%.3s", CODE(s), FS_IOSB(), \
                          memcmp(&io, &untouched, sizeof(io)) ? HEX(io.Information) : 0, FS_ULONG(0), FS_ULONG(1), FS_ULONG(2), \
                          FS_ULONG(3), (char *)buf + 16)

static void q_fsctl(void)
{
    HANDLE r, w, f, ev; IOSB io, untouched, wio; BYTE buf[64]; NTS s; char abc[] = "abc";

    memset(&untouched, 0xcc, sizeof(untouched));
    /* 管道：空的时候、写进 3 个字节以后、放回答的地方只够 1 个字节的数据、只够头、不够头、没有地方 */
    w = open_pipe(); r = pipe_reader();
    s = FS_CONTROL(r, FS_PEEK, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/pipe_peek_empty");
    pNtWriteFile(w, NULL, NULL, NULL, &wio, abc, 3, NULL, NULL);
    s = FS_CONTROL(r, FS_PEEK, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/pipe_peek");
    s = FS_CONTROL(r, FS_PEEK, buf, 17); FS_PEEKED("NtFsControlFile/pipe_peek_one_byte");
    s = FS_CONTROL(r, FS_PEEK, buf, 16); FS_PEEKED("NtFsControlFile/pipe_peek_header_only");
    s = FS_CONTROL(r, FS_PEEK, buf, 8); FS_PEEKED("NtFsControlFile/pipe_peek_short");
    s = FS_CONTROL(r, FS_PEEK, NULL, sizeof(buf)); FS_PEEKED("NtFsControlFile/pipe_peek_null_buffer");
    /* 写的一端、不认得的控制码 */
    s = FS_CONTROL(w, FS_PEEK, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/pipe_peek_writer");
    s = FS_CONTROL(r, 0x00113ffc, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/pipe_unknown_code");
    /* 写的一端关了：数据还在；读完以后 */
    pNtClose(w);
    s = FS_CONTROL(r, FS_PEEK, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/pipe_peek_after_writer_left");
    pNtReadFile(r, NULL, NULL, NULL, &wio, buf, 3, NULL, NULL);
    s = FS_CONTROL(r, FS_PEEK, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/pipe_peek_broken");
    pNtClose(r);
    s = FS_CONTROL(r, FS_PEEK, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/closed");

    /* 普通文件：不是重解析点、不认得的控制码、管道的控制码 */
    set_file("abc");
    f = open_file(GENERIC_READ | GENERIC_WRITE, 1);
    s = FS_CONTROL(f, FS_REPARSE, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/not_a_reparse_point");
    s = FS_CONTROL(f, 0x00093ffc, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/file_unknown_code");
    s = FS_CONTROL(f, FS_PEEK, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/pipe_peek_on_file");
    pNtClose(f);

    /* 不是文件 */
    ev = new_handle();
    s = FS_CONTROL(ev, FS_REPARSE, buf, sizeof(buf)); FS_PEEKED("NtFsControlFile/not_a_file");
    pNtClose(ev);
}

#undef FS_PEEK
#undef FS_REPARSE
#undef FS_FRESH
#undef FS_CONTROL
#undef FS_IOSB
#undef FS_PEEKED
#undef FS_ULONG
