# shellcheck shell=bash disable=SC2034,SC2154
# ImageMagick 7.1.2-39：生成、转换、缩放、旋转一张图
app_drive() {
    get im.7z https://github.com/ImageMagick/ImageMagick/releases/download/7.1.2-39/ImageMagick-7.1.2-39-portable-Q16-HDRI-x64.7z 256:5b7190371cac57d7670bab39b2b7b346149e918e86462519fcc0f1e1f917a895
    env_up
    z7 "$A" "$DL/im.7z"
    step 做
    cli 120 "$A/magick.exe" -size 200x100 gradient:red-blue "C:\\w\\in.png" || die 生成失败
    cli 60 "$A/magick.exe" "C:\\w\\in.png" -resize 50% -rotate 90 "C:\\w\\out.jpg" || die 转换失败
}
app_check() {
    step 核对
    waitfile 10 "$W/in.png"
    waitfile 10 "$W/out.jpg"
    local a b
    a=$(pngsize "$W/in.png") b=$(pngsize "$W/out.jpg")
    [ "$a" = 200x100 ] && [ "$b" = 50x100 ] || die "大小不对 $a $b"
    [ "$(pixels "$W/in.png" 'r>200 and b<60')" -gt 100 ] || die "生成的图没有红边"
    pass "in.png ${a}、out.jpg $b"
}
