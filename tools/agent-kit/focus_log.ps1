# Logs every change of the foreground window, and every jump of the mouse
# pointer of 200+ pixels between two 20 ms samples (a hand moving the mouse
# rarely does that; a game warping it to the centre does). Read-only.
# powershell -File tools/agent-kit/focus_log.ps1 <log path> <minutes>
param([Parameter(Mandatory = $true)][string]$Log, [int]$Minutes = 25)

Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class FocusProbe {
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X; public int Y; }
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
}
"@

function Describe([IntPtr]$h) {
    $sb = New-Object System.Text.StringBuilder 256
    [void][FocusProbe]::GetWindowText($h, $sb, 256)
    $procId = [uint32]0
    [void][FocusProbe]::GetWindowThreadProcessId($h, [ref]$procId)
    $name = (Get-Process -Id $procId -ErrorAction SilentlyContinue).ProcessName
    "$name (pid $procId) '$($sb.ToString())'"
}

function Write-Line([string]$text) {
    $line = "{0:HH:mm:ss.fff}  {1}" -f (Get-Date), $text
    Add-Content -Path $Log -Value $line -Encoding UTF8
}

Write-Line "start"
$end = (Get-Date).AddMinutes($Minutes)
$last = [IntPtr]::Zero
$p = New-Object FocusProbe+POINT
[void][FocusProbe]::GetCursorPos([ref]$p)
$lx = $p.X; $ly = $p.Y
while ((Get-Date) -lt $end) {
    $h = [FocusProbe]::GetForegroundWindow()
    if ($h -ne $last) {
        Write-Line ("FOREGROUND  " + (Describe $h))
        $last = $h
    }
    if ([FocusProbe]::GetCursorPos([ref]$p)) {
        $dx = $p.X - $lx; $dy = $p.Y - $ly
        if ([math]::Sqrt($dx * $dx + $dy * $dy) -ge 200) {
            Write-Line ("MOUSE JUMP  ({0},{1}) -> ({2},{3})  foreground: {4}" -f $lx, $ly, $p.X, $p.Y, (Describe $h))
        }
        $lx = $p.X; $ly = $p.Y
    }
    Start-Sleep -Milliseconds 20
}
Write-Line "end"
