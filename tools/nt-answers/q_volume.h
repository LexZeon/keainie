/* SPDX-License-Identifier: MIT
 * 查卷（NtQueryVolumeInformationFile，ADR 0156）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 要跑它的人给：pNtQueryVolumeInformationFile、pNtClose；准备动作 set_file、open_file、open_pipe、pipe_reader、open_console、open_nul、new_handle、weaker_handle。
 * 文档「NtQueryVolumeInformationFile」「FS_INFORMATION_CLASS」（4 是 FileFsDeviceInformation）、
 * 「FILE_FS_DEVICE_INFORMATION」（设备类型、特性，各 4 字节）。程序问标准输入输出是哪类设备（GetFileType）用的就是这一种。 */

#define VOLUME_DEVICE 4
#define IOSB_UNTOUCHED(io) ((io).u.Pointer = (void *)(ULONG_PTR)0x5a5a5a5a, (io).Information = 0x5a5a)

/* 问一个句柄是哪类设备：放答案的地方给 16 个字节，看写了几个 */
static void volume_device(const char *id, HANDLE h)
{
    IOSB io; ULONG buf[4] = { 0xa5a5a5a5, 0xa5a5a5a5, 0xa5a5a5a5, 0xa5a5a5a5 }; NTS s;

    IOSB_UNTOUCHED(io);
    s = pNtQueryVolumeInformationFile(h, &io, buf, sizeof(buf), VOLUME_DEVICE);
    SAY(id, "%08lX iosb=%08lX info=%llx type=%lx characteristics=%lx after=%lx", CODE(s), CODE(io.u.Status), HEX(io.Information),
        (unsigned long)buf[0], (unsigned long)buf[1], (unsigned long)buf[2]);
}

static void q_volume(void)
{
    IOSB io; BYTE buf[256]; ULONG short_buf[4]; NTS s; HANDLE h, other;

    set_file(""); /* 测试文件（host.h）：整卷里这时还没人建过 */
    h = open_file(GENERIC_WRITE, 1);
    st("NtQueryVolumeInformationFile/short_buffer", pNtQueryVolumeInformationFile(h, &io, buf, 4, VOLUME_DEVICE));
    st("NtQueryVolumeInformationFile/bad_class", pNtQueryVolumeInformationFile(h, &io, buf, sizeof(buf), 99));
    s = pNtQueryVolumeInformationFile(h, &io, buf, sizeof(buf), VOLUME_DEVICE);
    SAY("NtQueryVolumeInformationFile/device", "%08lX info=%llx type=%lx", CODE(s), HEX(io.Information), (unsigned long)*(ULONG *)buf);
    volume_device("NtQueryVolumeInformationFile/device_disk", h);

    /* 长度正好、差一个字节；不成的时候 IOSB 动没动 */
    IOSB_UNTOUCHED(io);
    s = pNtQueryVolumeInformationFile(h, &io, short_buf, 8, VOLUME_DEVICE);
    SAY("NtQueryVolumeInformationFile/exact", "%08lX info=%llx", CODE(s), HEX(io.Information));
    IOSB_UNTOUCHED(io);
    s = pNtQueryVolumeInformationFile(h, &io, short_buf, 7, VOLUME_DEVICE);
    SAY("NtQueryVolumeInformationFile/one_short", "%08lX iosb_untouched=%d", CODE(s), io.Information == 0x5a5a);
    st("NtQueryVolumeInformationFile/null_buffer", pNtQueryVolumeInformationFile(h, &io, NULL, 8, VOLUME_DEVICE));
    st("NtQueryVolumeInformationFile/null_iosb", pNtQueryVolumeInformationFile(h, NULL, short_buf, 8, VOLUME_DEVICE));
    st("NtQueryVolumeInformationFile/bad_class_short", pNtQueryVolumeInformationFile(h, &io, short_buf, 4, 99));

    /* 别的设备：管道的两头、控制台 */
    other = open_pipe();
    volume_device("NtQueryVolumeInformationFile/device_pipe_writer", other);
    volume_device("NtQueryVolumeInformationFile/device_pipe_reader", pipe_reader());
    pNtClose(other);
    other = open_console();
    volume_device("NtQueryVolumeInformationFile/device_console", other);
    pNtClose(other);
    other = open_nul();
    volume_device("NtQueryVolumeInformationFile/device_null", other);
    pNtClose(other);

    /* 句柄：一点权限都没有、不是文件、进程的伪句柄、关了；关了又给了不认识的类别、太短的长度 */
    other = weaker_handle(h, SYNCHRONIZE);
    st("NtQueryVolumeInformationFile/synchronize_only", pNtQueryVolumeInformationFile(other, &io, short_buf, 8, VOLUME_DEVICE));
    pNtClose(other);
    other = new_handle();
    st("NtQueryVolumeInformationFile/not_a_file", pNtQueryVolumeInformationFile(other, &io, short_buf, 8, VOLUME_DEVICE));
    pNtClose(other);
    st("NtQueryVolumeInformationFile/current_process", pNtQueryVolumeInformationFile(CUR, &io, short_buf, 8, VOLUME_DEVICE));
    pNtClose(h);
    st("NtQueryVolumeInformationFile/closed", pNtQueryVolumeInformationFile(h, &io, short_buf, 8, VOLUME_DEVICE));
    st("NtQueryVolumeInformationFile/closed_bad_class", pNtQueryVolumeInformationFile(h, &io, short_buf, 8, 99));
    st("NtQueryVolumeInformationFile/closed_short", pNtQueryVolumeInformationFile(h, &io, short_buf, 4, VOLUME_DEVICE));
}
