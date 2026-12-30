# 运行库可用性和本地文档

依据为[dotnet](../../../tools/nt-answers/dotnet/windows-2025.tsv)、[mshtml](../../../tools/nt-answers/mshtml/windows-2025.tsv)、[anycpu](../../../tools/nt-answers/anycpu/windows-2025.tsv)。

## 程序怎样问，应该看到什么

Dotnet/v4 下 Full 和 Client 的 Install 为类型 4、值 1，Release 达 4.8。Anycpu/run_exe_anycpu 这台 64 位机实际跑 64 位，退出 7。Html/create、write、close、title 成功，标题 page，按 id 取段落、改文字为 second。

Full/SP 报 2，别把缺单值当运行库失效。安装版本及位数按实机记录，不能据此规定替代运行库的文件夹名和版本选择。

## 验收

现有测试包括 [dotnet.c](../../../tools/nt-answers/dotnet.c)、[anycpu.c](../../../tools/nt-answers/anycpu.c)、[mshtml.c](../../../tools/nt-answers/mshtml.c)。文件内两个测试仅验本地选择。

新增的 [graphics.c](../../../tools/nt-answers/clean/graphics.c) 只问 mscoree.dll、mshtml.dll 的系统导出，分开记装载与查名，实际功能仍跑三份原题。
