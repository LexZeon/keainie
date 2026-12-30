# 控制台输入输出与模式

依据为[console](../../../tools/nt-answers/console/windows-2025.tsv)、[console/windows-2022.tsv](../../../tools/nt-answers/console/windows-2022.tsv)。

## 程序怎样问，应该看到什么

Console/file_type_input 和 output 均 2。2025 默认输入 0x1f7、输出 7。2022 输出 3。输入端查输入事件成功，输出端 WriteConsoleW 成功写 4。

向输出端查输入事件、向输入端写或向输出端读均错 6。输出未知位错 87，读回仍 7。输入开回显不开行模式错 87。默认输出位按系统卷分开。

## 验收

现有测试包括 [console.c](../../../tools/nt-answers/console.c)、模块内测试。原卷需控制台。

新增的 [devices.c](../../../tools/nt-answers/clean/devices.c) 只读两个标准端的类型、模式和错误，分别在控制台和重定向下问，不读取输入内容。
