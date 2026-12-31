# Runs a test script on a private desktop, so its windows never cover yours or take your keys:
#   .\tests\hidden.ps1 .\tests\features.ps1 -Executable .\target\release\AppStackClassic.exe
param([Parameter(Mandatory)][string]$Script, [int]$Timeout = 120, [Parameter(ValueFromRemainingArguments)][string[]]$Rest = @())
$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class HiddenDesktop {
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct Startup { public int Size; public string Reserved, Desktop, Title; public int X, Y, Width, Height, Columns, Rows, Fill, Flags; public short Show, Reserved2; public IntPtr Reserved3, Input, Output, Error; }
    [StructLayout(LayoutKind.Sequential)] struct Started { public IntPtr Process, Thread; public int ProcessId, ThreadId; }
    [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr mode, int flags, uint access, IntPtr security);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool CreateProcess(string application, string command, IntPtr process, IntPtr thread, bool inherit, int flags, IntPtr environment, string directory, ref Startup startup, out Started started);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
    [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr process, out uint code);
    [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr process, uint code);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    public static uint Run(string command, string directory, int seconds) {
        string name = "AppStackTests" + Guid.NewGuid().ToString("N");
        IntPtr desktop = CreateDesktop(name, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);
        if (desktop == IntPtr.Zero) throw new System.ComponentModel.Win32Exception();
        try {
            Startup startup = new Startup();
            startup.Size = Marshal.SizeOf(typeof(Startup));
            startup.Desktop = "winsta0\\" + name;
            Started started;
            if (!CreateProcess(null, command, IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, directory, ref startup, out started)) throw new System.ComponentModel.Win32Exception();
            try {
                if (WaitForSingleObject(started.Process, (uint)seconds * 1000) != 0) { TerminateProcess(started.Process, 1); throw new Exception("The test did not finish in " + seconds + " seconds"); }
                uint code; GetExitCodeProcess(started.Process, out code);
                return code;
            } finally { CloseHandle(started.Thread); CloseHandle(started.Process); }
        } finally { CloseDesktop(desktop); }
    }
}
'@
$log = [IO.Path]::GetTempFileName()
try {
    $arguments = foreach ($value in $Rest) { if ($value -match '^-[A-Za-z]+$') { $value } else { "'" + $value.Replace("'","''") + "'" } }
    $inner = "try { & { & '$((Resolve-Path $Script).Path)' $arguments } *>&1 | Out-File '$log' -Encoding utf8 -Width 400 } catch { `$_ | Out-File '$log' -Encoding utf8 -Append; exit 1 }"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($inner))
    $code = [HiddenDesktop]::Run("powershell.exe -NoProfile -ExecutionPolicy Bypass -EncodedCommand $encoded", (Get-Location).Path, $Timeout)
} finally {
    Get-Content $log -Encoding UTF8
    Remove-Item $log
}
exit $code
