# 库存图形对象的测试判据

依据为[window](../../../tools/nt-answers/window/windows-2025.tsv)、[GetStockObject](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-getstockobject)、[GetObjectType](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-getobjecttype)。

## 程序怎样问，应该看到什么

Window/stock_0、stock_5 分别是白刷、空刷，类型 2，大小 16，样式 0 和 1。stock_6 为类型 1 白笔。stock_same 为 1。stock_delete 删除成功，此后类型仍为 2、重取同一对象。

编号 -1、9、255 都没有对象。取不到返回 NULL。GetObjectType 失败给 0。20、21 在该卷能取到，不能用连续区间推断合法性。大小只限所引位数。

## 验收

现有测试包括 [window.c](../../../tools/nt-answers/window.c) 和本文件 stock_objects_match_windows，注意 44 行是宿主内部检查。

新增的 [dispatch.c](../../../tools/nt-answers/clean/dispatch.c) 删后立即用同一柄再查类型、重取，并问空号 9。
