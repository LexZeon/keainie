# shellcheck shell=bash disable=SC2034,SC2154
# MeshLab 2025.07d：载入网格并渲染（再导出网格当成品）
app_drive() {
    get meshlab.zip https://github.com/cnr-isti-vclab/meshlab/releases/download/MeshLab-2025.07/MeshLab2025.07d-windows_x86_64.zip 256:c577e40510944f83471d07314ff8f6d27b207ca9781abf7c81763697dfc5bd21
    env_up
    unz "$A" "$DL/meshlab.zip"
    local e
    e=$(find "$A" -iname meshlab.exe | head -n 1)
    printf 'OFF\n4 4 0\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n3 0 2 1\n3 0 1 3\n3 0 3 2\n3 1 2 3\n' >"$W/t.off"
    start "$e" 'C:\w\t.off'
    # 头一回开先问发不发统计：点 No
    waitwin 90 '^window' 300
    sleep 8
    step 不发统计
    do_ "click 1480 712" "wait 3000"
    waitwin 90 'MeshLab' 600
    sleep 10
    shot 1
    step 导出网格
    do_ "key 11 down" "key 10 down" "key 45" "key 10 up" "key 11 up" "wait 3000"
    chord 11 41
    type_ 'C:\w\out.off'
    key 0D
    sleep 3
    shot 2
    # 导出选项框点 OK
    do_ "click 1170 696" "wait 3000"
    sleep 3
}
app_check() {
    step 核对
    waitfile 30 "$W/out.off" 100
    [ "$(sed -n 1,2p "$W/out.off" | tr -d '\r' | tr '\n' ' ')" = "NOFF 4 4 0 " ] || die "导出的网格不是四点四面"
    local n
    n=$(pixels "$OUT/1.png" 'abs(r-g)<12 and abs(g-b)<12 and 90<r<200' 500 300 1300 800)
    [ "$n" -gt 5000 ] || die "视图里没画出网格（灰色像素 ${n}）"
    pass "载入、渲染（灰面像素 ${n}）、导出 out.off"
}
