# SPDX-License-Identifier: MIT
# 文档「System.Console.ReadKey(Boolean)」。按一次上箭头，记录返回的键或异常类型。
try {
    [Console]::Error.WriteLine("IsInputRedirected={0} IsOutputRedirected={1}",
        [Console]::IsInputRedirected, [Console]::IsOutputRedirected)
    [Console]::Error.WriteLine("ReadKey")
    $key = [Console]::ReadKey($true)
    [Console]::Error.WriteLine("Key={0} Char={1} Modifiers={2}",
        $key.Key, [int]$key.KeyChar, $key.Modifiers)
} catch {
    [Console]::Error.WriteLine($_.Exception.GetBaseException().GetType().FullName)
}
[Console]::Error.WriteLine("END")
