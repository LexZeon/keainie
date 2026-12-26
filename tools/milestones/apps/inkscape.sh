# Inkscape 1.4.4：新建、画矩形、存成 SVG
app_drive() {
    get inkscape.7z https://inkscape.org/gallery/item/59503/inkscape-1.4.4_2026-05-05_dcaf3e7-x64_mHK170m.7z 256:c4dbd64a92628abe7d7316c43f9325396e4d48417866027ee3d993d4f5b54c6a
    env_up
    z7 "$A" "$DL/inkscape.7z"
    start "$A/inkscape/bin/inkscape.exe"
    waitwin 150 'gdkWindow' 300
    sleep 8
    step 过欢迎页
    do_ "click 1261 827" "wait 3000"
    sleep 3
    do_ "click 1261 827" "wait 2000"
    sleep 2
    do_ "click 1222 827" "wait 8000"
    sleep 9
    shot 0
    step 画矩形
    do_ "key 52" "wait 500"
    drag 800 400 900 480 1000 550
    sleep 4
    shot 1
    step 存成SVG
    chord 11 53
    sleep 4
    chord 11 41
    type_ 'C:\w\out.svg'
    key 0D
    sleep 4
    shot 2
}
app_check() {
    step 核对
    waitfile 30 "$W/out.svg" 200
    grep -q '<rect' "$W/out.svg" || die "SVG 里没有矩形"
    pass "out.svg 里有 rect"
}
