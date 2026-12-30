# SPDX-License-Identifier: MIT
# shellcheck shell=bash disable=SC2154,SC2086,SC2015
# 火狐同意条款以后的那一段验收：M9-firefox.sh 带 FIREFOX_TERMS=agreed 或者 FIREFOX_AGREED_PROFILE 时读进去接着跑，不单独用。
# 进来时火狐开着，停在条款页（agreed_profile 空的）或者直接就是底座验收页；`window` 是主窗口的左 上 宽 高。
# 裁判照旧：窗口标题、截图上认字、看点的颜色、下载下来的文件。网页把脚本里的数写成字，好让截图认得出来。

read -r x y w h <<<"$window"
left=$((x + 8 * k)) top=$((y + 85 * k))
page="$left $top $((w - 40 * k)) $((h - 100 * k))"
titled() { printf '%s' "\\\\[MozillaWindowClass\\\\] $1 — Mozilla Firefox\$"; }
# 等主窗口的标题变成 $1，最多 $2 秒
until_title() {
    for _ in $(seq $((${2:-15} * 5))); do
        [ -n "$(place "$(titled "$1")")" ] && return 0
        sleep 0.2
    done
    return 1
}
# 截图 $1、在 $2（左 上 宽 高）上认后面几个词，认不全再截，最多十来秒；最后一张留着
until_reads() {
    for _ in $(seq 12); do
        shot "$1" && reads "$@" && return 0
        sleep 0.4
    done
    return 1
}
# 等到截图上认不出那几个词了
until_gone() {
    for _ in $(seq 12); do
        shot "$1" && ! reads "$@" && return 0
        sleep 0.4
    done
    return 1
}
# 按着 $1（虚拟键）按一下 $2
chord() { stage "key $1 down" "key $2" "key $1 up" >/dev/null; }
# 在地址栏打 $work 里的一页打开；给了 $2 的打 $2
go() {
    chord 11 4C
    stage "wait 150" "text ${2:-file:///Z:$work/$1}" "key 0D" >/dev/null
}
check() { if "${@:2}"; then ok "$1"; else bad "$1：没认出$missed"; fi; }

cat >"$work/form.html" <<'H'
<!doctype html><meta charset=utf-8><title>验收表单</title>
<style>body { margin: 0; font: 20px Arial; background: #fff } body > * { position: absolute; left: 20px; margin: 0 } input, select, button { font: 20px Arial }</style>
<h2 style="top:10px;font-size:28px">Order Form</h2>
<input id=n style="top:60px;width:300px"><input id=m style="top:110px;width:300px">
<label style="top:160px"><input type=checkbox id=c> Gift wrap</label>
<select id=s style="top:200px;width:120px"><option>Red</option><option>Green</option><option>Blue</option></select>
<button style="top:250px" onclick="done.textContent = `Sent ${n.value} and ${c.checked} and ${s.value}`">Submit</button>
<p id=done style="top:300px"></p><p id=echo style="top:340px"></p><p id=zoom style="top:380px"></p>
<a style="top:430px" href="two.html">Go to page two</a>
<div style="top:480px;height:3000px;width:10px;background:#ddd"></div><p style="top:3500px;height:200px">Bottom of page</p>
<script>
m.oninput = () => echo.textContent = "Pasted " + m.value
const tell = () => zoom.textContent = "Zoom " + Math.round(devicePixelRatio * 100)
onresize = tell; tell()
</script>
H
cat >"$work/two.html" <<'H'
<!doctype html><meta charset=utf-8><title>验收第二页</title><body style="font:24px Arial"><h1>Second Page</h1>
H
cat >"$work/get.html" <<'H'
<!doctype html><meta charset=utf-8><title>验收下载</title><body style="margin:0;font:24px Arial">
<a style="position:absolute;left:20px;top:20px" href="data.bin" download="data.bin">Get the file</a>
H
cat >"$work/video.html" <<'H'
<!doctype html><meta charset=utf-8><title>验收视频</title><body style="margin:0;font:20px Arial">
<script>
const names = { "vp9.webm": "Webm", "h264.mp4": "Silent", "sound.mp4": "Sound" }
Object.entries(names).forEach(([file, name], i) => {
    const v = document.createElement("video"), t = document.createElement("p")
    Object.assign(v, { muted: true, autoplay: true, loop: true, src: file })
    v.style = `position:absolute;left:20px;top:${20 + i * 220}px;width:320px;height:180px`
    t.style = `position:absolute;left:380px;top:${80 + i * 220}px`
    document.body.append(v, t)
    setInterval(() => t.textContent = `${name} ` + (v.error ? "error" : `frames ${v.getVideoPlaybackQuality().totalVideoFrames} end`), 200)
})
</script>
H

# 点「Continue」：这一下就是同意条款，只有 FIREFOX_TERMS=agreed 才走到这里
if [ -z "$agreed_profile" ]; then
    at=$("$work/screen" find "$work/terms.bmp" $window Continue | awk 'NR == 1 { print $(NF - 1), $NF }')
    [ -n "$at" ] && stage "move $at" "wait 200" "click $at" >/dev/null
    for _ in $(seq 15); do
        sleep 0.5
        shot agreed && read -r r1 g1 b1 <<<"$(dot agreed $((left + 70 * k)) $((top + 60 * k)))" && [ "$r1 $g1 $b1" = "224 32 32" ] && break
    done
    keep agreed "$window"
    [ "$r1 $g1 $b1" = "224 32 32" ] && ! reads agreed "$window" "Welcome to Firefox" && ok "点 Continue：条款页收起来，网页不再压暗" || bad "点 Continue：红块是 $r1 $g1 $b1"
fi

go form.html
until_title 验收表单 && ok "地址栏打字、回车：网页开了" || bad "地址栏打字：没开出那一页"

# 填表单：中文、勾、下拉框、按钮。下拉框的单子等画出来了再按，收起来了再点按钮（开着时点别处只会把它收起来）
stage "click $((left + 100 * k)) $((top + 75 * k))" "say 你好 Keainie" "click $((left + 30 * k)) $((top + 172 * k))" "click $((left + 60 * k)) $((top + 215 * k))" >/dev/null
until_reads list "$page" Blue
stage "key 28" "key 0D" >/dev/null
until_gone list "$page" Blue
stage "click $((left + 55 * k)) $((top + 267 * k))" >/dev/null
check "填表单、提交：中文、勾选、下拉框都对" until_reads form "$page" "Sent 你好" "Keainie and true and Green"
keep form "$window"

# 拖着选标题上的字，复制，粘到第二个框里
stage "left down $((left + 22 * k)) $((top + 26 * k))" "move $((left + 90 * k)) $((top + 28 * k))" "wait 100" "move $((left + 170 * k)) $((top + 28 * k))" "wait 100" \
    "left up $((left + 170 * k)) $((top + 28 * k))" "wait 300" >/dev/null
chord 11 43
stage "wait 500" "click $((left + 100 * k)) $((top + 125 * k))" "wait 100" >/dev/null
chord 11 56
check "拖选、Ctrl+C、Ctrl+V：粘进输入框了" until_reads paste "$page" "Pasted Order Form"

chord 11 BB
chord 11 BB
# 网页上写的是 devicePixelRatio：放大两档、缩回一档、还原
zooms=(120 109 100)
[ "$k" = 2 ] && zooms=(240 222 200)
until_reads zoom "$page" "Zoom ${zooms[0]}" && chord 11 BD && until_reads zoom "$page" "Zoom ${zooms[1]}" && chord 11 30 && until_reads zoom "$page" "Zoom ${zooms[2]}" &&
    ok "放大、缩小、还原（Ctrl 加、减、0）" || bad "放大缩小：没认出$missed"

chord 11 46
stage "wait 300" "text Gift" "key 0D" >/dev/null
check "查找（Ctrl+F）：找到一处" until_reads find "$left $((y + h - 60 * k)) $((w - 40 * k)) $((60 * k))" "of 1 match"
stage "key 1B" >/dev/null

# 火狐一格轮子最多滚一屏，这一页四屏多
stage "move $((left + 500 * k)) $((top + 300 * k))" "wheel -20" "wait 200" "wheel -20" "wait 200" "wheel -20" "wait 200" "wheel -20" "wait 200" "wheel -20" "wheel -20" >/dev/null
check "滚轮滚到底" until_reads wheel "$page" "Bottom of page"
# 回到顶上，点一下空的地方，查找时选中的那个词就不选了
stage "key 24" "wait 800" "click $((left + 600 * k)) $((top + 200 * k))" "wait 200" >/dev/null

# 右键菜单：四角是透明的，看得见底下的网页（黑的就是没照透明度混）
shot before
stage "rclick $((left + 600 * k)) $((top + 200 * k))" >/dev/null
if until_reads context "$((left + 590 * k)) $((top + 190 * k)) $((330 * k)) $((330 * k))" "Save Page As" "Take Screenshot" "Page Source"; then
    popup=$(stage windows | awk -v k="$k" '/^ *window/ && $7 == 1 && /\[Mozilla/ && $5 < 700 * k && $5 > 50 * k { print $3, $4, $5, $6; exit }')
    read -r px py pw _ <<<"$popup"
    under=$(dot before "$px" "$py") corner=$(dot context "$px" "$py") corner2=$(dot context $((px + pw - 1)) "$py")
    [ -n "$popup" ] && [ "$under" = "$corner" ] && [ "$under" = "$corner2" ] && ok "右键菜单，四角透明" ||
        bad "右键菜单四角：底下是 ${under}，左上角 ${corner}，右上角 ${corner2}（菜单在 ${popup:-没找到}）"
else
    bad "右键菜单：没认出$missed"
fi
keep context "$window"
stage "key 1B" "wait 200" "click $((x + 1268 * k)) $((y + 64 * k))" >/dev/null
check "右上角的主菜单" until_reads menu "$((x + w - 420 * k)) $((y + 80 * k)) $((420 * k)) $((h - 100 * k))" "New Private Window" "Settings" "Exit"
keep menu "$window"
stage "key 1B" "wait 200" >/dev/null
# 菜单还没收完就点，那一下只用来收菜单：机器忙时 200 毫秒不够，等它真的没了
until_gone menu "$((x + w - 420 * k)) $((y + 80 * k)) $((420 * k)) $((h - 100 * k))" "New Private Window" "Settings" "Exit"

stage "click $((left + 70 * k)) $((top + 442 * k))" >/dev/null
until_title 验收第二页 && chord 12 25 && until_title 验收表单 && chord 12 27 && until_title 验收第二页 &&
    ok "点链接，后退、前进（Alt+左、右）" || bad "点链接，后退、前进：停在 $(stage windows | awk '/^ *window/ && $7 == 1')"

# 标签：第二个标签开设置页，Ctrl+W 关；再开一个，点叉关。标签一个 225 宽，叉在右头
chord 11 54
go '' about:preferences
check "Ctrl+T 开新标签，设置页画得对" until_reads settings "$window" "Find in Settings" "Languages" "Privacy and security"
keep settings "$window"
chord 11 57
until_title 验收第二页 && ok "Ctrl+W 关标签" || bad "Ctrl+W：标签没关"
chord 11 54
go form.html
until_title 验收表单 && stage "click $((x + 482 * k)) $((y + 22 * k))" >/dev/null && until_title 验收第二页 && ok "点标签上的叉关掉" || bad "点标签上的叉：没关掉"

windows() { stage windows | awk -v k="$k" '/^ *window/ && $7 == 1 && /\[MozillaWindowClass\]/ && $5 > 700 * k' | wc -l | tr -d ' '; }
until_windows() {
    for _ in $(seq 60); do
        [ "$(windows)" = "$1" ] && return 0
        sleep 0.2
    done
    return 1
}
chord 11 4E
if until_windows 2; then
    sleep 1
    chord 11 57
    until_windows 1 && ok "Ctrl+N 开新窗口，关掉它，原来的还在" || bad "新窗口关不掉"
else
    bad "Ctrl+N：没开出新窗口"
fi

# 双击标签栏空着的地方：最大化，再双击还原
stage "double $((x + 856 * k)) $((y + 22 * k))" "wait 800" >/dev/null
big=$(place "$(titled 验收第二页)")
read -r _ _ bw bh <<<"$big"
stage "double $((860 * k)) $((18 * k))" "wait 800" >/dev/null
back=$(place "$(titled 验收第二页)")
[ "${bw:-0}" -ge $((1900 * k)) ] && [ "${bh:-0}" -ge $((1000 * k)) ] && [ "$back" = "$window" ] && ok "最大化、还原（双击标签栏）" ||
    bad "最大化是 ${big}，还原是 ${back}，原来 $window"

# 下载：点链接，问存不存时回车（存），文件一个字节不差
head -c 300000 /dev/urandom >"$work/data.bin"
go get.html
until_title 验收下载
stage "click $((left + 80 * k)) $((top + 35 * k))" >/dev/null
if until_reads ask "$window" "Save File"; then
    # 那个对话框故意先不理键盘一秒钟
    sleep 1.5
    stage "key 0D" >/dev/null
fi
got=
for _ in $(seq 40); do
    got=$(find "$KEAINIE_HOME"/base/drive_c/users/*/Downloads -name data.bin 2>/dev/null)
    [ -n "$got" ] && cmp -s "$got" "$work/data.bin" && break
    sleep 0.2
done
[ -n "$got" ] && cmp -s "$got" "$work/data.bin" && ok "下载：存进了 Downloads，一个字节不差" || bad "下载：${got:-没存下来}"
stage "key 1B" >/dev/null

# 视频：VP9 是火狐自己解的；H.264 找系统的解码器（msmpeg2vdec.dll）；带声音的 mp4 还要系统的 AAC（msauddecmft.dll）
if command -v ffmpeg >/dev/null; then
    make=(ffmpeg -v error -y -f lavfi -i "testsrc2=size=640x360:rate=30:duration=10")
    "${make[@]}" -c:v libvpx-vp9 -b:v 600k -deadline realtime -cpu-used 8 "$work/vp9.webm" &&
        "${make[@]}" -c:v libx264 -preset veryfast -pix_fmt yuv420p "$work/h264.mp4" &&
        "${make[@]}" -f lavfi -i "sine=440:duration=10" -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac "$work/sound.mp4" ||
        say "  片子没做出来"
    go video.html
    until_title 验收视频
    # 截图 $1 上三段片子各放了几幅，放不了的是 error，没认出的是 x；有没认出的就再截一张，最多几回
    frames() {
        local i one all=
        for _ in 1 2 3 4 5; do
            shot "$1" || continue
            all=
            for i in 0 1 2; do
                one=$("$work/screen" text "$work/$1.bmp" $((left + 370 * k)) $((top + 65 * k + i * 220 * k)) $((400 * k)) $((60 * k)) | tr '\n' ' ' | grep -oE '[0-9]+|error' | head -1)
                all="$all ${one:-x}"
            done
            case $all in *x*) ;; *) break ;; esac
        done
        echo "$all"
    }
    until_reads video "$page" Webm frames
    sleep 4
    read -r webm silent sound <<<"$(frames video)"
    sleep 2
    read -r webm2 silent2 sound2 <<<"$(frames video2)"
    keep video2 "$window"
    # 片子的名字、先放了几幅、后来几幅
    played() {
        case $2-$3 in
            *[!0-9-]*) bad "$1：先 $2 幅，后 $3 幅" ;;
            *) [ $(($3 - $2)) -ge 40 ] && ok "$1：过一会儿多走了 $(($3 - $2)) 幅" || bad "$1：先 $2 幅，后 $3 幅" ;;
        esac
    }
    played "放 WebM（VP9）" "$webm" "$webm2"
    colors=$("$work/screen" colors "$work/video2.bmp" $((left + 25 * k)) $((top + 25 * k)) $((300 * k)) $((170 * k)))
    [ "${colors:-0}" -ge 20 ] && ok "片子的画面有颜色（$colors 种）" || bad "片子的画面只有 ${colors:-0} 种颜色"
    played "放 H.264（没有声音的 mp4）" "$silent" "$silent2"
    played "放带声音的 mp4（H.264 加 AAC）" "$sound" "$sound2"
else
    say "  没测放视频：没有 ffmpeg，做不出片子"
fi

stage "key A4 down" "key 73" "key A4 up" >/dev/null
leaves
[ "$code" = 0 ] && [ -z "$left" ] && ok "用完 Alt+F4：退出码 0，没留下进程" || bad "用完 Alt+F4：退出码 ${code}，留下的进程：${left:-没有}"
