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
