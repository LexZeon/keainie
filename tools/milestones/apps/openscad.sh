# shellcheck shell=bash disable=SC2034,SC2154
# OpenSCAD 2021.01：写代码、F6 渲染（导出 STL 当成品）
app_drive() {
    get openscad.zip https://github.com/openscad/openscad/releases/download/openscad-2021.01/OpenSCAD-2021.01-x86-64.zip none
    env_up
    unz "$A" "$DL/openscad.zip"
    printf 'difference(){cube(20,center=true);sphere(13);}\n' >"$W/t.scad"
    start "$A/openscad-2021.01/openscad.exe" 'C:\w\t.scad'
    waitwin 90 'OpenSCAD|t.scad' 600
    sleep 8
    step 写代码并渲染
    do_ "click 150 300" "key 23"
    type_ 'translate([15,0,0])cube(5);'
    key 75
    sleep 10
    shot 1
    step 导出STL
    key 76
    sleep 3
    chord 11 41
    type_ 'C:\w\out.stl'
    key 0D
    sleep 3
}
app_check() {
    step 核对
    waitfile 30 "$W/out.stl" 500
    local n
    # 二进制 STL：第 80 字节起是三角形数，每个 50 字节；后打进去的方块在 x=15..20
    n=$(python3 -I -c 'import struct,sys
d=open(sys.argv[1],"rb").read()
n=struct.unpack_from("<I",d,80)[0]
x=max(struct.unpack_from("<f",d,84+i*50+12+v*12)[0] for i in range(n) for v in range(3))
print(n if len(d)==84+n*50 and x>19.9 else 0)' "$W/out.stl")
    [ "${n:-0}" -gt 100 ] || die "STL 里没有渲染结果加后打进去的方块"
    pass "out.stl $n 个面，含后打进去的方块"
}
