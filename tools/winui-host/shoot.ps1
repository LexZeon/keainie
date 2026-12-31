# SPDX-License-Identifier: MIT
# 把 cases/*.xaml 各开一遍，截窗口那一块，连同 .out 放进 shots/
Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Force shots | Out-Null
foreach ($c in Get-ChildItem cases/*.xaml) {
    $x = "$pwd\shots\$($c.Name)"; Copy-Item $c $x
    $p = Start-Process out/host.exe -ArgumentList "`"$x`"", 800, 500, 5 -PassThru
    Start-Sleep 6
    $b = New-Object Drawing.Bitmap 800, 500
    [Drawing.Graphics]::FromImage($b).CopyFromScreen(40, 40, 0, 0, $b.Size)
    $b.Save("$pwd\shots\$($c.BaseName).png")
    if (!$p.WaitForExit(8000)) { $p.Kill() }
    "$($c.BaseName) $($p.ExitCode)"; Get-Content ([IO.Path]::ChangeExtension($x, '.out')) -ErrorAction SilentlyContinue
}
