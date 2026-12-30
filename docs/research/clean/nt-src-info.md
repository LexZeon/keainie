# 系统信息的长度和写回范围

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[windows32](../../../tools/nt-answers/windows32/windows-2025.tsv)。

## 程序怎样问，应该看到什么

[q_info.h](../../../tools/nt-answers/q_info.h) 中 NtQuerySystemInformation 第 23 类先按该题处理器数算所需字节。interrupt 成功且写入，超出所需的尾部不变。多给 8 仍报实际长度。不收长度也成功。

少 1 或给零均 C0000004，仍报需求，短一时缓冲区不改。第 28 类恰好 12 字节成功，0、11、13、16 均 C0000004，需求 12、不写数据。前一类的宽容度不能外推。

## 验收

现有测试包括 [q_info.h](../../../tools/nt-answers/q_info.h) 两种位数。只约束写入范围，尚无依据限定每次返回的数据内容。

新增的 [system.c](../../../tools/nt-answers/clean/system.c) 比需要量前后一字节、恰好并重复，记是否变化，不保存系统信息内容。
