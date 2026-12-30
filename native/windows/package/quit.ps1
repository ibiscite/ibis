# Quit the Ibis that runs from IBIS_APP, a hidden one in the tray too. It finishes
# its saves first. With IBIS_QUESTION the person is asked, and 3 means not now.
$ErrorActionPreference = 'Stop'
$picker = Join-Path ([IO.Path]::GetFullPath($env:IBIS_APP)) 'IbisPicker.exe'
$open = @(Get-Process -Name IbisPicker -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $picker })
if (!$open) { exit 0 }
if ($env:IBIS_QUESTION) {
    # OK and Cancel, a question mark, in front.
    $answer = (New-Object -ComObject WScript.Shell).Popup($env:IBIS_QUESTION, 0, $env:IBIS_TITLE, 1 + 32 + 65536)
    if ($answer -ne 1) { exit 3 }
}
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
foreach ($process in $open) {
    if ($process.HasExited) { continue }
    $event = $null
    if ([Threading.EventWaitHandle]::TryOpenExisting("Local\org.ibiscite.Ibis.Remove.$sid.$($process.Id)", [ref]$event)) {
        $event.Set() | Out-Null
        $event.Dispose()
    }
    if (!$process.WaitForExit(15000)) {
        if (!$env:IBIS_QUESTION) { throw 'Quit Ibis and try again.' }
        (New-Object -ComObject WScript.Shell).Popup($env:IBIS_STUCK, 0, $env:IBIS_STUCK_TITLE, 48 + 65536) | Out-Null
        exit 3
    }
}
