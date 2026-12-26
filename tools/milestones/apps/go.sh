# shellcheck shell=bash disable=SC2034,SC2154
# Go 1.27.5：go run 一个程序
app_drive() {
    get go.zip https://go.dev/dl/go1.27.5.windows-amd64.zip 256:d32fac0b088b92c35df5c230fd5e8a71f3b68c5196c5c53dd349cbcb989e1847
    env_up
    unz "$A" "$DL/go.zip"
    printf 'package main\nimport "os"\nfunc main(){os.WriteFile("C:/w/hello.txt",[]byte("hello base"),0644)}\n' >"$W/hello.go"
    step 做
    cli 400 "$A/go/bin/go.exe" run "C:\\w\\hello.go" || die "go run 失败"
}
app_check() {
    step 核对
    waitfile 10 "$W/hello.txt"
    [ "$(cat "$W/hello.txt")" = "hello base" ] || die 写的不对
    pass "go run 编出来的程序写了文件"
}
