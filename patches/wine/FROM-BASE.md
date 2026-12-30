# 从底座搬来的补丁

底座（`base/`）问过真 Windows、修好了一批借来的 Wine 里本来就有的毛病，这些补丁把同样的修法带给默认运行时。
除了 0022、0027，每份开头都写着「移自 base/wine-patches/…」；编底座时跳过写着的，由底座自己的那份来打（[scripts/build-wine.sh](../../scripts/build-wine.sh)）。
按次序打得齐、退得干净：`scripts/check-runtime-patches.sh <干净的 Wine 源码夹>`。

| 补丁 | 作用 |
|---|---|
| 0022-winsock-not-connected-fails-at-once | 未连接的流套接字收发立即报 10057，未绑定的数据报套接字接收报 10022，不再一直等下去 |
| 0027-ntdll-flush-without-reading-registers | 在 Mac 上刷新进程写缓冲时，依次暂停并立即恢复其他可能在跑的线程，避免在收信号时读寄存器导致 Rosetta 中止进程 |
| 0028-combase-apartment-thread-ids | 跨线程调用 COM 对象时，写入和查找线程号都按 IPID 的 16 位字段处理，低 16 位全为零的线程也能和 MTA 区分 |
| 0029-dwrite-one-open-per-font-file | 列系统字体时复用同一文件的流和已读属性，按名字查字体家族时省去逐个复制译名 |
| 0030-msvcrt-compare-ascii-without-the-locale | `_wcsicmp`、`_wcsnicmp` 跳过相同字符，两个 ASCII 字符直接比较，遇到其他差异再查区域设置 |
| 0031-drop-files-on-windows-without-a-drop-target | 同一进程内拖文件时，OLE 目标不接收也能交给只收 `WM_DROPFILES` 的窗口，目标撤销登记后停止调用 |
| 0032-uxtheme-draw-theme-parent-background-ex | 补上 `DrawThemeParentBackgroundEx`，只画控件的一部分时背景也能对齐 |
| 0033-msvcrt-tempnam-keeps-the-whole-prefix | `_tempnam` 保留整个前缀，只给出可用的名字，不提前创建文件 |
| 0034-comctl32-clear-all-the-reserved-bytes | `TB_GETBUTTON` 清零全部保留字节，64 位程序逐字节比对按钮时不再误判 |
| 0035-kernelbase-no-gpu-switch-for-node | 子进程环境中的 `ELECTRON_RUN_AS_NODE` 非空时，跳过 0003 添加的图形参数，避免子进程因不认识参数而退出 |
| 0036-directmanipulation-viewport-handlers | 支持登记和撤销视口事件处理程序，尚不产生手势通知 |
| 0037-shell32-missing-file | 打开不存在的文件时，查找备用关联失败也保留原来的文件未找到错误 |
| 0038-kernelbase-system-messages | 补上系统、网络和套接字错误的英文说明，程序按错误码查消息时能读到原因 |
| 0039-bcrypt-cng | 补上散列、分组模式、认证加密、密钥派生和 RSA 等操作，按声明的长度读取密钥 |
| 0040-ncrypt-pkcs8 | 通过 bcrypt 解密，支持导入、导出未加密的 RSA PKCS#8 私钥 |
| 0041-crypt32-protect | 解码 PKCS#8，检查受保护数据的长度，支持在同一进程内保护和还原内存 |
| 0042-rsaenh-import | 导入明文和 RSA 密钥时核对剩余字节，拒绝长度超出输入的数据 |
| 0043-wic-xmp | 读到截断的 XMP 元素或无效引用时结束读取，避免解析图片元数据时卡住 |
| 0044-xmllite-reader | 同步 XML 流读到末尾就停，保留已读到的节点并报告语法错误（接在 0043 后） |
| 0045-comctl32-taskdialog | 任务对话框按内容和工作区排列，长正文和展开的详情可以分别滚动，按钮仍留在可见区域 |
| 0046-wic-converter | 按像素布局换算颜色，常用转换分块处理，减少大图的中间缓冲 |
| 0047-wic-bitmap | 按像素格式计算每行跨度，创建位图前检查大小 |
| 0048-wic-format | 查询未登记的图像组件时，明确返回找不到组件的错误 |
| 0049-wic-components | 让高色深、多通道和 WMPhoto 转换器实际参与转换，分别列出支持的格式 |
| 0050-wic-codecs | 按图片头区分格式错误，修正 BMP 的写出格式 |
| 0051-wic-gif | 写 GIF 时逐帧设置透明色索引，释放锁后才调用输出流 |
| 0052-wic-metadata | 检查图片元数据的长度和偏移，返回的匹配模式指向调用方缓冲，拒绝无效的 PNG 文字键 |
| 0053-wic-xmp | 从 JPEG 读取 XMP 文本属性，按匹配块的偏移读取元数据 |
| 0054-wic-codec-info | 登记并返回编解码器支持的动画、透明色、无损和多帧能力 |
| 0055-gdiplus-wic | GDI+ 把真彩图存成 GIF 时一并写入调色板和对应的颜色索引 |
| 0056-wic-decode | 解码前核对像素、图块和元数据的长度，防止读写超出缓冲区 |
| 0057-wic-gif | 拒绝截断的 GIF 帧和过长的码，限制扩展块并回收临时内存 |
| 0058-wic-color | 校正高位深、预乘和设备色的换算，检查输出缓冲，批量处理常用像素格式 |
| 0059-wic-depth-gain | 登记深度图和增益图的四种像素格式、名称和通道掩码 |
| 0060-uianimation | 用线程计时器推进动画，按时间轴更新变量、故事板和事件 |
| 0061-uianimation-queries | 动画查询失败时清空输出，区分重复安排播放和回调期间重入 |
| 0062-uianimation-events | 一帧更新完成后再通知故事板、变量和管理器 |
| 0063-uianimation-values | 修正动画值的舍入、上下限、循环折返和向量动画时长 |
| 0064-uianimation-handoff | 新动画只接手冲突的变量，旧故事板上的其他动画继续播放 |
| 0065-uianimation-curves | 有初始速度时，按分段加减速或抛物线计算动画位置和速度 |
| 0066-uianimation-interpolator | 按插值器声明的依赖复用时长、终值和结束速度 |
| 0067-uianimation-repeat | 第二版动画支持非整数次循环、交替播放和循环通知 |
| 0068-uianimation-composition | 向调用方提供的合成动画写入分段多项式曲线 |
| 0069-uianimation-chain | 重新检查延后播放的动画是否冲突，修正交接边界并补回归测试 |
