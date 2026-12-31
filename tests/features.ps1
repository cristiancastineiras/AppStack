# Drives folder stacks, type to search, the launcher, global shortcuts and --add in a real process.
param([string]$Executable = (Join-Path $PSScriptRoot '..\target\debug\AppStackClassic.exe'), [ValidateSet('System','Light','Dark')][string]$Theme = 'System')
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'smoke.ps1') -Executable $Executable -HelpersOnly
if (-not ('AppStackHotkey' -as [type])) {
    Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class AppStackHotkey {
    [DllImport("user32.dll")] static extern bool RegisterHotKey(IntPtr window, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr window, int id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent, IntPtr previous, string className, string title);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] static extern bool AttachThreadInput(uint thread, uint to, bool attach);
    [DllImport("user32.dll")] static extern bool GetKeyboardState(byte[] keys);
    [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] keys);
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr first, IntPtr second);
    [DllImport("user32.dll", EntryPoint="SendMessageW", CharSet=CharSet.Unicode)] static extern IntPtr ReadText(IntPtr window, uint message, IntPtr length, System.Text.StringBuilder text);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    public static string Text(IntPtr window) {
        System.Text.StringBuilder text = new System.Text.StringBuilder(256);
        ReadText(window, 13, new IntPtr(256), text);
        return text.ToString();
    }
    public static bool Free(uint modifiers, uint key) {
        if (!RegisterHotKey(IntPtr.Zero, 77, modifiers, key)) return false;
        UnregisterHotKey(IntPtr.Zero, 77);
        return true;
    }
    public static IntPtr Dispatcher(string title, int process) {
        IntPtr window = IntPtr.Zero;
        while ((window = FindWindowEx(IntPtr.Zero, window, null, title)) != IntPtr.Zero) {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner == process) return window;
        }
        throw new Exception("Dispatcher window was not found");
    }
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr first, IntPtr second);
    [DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll")] static extern uint GetMenuState(IntPtr menu, uint item, uint flags);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetMenuString(IntPtr menu, uint item, System.Text.StringBuilder text, int length, uint flags);
    // Moves down an open menu until the command is highlighted, and only then accepts it.
    public static void Choose(IntPtr popupMenu, IntPtr owner, string command) {
        IntPtr menu = SendMessage(popupMenu, 0x1E1, IntPtr.Zero, IntPtr.Zero);
        for (int press = 0; press < 40; press++) {
            for (uint item = 0; item < GetMenuItemCount(menu); item++) {
                System.Text.StringBuilder text = new System.Text.StringBuilder(256);
                GetMenuString(menu, item, text, 256, 0x400);
                if (text.ToString() == command && (GetMenuState(menu, item, 0x400) & 0x80) != 0) {
                    PostMessage(owner, 0x100, new IntPtr(13), IntPtr.Zero);
                    return;
                }
            }
            PostMessage(owner, 0x100, new IntPtr(40), IntPtr.Zero);
            System.Threading.Thread.Sleep(50);
        }
        PostMessage(owner, 0x100, new IntPtr(27), IntPtr.Zero);
        throw new Exception("The menu does not offer: " + command);
    }
    // Holds the modifiers only in the state the target thread sees; nothing is typed for real.
    public static void Press(IntPtr window, byte[] held, byte key) {
        uint process, target = GetWindowThreadProcessId(window, out process), own = GetCurrentThreadId();
        if (!AttachThreadInput(own, target, true)) throw new Exception("Could not share the keyboard state");
        byte[] before = new byte[256];
        GetKeyboardState(before);
        try {
            byte[] keys = new byte[256];
            foreach (byte modifier in held) keys[modifier] = 0x80;
            SetKeyboardState(keys);
            SendMessage(window, 0x100, new IntPtr(key), IntPtr.Zero);
        } finally { SetKeyboardState(before); AttachThreadInput(own, target, false); }
    }
}
'@
}

$Executable = (Resolve-Path $Executable).Path
$root = Join-Path (Split-Path (Split-Path $Executable)) ('features-' + [guid]::NewGuid().ToString())
$files = Join-Path $root 'Stack'
New-Item -ItemType Directory -Path (Join-Path $files 'Inner folder') -Force | Out-Null
foreach ($name in @('page 10.txt','page 9.txt','Informe Señal.txt')) { [IO.File]::WriteAllText((Join-Path $files $name),$name) }
[IO.File]::WriteAllText((Join-Path $files 'Inner folder\deep file.txt'),'deep')
[IO.File]::WriteAllText((Join-Path $files 'secret.txt'),'hidden')
(Get-Item (Join-Path $files 'secret.txt')).Attributes = 'Hidden'
$marker = Join-Path $root 'launched.txt'
$workId = [guid]::NewGuid().ToString()
$toolsId = [guid]::NewGuid().ToString()
$system = Join-Path $env:WINDIR 'System32'
$configuration = @{schema_version=2;settings=@{show_tray=$false;check_updates=$false;popup_theme=$Theme;launcher_hotkey='Ctrl+Alt+Shift+F9'};groups=@(
    @{id=$workId;name='Work';hotkey='Ctrl+Alt+Shift+F8';appearance=@{columns=4;show_labels=$true;accent='#22AA66'};entries=@(
        @{id=[guid]::NewGuid().ToString();name='Command Prompt';target=@{kind='Application';value=$env:ComSpec};arguments='/d /c exit'},
        @{id=[guid]::NewGuid().ToString();name='Stack';show_contents=$true;target=@{kind='Application';value=$files}},
        @{id=[guid]::NewGuid().ToString();name='Tools';target=@{kind='Group';value=$toolsId}}
    )},
    @{id=$toolsId;name='Tools';entries=@(
        @{id=[guid]::NewGuid().ToString();name='Launch marker';target=@{kind='Application';value=$env:ComSpec};arguments=('/d /c echo searched>"' + $marker + '"')},
        @{id=[guid]::NewGuid().ToString();name='Paint';target=@{kind='Application';value=(Join-Path $system 'mspaint.exe')}}
    )}
)}
$configPath = Join-Path $root 'appstack.json'
[IO.File]::WriteAllText($configPath,($configuration | ConvertTo-Json -Depth 12),(New-Object Text.UTF8Encoding($false)))
$profileArguments = @('--data-dir',('"' + $root + '"'))

function Send-AppStack([string[]]$Arguments) {
    $forward = Start-Process $Executable -ArgumentList ($Arguments + $profileArguments) -PassThru
    if (-not $forward.WaitForExit(10000)) { throw ('Forwarding timed out: ' + $Arguments) }
}
function Get-List([IntPtr]$Popup) {
    $viewport = [AppStackSmokeV2]::FindWindowEx($Popup,[IntPtr]::Zero,'AppStack.Viewport','Applications')
    $list = [AppStackSmokeV2]::FindWindowEx($viewport,[IntPtr]::Zero,'SysListView32','Applications')
    if ($list -eq [IntPtr]::Zero) { throw 'Popup list was not found' }
    $list
}
function Wait-Item([string]$Name) {
    try { [AppStackSmokeV2]::WaitFor([Func[bool]]{ return [AppStackList]::Find($list,$Name) -gt 0 },$process.Id,5000) }
    catch { throw ('The popup never showed "' + $Name + '"') }
}
function Send-Text([string]$Text) {
    foreach ($character in $Text.ToCharArray()) { [AppStackSmokeV2]::PostMessage($list,0x102,[IntPtr][int]$character,[IntPtr]::Zero) | Out-Null }
}
function Send-Key([int]$Key) { [AppStackSmokeV2]::PostMessage($list,0x100,[IntPtr]$Key,[IntPtr]::Zero) | Out-Null }
function Save-Picture([IntPtr]$Window,[string]$Name) { Start-Sleep -Milliseconds 350; [AppStackSmokeV2]::Screenshot($Window,(Join-Path $root ($Name + '.png'))) }

$process = $null
try {
    if (-not [AppStackHotkey]::Free(7,0x77) -or -not [AppStackHotkey]::Free(7,0x78)) { throw 'The test shortcuts are already in use' }
    $process = Start-Process $Executable -ArgumentList $profileArguments -PassThru -RedirectStandardError (Join-Path $root 'stderr.log')
    $manager = [AppStackSmokeV2]::WaitWindow('AppStack.Manager',[IO.Path]::GetFileNameWithoutExtension($Executable),$process.Id)
    [AppStackSmokeV2]::WaitFor([Func[bool]]{ return -not [AppStackHotkey]::Free(7,0x77) -and -not [AppStackHotkey]::Free(7,0x78) },$process.Id,5000)

    Send-AppStack @('--group',$workId,'--position','800,800')
    $popup = [AppStackSmokeV2]::WaitWindow('AppStack.Popup','Work',$process.Id)
    $list = Get-List $popup
    Wait-Item 'Stack'
    Save-Picture $popup 'group'
    [AppStackList]::Invoke($list,'Stack')
    if ([AppStackSmokeV2]::WaitWindow('AppStack.Popup','Stack',$process.Id) -ne $popup) { throw 'The folder opened outside its popup' }
    Wait-Item 'page 10.txt'
    if ([AppStackList]::Find($list,'secret.txt') -gt 0) { throw 'A hidden file is shown' }
    if ([AppStackList]::Find($list,'Inner folder') -ne 1) { throw 'Folders do not come first' }
    if ([AppStackList]::Find($list,'page 9.txt') -gt [AppStackList]::Find($list,'page 10.txt')) { throw 'Files are not in natural order' }
    Save-Picture $popup 'folder'
    [AppStackList]::Invoke($list,'Inner folder')
    Wait-Item 'deep file.txt'
    Send-Key 27
    Wait-Item 'page 10.txt'
    Send-Text 'senal'
    Wait-Item 'Informe Señal.txt'
    if ([AppStackList]::Find($list,'page 10.txt') -gt 0) { throw 'The search kept files that do not match' }
    Save-Picture $popup 'folder-search'
    Send-Key 27
    Wait-Item 'page 10.txt'
    Send-Key 27
    Wait-Item 'Command Prompt'

    Send-Text 'zzz'
    [AppStackSmokeV2]::WaitFor([Func[bool]]{ return [AppStackList]::Find($list,'Command Prompt') -lt 1 },$process.Id,5000)
    Save-Picture $popup 'no-matches'
    Send-Key 27
    Wait-Item 'Command Prompt'
    Send-Key 27
    [AppStackSmokeV2]::WaitClosed($popup,$process.Id)

    Send-AppStack @('--launcher')
    $popup = [AppStackSmokeV2]::WaitWindow('AppStack.Popup','Type to search',$process.Id)
    $list = Get-List $popup
    Wait-Item 'Tools'
    Save-Picture $popup 'launcher'
    Send-Text 'pai'
    Wait-Item 'Paint'
    Save-Picture $popup 'launcher-search'
    Send-Key 27
    Wait-Item 'Work'
    Send-Key 27
    [AppStackSmokeV2]::WaitClosed($popup,$process.Id)

    $dispatcher = [AppStackHotkey]::Dispatcher(([IO.Path]::GetFileNameWithoutExtension($Executable) + ' dispatcher'),$process.Id)
    foreach ($hotkey in @(@(0,'Type to search'),@(1,'Work'))) {
        [AppStackSmokeV2]::PostMessage($dispatcher,0x312,[IntPtr]$hotkey[0],[IntPtr]::Zero) | Out-Null
        $popup = [AppStackSmokeV2]::WaitWindow('AppStack.Popup',$hotkey[1],$process.Id)
        [AppStackSmokeV2]::PostMessage($dispatcher,0x312,[IntPtr]$hotkey[0],[IntPtr]::Zero) | Out-Null
        [AppStackSmokeV2]::WaitClosed($popup,$process.Id)
    }

    foreach ($form in @(@(102,'Edit group','group-editor'),@(401,'Preferences','preferences'))) {
        [AppStackSmokeV2]::PostMessage($manager,0x111,[IntPtr]$form[0],[IntPtr]::Zero) | Out-Null
        $window = [AppStackSmokeV2]::WaitWindow('AppStack.Form',$form[1],$process.Id)
        if (-not [AppStackHotkey]::Free(7,0x77)) { throw 'Shortcuts stay taken while a form can record them' }
        if ($form[1] -eq 'Preferences') { [AppStackLayoutV4]::SelectTab($window,'Integration') }
        Save-Picture $window $form[2]
        $field = [AppStackSmokeV2]::FindWindowEx($window,[IntPtr]::Zero,'Edit',$(if ($form[1] -eq 'Preferences') { 'Ctrl+Alt+Shift+F9' } else { 'Ctrl+Alt+Shift+F8' }))
        if ($field -eq [IntPtr]::Zero) { throw 'The shortcut field does not show its shortcut' }
        # Plain letters are not a global shortcut, so they change nothing.
        foreach ($press in @(@(@(17,18),68,'Ctrl+Alt+D'),@(@(16),65,'Ctrl+Alt+D'),@(@(),0x75,'F6'),@(@(),8,''))) {
            [AppStackHotkey]::Press($field,[byte[]]$press[0],$press[1])
            if ([AppStackHotkey]::Text($field) -ne $press[2]) { throw ('The shortcut field shows "' + [AppStackHotkey]::Text($field) + '" instead of "' + $press[2] + '"') }
        }
        [AppStackSmokeV2]::PostMessage($window,0x111,[IntPtr]2,[IntPtr]::Zero) | Out-Null
        [AppStackSmokeV2]::WaitClosed($window,$process.Id)
        [AppStackSmokeV2]::WaitFor([Func[bool]]{ return -not [AppStackHotkey]::Free(7,0x77) },$process.Id,5000)
    }

    # The menu --add opens takes its keys from the window that owns it.
    $added = Join-Path $files 'page 9.txt'
    $forward = Start-Process $Executable -ArgumentList ($profileArguments + @('--add',('"' + $added + '"'),('"' + $files + '"'))) -PassThru
    [AppStackHotkey]::Choose([AppStackSmokeV2]::WaitWindow('#32768',$null,$process.Id),$manager,'Tools')
    $popup = [AppStackSmokeV2]::WaitWindow('AppStack.Popup','Tools',$process.Id)
    $forward.WaitForExit(10000) | Out-Null
    $saved = Get-Content $configPath -Raw -Encoding UTF8 | ConvertFrom-Json
    $entries = @($saved.groups | Where-Object name -eq 'Tools')[0].entries
    if ($entries.Count -ne 4 -or $entries[2].target.value -ne $added -or $entries[2].show_contents -or -not $entries[3].show_contents) { throw '--add did not add the file and the folder' }
    $list = Get-List $popup
    Wait-Item 'Stack'
    Save-Picture $popup 'added'

    # The first arrow selects the first item, so this is the third item's own menu.
    foreach ($step in 1..3) { Send-Key 39 }
    [AppStackSmokeV2]::PostMessage($list,0x7B,$list,[IntPtr](-1)) | Out-Null
    [AppStackHotkey]::Choose([AppStackSmokeV2]::WaitWindow('#32768',$null,$process.Id),$popup,'Remove from this group')
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while (@((Get-Content $configPath -Raw -Encoding UTF8 | ConvertFrom-Json).groups | Where-Object name -eq 'Tools')[0].entries.Count -ne 3) {
        if ($timer.ElapsedMilliseconds -gt 5000) { throw 'The application was not removed' }
        Start-Sleep -Milliseconds 50
    }
    $popup = [AppStackSmokeV2]::WaitWindow('AppStack.Popup','Tools',$process.Id)
    $list = Get-List $popup
    if ([AppStackList]::Find($list,'page 9') -gt 0 -or [AppStackList]::Find($list,'Stack') -lt 1) { throw 'The wrong application was removed' }
    if (-not (Test-Path $added)) { throw 'Removing an application deleted its file' }

    # Last, because the console it opens takes the foreground from any popup.
    Send-Text 'mark'
    Wait-Item 'Launch marker'
    Save-Picture $popup 'search'
    Send-Key 13
    [AppStackSmokeV2]::WaitForContent($marker,'searched')
    [AppStackSmokeV2]::WaitClosed($popup,$process.Id)

    $quit = Start-Process $Executable -ArgumentList (@('--quit') + $profileArguments) -PassThru
    if (-not $quit.WaitForExit(5000) -or -not $process.WaitForExit(10000)) { throw 'AppStack did not shut down cleanly' }
    if (-not [AppStackHotkey]::Free(7,0x77) -or -not [AppStackHotkey]::Free(7,0x78)) { throw 'The shortcuts were not released' }
    $errors = Join-Path $root 'errors.log'
    if (Test-Path $errors) { throw ('Errors were logged: ' + (Get-Content $errors -Raw)) }
    Write-Output 'PASS: folder stacks, natural order, hidden files, search in folders, subgroups and launcher, Enter on the best match, global shortcuts, --add, item menu'
} catch {
    foreach ($log in @('stderr.log','errors.log')) { if (Test-Path (Join-Path $root $log)) { Get-Content (Join-Path $root $log) | Write-Output } }
    throw
} finally {
    Write-Output ('Artifacts: ' + $root)
    if ($process -and -not $process.HasExited) {
        $quit = Start-Process $Executable -ArgumentList (@('--quit') + $profileArguments) -PassThru
        $quit.WaitForExit(5000) | Out-Null
        if (-not $process.WaitForExit(10000)) { Stop-Process -Id $process.Id -Force }
    }
}
