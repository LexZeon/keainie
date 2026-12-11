# 0056 删启动器也用 /usr/bin/trash

- 日期：2026-12-11
- 状态：已采纳（顾问审查 52d28bd）

## 背景
ADR 0055 的 `launcher delete` 自己 rename 到 `~/.Trash`，再对原路径 `lsregister -u`。顾问指出两点：
1. 先移走再取消登记，原路径已经不存在，取消登记不起作用；
2. 没有「完全磁盘访问权限」的终端里，进 `~/.Trash` 会不会被隐私保护挡住。

## 实测（macOS 27.2.1）
用一个由系统启动的临时 App（不继承这边的权限）试：
- `ls ~/.Trash`：被挡住（这个 App 确实没有完全磁盘访问权限）；
- rename 一个文件进 `~/.Trash`：成功；`/usr/bin/trash`：成功；
- 在这个 App 里运行 `keainie launcher delete`：成功。
所以不会报 Operation not permitted。但自己 rename 要先查废纸篓里有没有重名，没权限时这一步查不准，重名时会失败。

## 决定
- `launcher delete` 改成和 `env delete`（ADR 0024）一样用系统自带的 `/usr/bin/trash -v`：重名由系统处理
  （实测第二个同名的变成「TCC Delete Test 08-43-40-835.app」），访达里能「放回原处」；从 `-v` 的输出里取废纸篓里的路径。
- 先 `lsregister -u` 再移走。实测删除后原来 `~/Applications/Keainie` 下的那条登记没有了；废纸篓里的副本系统也会记一条，
  这对所有移进废纸篓的 App 都一样，启动台和聚焦搜索不显示废纸篓里的东西。
- 不引入 objc2 去调 NSFileManager 的 trashItemAtURL：`/usr/bin/trash` 已经够用，不加依赖。
