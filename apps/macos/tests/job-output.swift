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
}
