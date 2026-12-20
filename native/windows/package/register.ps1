# The engine passes the per-user folder as data, including spaces and quotes.
$ErrorActionPreference = 'Stop'
$app = [IO.Path]::GetFullPath($env:IBIS_APP)
$picker = Join-Path $app 'IbisPicker.exe'
$install = $env:IBIS_REGISTER -eq '1'
$start = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$link = Join-Path $start 'Ibis.lnk'
$uninstall = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\Ibis'
$run = 'Software\Microsoft\Windows\CurrentVersion\Run'
$test = $env:IBIS_TEST_PROFILE -in '1','shots'
if ($test) {
    $hive = Join-Path $env:LOCALAPPDATA 'test-registry.json'
    $path = if (Test-Path -LiteralPath $hive) { (Get-Content -Raw -LiteralPath $hive | ConvertFrom-Json).Path }
} else {
    $user = [Microsoft.Win32.Registry]::CurrentUser
    $environment = $user.CreateSubKey('Environment')
    $path = $environment.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
}
$parts = @($path -split ';' | Where-Object { $_ -and $_ -ne $app })
if ($install) {
    $parts += $app
    $entry = @{
        DisplayName = 'Ibis'
        DisplayIcon = $picker
        InstallLocation = $app
        UninstallString = '"' + (Join-Path $app 'ibis.exe') + '" uninstall --yes'
    }
    [IO.Directory]::CreateDirectory($start) | Out-Null
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
    $shortcut.TargetPath = $picker
    $shortcut.WorkingDirectory = $env:USERPROFILE
    $shortcut.Save()
    if (!$test) {
        $key = $user.CreateSubKey($uninstall)
        foreach ($item in $entry.GetEnumerator()) { $key.SetValue($item.Key, $item.Value) }
        $key.Close()
    }
} else {
    if ($env:IBIS_REMOVE_RUNNING -eq '1') {
        $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
        foreach ($process in (Get-Process -Name IbisPicker -ErrorAction SilentlyContinue)) {
            if ($process.Path -ne $picker) { continue }
            $event = $null
            if ([Threading.EventWaitHandle]::TryOpenExisting("Local\org.ibiscite.Ibis.Remove.$sid.$($process.Id)", [ref]$event)) {
                $event.Set() | Out-Null
                $event.Dispose()
                if (!$process.WaitForExit(15000)) { throw 'Quit Ibis and try again.' }
            }
        }
    }
    if (Test-Path -LiteralPath $link) {
        $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
        if ($shortcut.TargetPath -eq $picker) { Remove-Item -LiteralPath $link }
    }
    if (!$test) {
        $user.DeleteSubKey($uninstall, $false)
        $key = $user.OpenSubKey($run, $true)
        if ($key -and $key.GetValue('Ibis') -eq ('"' + $picker + '" --startup')) { $key.DeleteValue('Ibis') }
    }
}
if ($test) {
    @{ Path = $parts -join ';'; Uninstall = $entry } | ConvertTo-Json | Set-Content -LiteralPath $hive -Encoding UTF8
} else {
    $environment.SetValue('Path', ($parts -join ';'), [Microsoft.Win32.RegistryValueKind]::ExpandString)
    $environment.Close()
    # Notify Explorer so newly opened terminals inherit the change.
    Add-Type -Name EnvironmentChange -Namespace Ibis -MemberDefinition '
        [System.Runtime.InteropServices.DllImport("user32.dll", CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
        public static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr wp, string lp, uint flags, uint timeout, out IntPtr result);'
    $result = [IntPtr]::Zero
    [Ibis.EnvironmentChange]::SendMessageTimeout([IntPtr]65535, 26, [IntPtr]::Zero, 'Environment', 2, 2000, [ref]$result) | Out-Null
}
