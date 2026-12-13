# ADR 0198：底座有了注册表（先只在内存里）

- 状态：已采用
- 日期：2026-12-13

## 背景
- 整卷里注册表那 33 道一道都没答。底座还没做 `NtOpenKey`、`NtCreateKey`，探针一开始用 `RegOpenKeyExW` 打开
  `HKEY_CURRENT_USER\Software` 就失败、整组跳过。涉及 5 种调用：`NtOpenKey`、`NtOpenKeyEx`、`NtCreateKey`、`NtSetValueKey`、
  `NtQueryValueKey`。
- Wine 的 kernelbase 打开 `HKEY_CURRENT_USER` 的走法（读 Wine 的 LGPL 源码，只看内部接口）：
  1. `RtlOpenCurrentUser` 查令牌的用户（`NtQueryInformationToken` 伪句柄 -6、TokenUser）；
  2. 把 SID 写成字（`S-1-5-21-…`），新建（已有就打开）`\Registry\User\<SID>`；
  3. 64 位程序、不要 32 位视图时，相对它直接 `NtOpenKeyEx` 打开 `Software`。

## 决定
- **注册表放在 `base_nt::registry`，第一步只在内存里**，进程结束就没了；存盘、读 Wine 前缀里的 `.reg` 以后再做。
- 根是 `\Registry`。一开始有这几把：
  - `\Registry\Machine\Software`、`\Registry\Machine\System`；
  - `\Registry\User\<这个用户的 SID>\Software`。SID 照底座的令牌（ADR 0195），写法照文档「SID Components」。
- 键的句柄是新的一类对象（`Object::Key`），权限照文档「Registry Key Security and Access Rights」：
  - 通用权限换成 KEY_READ、KEY_WRITE、KEY_ALL_ACCESS；
  - 要 64 位、32 位视图的两位不算权限；
  - MAXIMUM_ALLOWED 给全部（还没有访问控制，和令牌一样）。
- 6 个调用：`NtOpenKey`、`NtOpenKeyEx`、`NtCreateKey`、`NtSetValueKey`、`NtQueryValueKey`、`NtDeleteKey`。规矩都照真 Windows 的答案：
  - 名字不分大小写；
  - 给了根键时名字以 `\` 开头、没给根键时不以 `\` 开头，都答 C000003B；
  - 结尾多一个 `\` 没关系，空名字就是根键本身；
  - 新建时前面哪一段没有都答 C0000034，不会一路建下去；
  - `NtOpenKeyEx` 的选项只认「打开链接本身」「备份恢复」两位，别的答 C00000F2；
  - OBJECT_ATTRIBUTES 整个是空的答 C0000005，和打开目录的 C000000D 不一样；
  - 链接键：给了 OBJ_OPENLINK 才打开链接本身；只给「打开链接本身」那个选项不够，照样答 C0000034。
    链接指向别处（目标写在一个值里）还没做，跟过去一律答找不到；
  - 删了的键，写值、读值、在它下面找都答 C000017C。
- 读值的三种摆法，照文档的三个结构：
  - 第 0 类：名字多长、名字；
  - 第 1 类：数据在哪、数据多长、名字多长、名字，数据跟在后面，中间的空隙写 0；
  - 第 2 类：数据多长、数据。
  - 放不下开头的固定部分答 C0000023；放得下开头、放不下全部答 80000005，只写开头；实际要多长都写。
- 还没做（没问过）：
  - 易失的键下面建不易失的；
  - 列举子键、值（`NtEnumerateKey`、`NtEnumerateValueKey`）；
  - 查键（`NtQueryKey`）：Wine 走 32 位视图时要用。

## 第三十六批（4 道新题，运行 49163316790、49163723177）
- 原来的题只问第 2 类，所以加了第 0 类、第 1 类、第 1 类只给开头，答案存进仓库。
- 第 1 类的数据对齐到几：名字是一个字时，对齐到 4 和对齐到 8 都在第 24 字节，分不出来，所以又加了一道名字 3 个字的。
- 名字 3 个字时数据在 32：**对齐到 8**，空隙写 0。底座本来就这样写，加了一条测试钉住（改成对齐到 4 会失败）。
- 两台机器、64 位和 32 位答得都一样；存进仓库时只插新题，旧题一道没变。

## 结果
- 测试：`base_nt::registry` 4 个，照题一步步做。故意改坏 5 处都抓住了：
  - 链接照样打开；
  - 给了根键也认开头的 `\`；
  - 打开时认易失选项；
  - 已有的键也说新建；
  - 第 1 类的数据对齐到 4。
- 整卷：
  - 只换底座：1279 / 1360 → **1316 / 1364**；
  - 再加 Wine 补丁：1285 / 1360 → **1322 / 1364**；
  - 按调用算：31 / 42 → **36 / 42**。
  - 注册表 5 种调用全对，多对的正好是原来的 33 道加新的 4 道，别的一道没变。
- 单题照旧 35 / 41（注册表的题在整卷里，探针要经 kernelbase 的 `RegOpenKeyExW` 开头，还不是单题）。
