# shellcheck shell=bash disable=SC2034,SC2154
# GIMP 3.2.8：新建图、画一笔、存成 PNG。安装器的页面上没有许可条文或同意项（12-26 看过），静默装给当前用户
SEC=900
app_drive() {
    get gimp-setup.exe https://download.gimp.org/gimp/v3.2/windows/gimp-3.2.8-setup.exe 256:1d78874295661d791eaf149982e9b3564888631ea29186da5ff99e8114020a5b
    env_up
    cp "$DL/gimp-setup.exe" "$W/setup.exe"
    step 静默安装
    "$KEAINIE" run m12 'C:\w\setup.exe' -- /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER >>"$work/out" 2>&1 </dev/null &
    local g='' i=0
    while ! { g=$(find "$C/users" "$C/Program Files" -name gimp-3.exe 2>/dev/null | head -n 1) && [ -n "$g" ] && [ -n "$(find "${g%/bin/*}" -name unins000.dat)" ]; }; do
        i=$((i + 5))
        [ "$i" -lt 420 ] || die "装不完（gimp-3.exe：${g:-没有}）"
        sleep 5
    done
    sleep 30
    start "$g"
    step 主窗口
    waitwin 240 'GIMP 3' 300
    sleep 8
    shot 0
    do_ "click 656 721" "wait 2000"
    step 新建和画
    chord 11 4E
    sleep 6
    key 0D
    sleep 8
    drag 330 250 370 290 420 270 470 320
    sleep 3
    shot 1
    step 导出PNG
    do_ "key 11 down" "key 10 down" "key 45" "key 10 up" "key 11 up" "wait 3000"
    chord 11 41
    type_ 'C:\w\out.png'
    key 0D
    sleep 3
    shot 2
    key 0D
    sleep 3
}
app_check() {
    step 核对
    waitfile 30 "$W/out.png" 100
    local n
    n=$(pixels "$W/out.png" 'r<100 and g<100 and b<100')
    [ "$n" -gt 200 ] || die "图里没有那一笔（深色像素 ${n}）"
    pass "out.png $(pngsize "$W/out.png")，深色像素 $n"
}
