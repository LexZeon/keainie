# shellcheck shell=bash disable=SC2034,SC2154
# LibreOffice 26.8.4：写一页、存成 docx 和 PDF。用 msiexec /a 只解开、不装（安装界面的许可页碰都不碰）
SEC=1200
app_drive() {
    get lo.msi https://download.documentfoundation.org/libreoffice/stable/26.8.4/win/x86_64/LibreOffice_26.8.4_Win_x86-64.msi 256:ee44cbdb322e78eb730ccc4f6a3363443f71918b8ac7970dd3297a44da4588db
    env_up
    cp -c "$DL/lo.msi" "$W/lo.msi" || die 抄安装包
    step 解开
    "$KEAINIE" run m12 'C:\windows\system32\msiexec.exe' -- /a 'C:\w\lo.msi' /qn 'TARGETDIR=C:\app\lo' >>"$work/out" 2>&1 </dev/null &
    wait $!
    local e='' i=0
    while [ -z "$e" ]; do
        e=$(find "$A" -name soffice.exe | head -n 1)
        i=$((i + 5))
        [ "$i" -lt 600 ] || die "解不出 soffice.exe"
        sleep 5
    done
    sleep 30
    start "$e" --writer --norestore
    step 主窗口
    waitwin 240 'SALFRAME|LibreOffice|Writer' 500
    sleep 15
    shot 0
    # 头一次开有个欢迎向导：Esc 关掉
    step 关欢迎向导
    key 1B
    sleep 3
    shot 0b
    step 写一页
    type_ 'Keainie M12 page'
    key 0D
    type_ 'second line'
    sleep 2
    step 存docx
    chord 11 53
    sleep 4
    chord 11 41
    type_ 'C:\w\page'
    # 类型那一格：打 W 选到头一个 Word 的（.docx）。不选就存成 .odt
    key 09
    key 57
    sleep 1
    shot 1
    key 0D
    sleep 3
    # 再问一句用 Word 格式还是 ODF：点 Word 那个钮（回车不算，光标停在「不再问」的勾上）
    shot 1b
    do_ "click 1082 642"
    sleep 5
    step 导出PDF
    do_ "click 153 60"
    sleep 4
    shot 2
    chord 11 41
    type_ 'C:\w\page.pdf'
    key 0D
    sleep 5
}
app_check() {
    step 核对
    waitfile 30 "$W/page.docx" 1000
    unzip -tqq "$W/page.docx" || die "docx 打不开"
    textutil -convert txt -stdout "$W/page.docx" | grep -q 'Keainie M12 page' || die "docx 里没有打的字"
    waitfile 30 "$W/page.pdf" 1000
    head -c 5 "$W/page.pdf" | grep -q '%PDF-' || die "不是 PDF"
    pass "page.docx 里有打的字，page.pdf 导出来了"
}
