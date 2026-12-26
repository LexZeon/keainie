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
    n=$(grep -c 'facet normal' "$W/out.stl")
    [ "$n" -gt 100 ] || die "STL 只有 $n 个面"
    grep -q 'vertex 20' "$W/out.stl" || die "STL 里没有后打进去的那个方块"
    pass "out.stl $n 个面，含后打进去的方块"
}
