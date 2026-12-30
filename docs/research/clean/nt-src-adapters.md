# 网卡身份与查询失败

依据为[adapters](../../../tools/nt-answers/adapters/windows-2025.tsv)。

## 程序怎样问，应该看到什么

[q_adapters.c](../../../tools/nt-answers/q_adapters.c) 的 main 对照同一接口的索引、类型、名称是否一致。loop 在该机两族索引均为 1，loop_state 状态 1、无物理地址。name_to_index 反查一致。

ConvertInterfaceIndexToLuid 输入 0x7ffffff0 答 2。unicast_entry_missing 答 1168。主卡、是否双栈、地址和速度是环境观测，不能固定。不同查询的 MTU 输出也要分开比。

## 验收

现有测试包括 [q_adapters.c](../../../tools/nt-answers/q_adapters.c)、H/adapters.rs 和文件内单测。

新增的 [devices.c](../../../tools/nt-answers/clean/devices.c) 给错误索引和零，除状态再看输出是否被改，不打印实际网络标识。
