# shellcheck shell=bash disable=SC2034,SC2154
# Java 21（Temurin）加 jadx 1.5.7：编译运行；反编一个类、切页、开菜单，再把反编结果存盘
app_drive() {
    get jdk.zip https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_x64_windows_hotspot_21.0.13.1_2.zip 256:bbebea1469996b276683c9299c227b294f85c847039c82633218186a4ad4fbf2
    get jadx.zip https://github.com/skylot/jadx/releases/download/v1.5.7/jadx-gui-1.5.7-win.zip 256:996bf3e956d1eac7726899f8fe5d5c9fcdc05b36b3e97db46455ad81e1612bd5
    env_up
    unz "$A" "$DL/jdk.zip"
    unz "$A/jadx" "$DL/jadx.zip"
    local j=("$A"/jdk-*) jar=("$A"/jadx/lib/*all*.jar)
    printf 'public class H { public static void main(String[] a) throws Exception { java.nio.file.Files.writeString(java.nio.file.Path.of("C:/w/h.txt"), "hi " + 6 * 7); } }\n' >"$W/H.java"
    step 编译运行
    cli 200 "${j[0]}/bin/javac.exe" -d "C:\\w" "C:\\w\\H.java" || die "javac 失败"
    cli 100 "${j[0]}/bin/java.exe" -cp "C:\\w" H || die "java 失败"
    start "${j[0]}/bin/javaw.exe" -jar "$(win "${jar[0]}")" -d "C:\\w\\src" "C:\\w\\H.class"
    step "jadx 主窗口"
    waitwin 90 'jadx' 600
    sleep 10
    shot 1
}
app_check() {
    step 核对
    waitfile 10 "$W/h.txt"
    [ "$(cat "$W/h.txt")" = "hi 42" ] || die "java 写的不对"
    step "jadx 全部存盘"
    do_ "click 512 883" "wait 1500" "click 345 178" "wait 1500"
    do_ "click 386 508" "wait 3000"
    sleep 4
    shot 3
    key 0D
    sleep 5
    shot 4
    local i=0 f=''
    while [ -z "$f" ]; do
        f=$(find "$C" -name H.java -newer "$W/H.java" | head -n 1)
        i=$((i + 1))
        [ "$i" -lt 30 ] || die "jadx 没存出 H.java"
        sleep 1
    done
    cp "$f" "$OUT/H.jadx.java"
    grep -q 'class H' "$f" || die "反编出来的不对"
    pass "javac、java 通；jadx 反编并存出 H.java"
}
