import Foundation

// swiftc -D JOB_OUTPUT_TEST apps/macos/{main,tests/job-output}.swift -o "$TMPDIR/job-output"
func testJobOutput() {
    let eof = JobOutput.Signal.data(Data())
    let tail = Data("最后一条".utf8)

    // 退出先到，之后才收到跨块的汉字和没有换行的末行。
    var first = JobOutput()
    precondition(first.receive(.exited(7)) == [.waitForEOF])
    precondition(first.receive(.data(tail.prefix(1))).isEmpty)
    precondition(first.receive(.data(tail.dropFirst())).isEmpty)
    precondition(first.receive(eof) == [.show("最后一条\n"), .finish(7)])
    precondition(first.receive(.timeout).isEmpty)
    precondition(first.receive(.exited(0)).isEmpty)

    // EOF 先到，事件不显示，残行立即显示，等待退出码。
    var second = JobOutput()
    let lines = "准备\n{\"event\":\"launched\"}\n{\"event\":\"other\"}\n完成"
    precondition(second.receive(.data(Data(lines.utf8))) == [.launched, .show("准备\n")])
    precondition(second.receive(eof) == [.show("完成\n")])
    precondition(second.receive(eof).isEmpty)
    precondition(second.receive(.exited(0)) == [.finish(0)])

    // 写端未关，合成超时信号，不实际等待。
    var held = JobOutput()
    precondition(held.receive(.timeout).isEmpty)
    precondition(held.receive(.exited(0)) == [.waitForEOF])
    precondition(held.receive(.data(tail)).isEmpty)
    precondition(held.receive(.timeout) == [.show("最后一条\n"), .finish(0)])
    precondition(held.receive(.data(tail)).isEmpty)
    precondition(held.receive(eof).isEmpty)

    var failed = JobOutput()
    precondition(failed.receive(eof).isEmpty)
    precondition(failed.receive(.exited(-1)) == [.finish(-1)])
    // 临时设 5 字节，裁剪点在“中”的三个字节中间；下一行仍可从头显示。
    var small = JobOutput(lineByteLimit: 5)
    guard small.receive(.data(Data("ABC中".utf8))).isEmpty,
          small.receive(.data(Data("文".utf8))).isEmpty,
          small.receive(.data(Data("\nok\n".utf8))) == [.show("（本行前文已省略）文\nok\n")] else {
        FileHandle.standardError.write(Data("超限残行没有保留可解码的尾部和下一行\n".utf8))
        exit(1)
    }
    let event = "{\"event\":\"launched\"}"
    var events = JobOutput(lineByteLimit: event.utf8.count)
    precondition(events.receive(.data(Data("普通行前缀".utf8))).isEmpty)
    precondition(events.receive(.data(Data(event.utf8))).isEmpty)
    // 超限普通行不可从留下的 JSON 尾部伪造启动；下一条完整协议事件仍照常识别。
    precondition(events.receive(.data(Data(("\n" + event + "\n").utf8))) ==
                 [.launched, .show("（本行前文已省略）" + event + "\n")])
    var unfinished = JobOutput(lineByteLimit: 4)
    precondition(unfinished.receive(.data(Data("1234".utf8))).isEmpty)
    precondition(unfinished.receive(.data(Data("56".utf8))).isEmpty)
    precondition(unfinished.receive(.exited(1)) == [.waitForEOF])
    precondition(unfinished.receive(.timeout) == [.show("（本行前文已省略）3456\n"), .finish(1)])

    // 进程成功却只拿到半张表：不能跳过确认直接启动。
    let goodPlan = #"{"kind":"exe","env":"a","env_state":"create","reason":"new"}"#
    precondition(Recovery.plan((0, goodPlan, "")) != nil)
    precondition(Recovery.plan((1, goodPlan, "")) == nil)
    precondition(Recovery.plan((0, goodPlan, ""), withDocument: true) == nil)
    precondition(Recovery.plan((0, "{}", "")) == nil)
    precondition(Recovery.plan((0, #"{"kind":"reg","env":"","env_state":"choose","reason":"none","registry":{}}"#, "")) != nil)
    precondition(Recovery.plan((0, #"{"kind":"reg","env":"","env_state":"choose","reason":"none"}"#, "")) == nil)
    let eject = #"{"event":"disc_eject_failed","mount":"/Users/秘密"}"#
    let disc: [String: Any] = ["kind": "iso", "disc": ["newly_mounted": true]]
    precondition(Recovery.discWarning(disc, stderr: "warning\n" + eject + "\n") == tr("recovery.eject"))
    precondition(Recovery.discWarning(disc, stderr: "warning") == nil)
    precondition(Recovery.discWarning(["kind": "iso", "disc": ["newly_mounted": false]], stderr: eject) == nil)
    precondition(Recovery.discWarning(["kind": "exe"], stderr: eject) == nil)

    // 只从预览错误的末行认分类，不拿译文、路径或事件携带的命令执行。
    let frame = #"{"event":"recovery","kind":"component","command":"delete"}"#
    let preview = Recovery.preview((1, "", "错误：已损坏\n" + frame + "\n"))
    precondition(preview.detail == "已损坏" && preview.problem?.kind.inspection == ["doctor"])
    precondition(Recovery.preview((1, "", "错误：别的错")).detail == "别的错")
    precondition(Recovery.preview((1, "", frame + "\nunknown")).problem == nil)
    precondition(Recovery.preview((0, "", frame)).problem == nil)
    precondition(Recovery.preview((-1, "", "")).problem?.kind == .helper)
    precondition(Recovery.Kind.environment.inspection == ["env", "list"])
    precondition(Recovery.Kind.rosetta.inspection == nil && Recovery.rosettaCommand == "softwareupdate --install-rosetta")
    precondition(Recovery.Kind.arch.inspection == nil)
    precondition(Recovery(kind: .file, code: nil).canChooseFile)
    precondition(!Recovery(kind: .environment, code: nil).canChooseFile)

    // ADR 0395：两段送来的退出事件，取程序的 78，不取 CLI 的 1。路径、姓名、译文都不能进摘要。
    var crash = JobOutput()
    let stream = """
    {"event":"launched","graphics":"dxmt","runtime_kind":"base","log":"/Users/秘密/log"}
    {"event":"recovery","kind":"exit","code":78,"note":"/Users/秘密","summary":"恶意"}
    """
    for byte in stream.utf8 { _ = crash.receive(.data(Data([byte]))) }
    _ = crash.receive(.exited(1))
    _ = crash.receive(.timeout)
    let problem = crash.problem(status: 1, launched: true)
    precondition(problem?.summary(graphics: crash.graphics, runtime: crash.runtime) == "Keainie runtime=base graphics=dxmt exit=78")
    precondition(problem?.summary(graphics: "/Users/秘密", runtime: "private-env") == "Keainie runtime=- graphics=- exit=78")
    precondition(problem?.message == tr("recovery.exit"))
    precondition(crash.problem(status: 0, launched: true) == problem)
    // 用户自己关掉安装包：说没有装完，不说「没有正常结束」，也不给诊断
    let crashed = problem?.notice(cancelled: nil, graphics: "dxmt", runtime: "base")
    precondition(crashed?.title == tr("recovery.exit") && crashed?.detail == "")
    precondition(crashed?.summary == "Keainie runtime=base graphics=dxmt exit=78")
    let closed = problem?.notice(cancelled: "7z.exe", graphics: "dxmt", runtime: "base")
    precondition(closed?.title == tr("run.installer_closed", "7z.exe") && closed?.title.contains("7z.exe") == true)
    precondition(closed?.detail == tr("run.installer_closed_info") && closed?.summary == nil)
    for badCode in ["true", "-1", "256", "1.25", #""/Users/a""#] {
        var malformed = JobOutput()
        _ = malformed.receive(.data(Data("{\"event\":\"recovery\",\"kind\":\"exit\",\"code\":\(badCode)}\n".utf8)))
        precondition(malformed.recovery == nil)
        precondition(malformed.problem(status: 9, launched: true)?.summary(graphics: nil) == "Keainie runtime=- graphics=- exit=-")
    }
    var skipped = JobOutput()
    _ = skipped.receive(.data(Data("{\"event\":\"recovery\",\"kind\":\"launcher\"}\n".utf8)))
    precondition(skipped.problem(status: 0, launched: true)?.kind == .launcher)
    let retry = Recovery(kind: .download, code: nil)
    precondition(retry.canRetry(launched: false, plainOpen: true))
    precondition(!retry.canRetry(launched: true, plainOpen: true))
    precondition(!retry.canRetry(launched: false, plainOpen: false))
    precondition(retry.summary(graphics: "dxmt") == nil)

    // 安装包装好后建了 Mac 启动器（B60，ADR 0103）：带上 App 的位置
    var installed = JobOutput()
    let created = "{\"event\":\"launcher_created\",\"app\":\"/Users/a/Applications/Keainie/记事本 \\\"Pro\\\".app\"}\n"
    precondition(installed.receive(.data(Data(created.utf8)))
                 == [.launchersCreated(["/Users/a/Applications/Keainie/记事本 \"Pro\".app"])])
    // 没带位置、位置不是绝对路径的不认，也不显示
    var bad = JobOutput()
    precondition(bad.receive(.data(Data("{\"event\":\"launcher_created\"}\n".utf8))).isEmpty)
    precondition(bad.receive(.data(Data("{\"event\":\"launcher_created\",\"app\":\"x.app\"}\n".utf8))).isEmpty)

}
