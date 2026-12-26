# shellcheck shell=bash disable=SC2034,SC2154
# Chrome for Testing 159.0.8154.112：开网页、填表单、下载。官方不公布摘要，钉的是 12-26 下到的那份算出来的
app_drive() {
    get chrome.zip https://storage.googleapis.com/chrome-for-testing-public/159.0.8154.112/win64/chrome-win64.zip 256:15213afbf51b58d415731ad42d53fac7e2151b534c4325c2b14c5899e9ca9f31
    env_up
    unz "$A" "$DL/chrome.zip"
    cat >"$W/t.html" <<'HTML'
<!doctype html><meta charset=utf-8><title>m12form</title>
<form onsubmit="var a=document.createElement('a');a.href=window.URL.createObjectURL(new Blob(['got '+q.value]));a.download='form.txt';document.body.appendChild(a);a.click();return false"><input id=q autofocus><button>go</button></form>
HTML
    start "$A/chrome-win64/chrome.exe" --no-first-run --no-default-browser-check --mute-audio '--user-data-dir=C:\w\prof' 'file:///C:/w/t.html'
    waitwin 90 'Chrome_WidgetWin|m12form' 400
    sleep 10
    step 填表单
    type_ hello
    key 0D
    sleep 5
    shot 1
}
app_check() {
    step 核对
    local f
    f=$(find "$C/users" -name form.txt 2>/dev/null | head -n 1)
    [ -n "$f" ] || die "没下到 form.txt"
    waitfile 10 "$f"
    [ "$(cat "$f")" = "got hello" ] || die "下到的内容不对"
    pass "开网页、填表单、下载"
}
