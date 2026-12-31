# The engine passes the per-user folder as data, including spaces and quotes.
$ErrorActionPreference = 'Stop'
$app = [IO.Path]::GetFullPath($env:IBIS_APP)
$picker = Join-Path $app 'IbisPicker.exe'
$install = $env:IBIS_REGISTER -eq '1'
$check = $env:IBIS_REGISTER -eq 'check'
$start = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$link = Join-Path $start 'Ibis.lnk'
$uninstall = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\Ibis'
$run = 'Software\Microsoft\Windows\CurrentVersion\Run'
$test = $env:IBIS_TEST_PROFILE -in '1','shots'
if ($test) {
    $hive = Join-Path $env:LOCALAPPDATA 'test-registry.json'
    $saved = if (Test-Path -LiteralPath $hive) { Get-Content -Raw -LiteralPath $hive | ConvertFrom-Json }
    $path = $saved.Path
} else {
    $user = [Microsoft.Win32.Registry]::CurrentUser
    $environment = if ($check) { $user.OpenSubKey('Environment') } else { $user.CreateSubKey('Environment') }
    if (!$environment) { exit 1 }
    $path = $environment.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
}
$parts = @($path -split ';' | Where-Object { $_ -and $_ -ne $app })
if ($install -or $check) {
    $entry = @{
        DisplayName = 'Ibis'
        DisplayIcon = $picker
        InstallLocation = $app
        UninstallString = '"' + (Join-Path $app 'ibis.exe') + '" uninstall --yes'
    }
    if ($check) {
        if (($path -split ';') -notcontains $app -or !(Test-Path -LiteralPath $link -PathType Leaf)) { exit 1 }
        $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
        if ($shortcut.TargetPath -ne $picker -or $shortcut.WorkingDirectory -ne $env:USERPROFILE) { exit 1 }
        if (!$test) {
            $key = $user.OpenSubKey($uninstall)
            if (!$key) { exit 1 }
        }
        foreach ($item in $entry.GetEnumerator()) {
            $value = if ($test) { $saved.Uninstall.($item.Key) } else { $key.GetValue($item.Key) }
            if ($value -ne $item.Value) { exit 1 }
        }
        exit 0
    }
    $parts += $app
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
