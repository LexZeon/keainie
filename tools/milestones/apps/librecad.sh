# shellcheck shell=bash disable=SC2034,SC2154
# LibreCAD 2.2.1.7：画圆、开菜单、存盘。安装器有许可页，不装：直接解包
app_drive() {
    get librecad.exe https://github.com/LibreCAD/LibreCAD/releases/download/v2.2.1.7/LibreCAD-v2.2.1.7-win64-msvc.exe 256:9a88aa0e125453becc95ba55f538c3ce011ec0d25ef42252cd94c6b5680add3c
    env_up
    z7 "$A" "$DL/librecad.exe"
    start "$A/LibreCAD.exe"
    waitwin 90 'Qt|LibreCAD|Welcome' 300
    sleep 8
    step 欢迎页
    do_ "click 1207 712" "wait 4000"
    sleep 6
    step 画圆
    key 20
    type_ ci
    key 0D
    type_ 0,0
    key 0D
    type_ 50
    key 0D
    sleep 2
    step 开菜单
    do_ "click 19 30" "wait 2000"
    sleep 2
    shot 1
    key 1B
    key 1B
    step 存盘
    chord 11 53
    sleep 3
    chord 11 41
    type_ 'C:\w\out.dxf'
    key 0D
    sleep 3
    shot 2
}
app_check() {
    step 核对
    waitfile 30 "$W/out.dxf" 500
    grep -aq '^CIRCLE' "$W/out.dxf" || die "DXF 里没有圆"
    pass "画圆、开菜单、存出 out.dxf"
}
