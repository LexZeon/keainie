# shellcheck shell=bash disable=SC2034,SC2154
# Krita 5.3.5：新建图、画一笔、存成 PNG
app_drive() {
    get krita.zip https://download.kde.org/stable/krita/5.3.5/krita-x64-5.3.5.zip 256:9a14d5c6330516d803f8a67c7edde50a49261064ec1e0f8318c75f35dfcf3e50
    env_up
    unz "$A" "$DL/krita.zip"
    local d=("$A"/*/bin)
    start "${d[0]}/krita.exe" --nosplash
    waitwin 150 'Krita' 600
    sleep 8
    do_ "click 445 380" "wait 3000"
    sleep 5
    do_ "click 1134 825" "wait 6000"
    sleep 8
    step 画一笔
    drag 750 450 800 500 860 560 920 520 960 620
    sleep 3
    shot 1
    step 存成PNG
    chord 11 53
    sleep 3
    shot 2
    # 类型换成 PNG，再点回文件名框
    do_ "click 900 655"
    sleep 2
    do_ "click 880 884"
    sleep 1
    do_ "click 700 655"
    sleep 1
    shot 2b
    chord 11 41
    type_ 'C:\w\out.png'
    key 0D
    sleep 3
    shot 3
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
