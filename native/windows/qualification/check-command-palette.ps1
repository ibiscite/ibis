# Windows PowerShell 5.1, disposable test account. With no arguments check absence only.
param([string]$Package, [string]$ZipDirectory)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Get-IbisProvider {
    $catalog = [Windows.ApplicationModel.AppExtensions.AppExtensionCatalog,Windows.ApplicationModel.AppExtensions,ContentType=WindowsRuntime]::Open('com.microsoft.commandpalette')
    $resultType = $catalog.GetType().GetMethod('FindAllAsync').ReturnType.GenericTypeArguments[0]
    $asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
        $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.IsGenericMethod -and
            $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
    }
    $task = $asTask.MakeGenericMethod($resultType).Invoke($null, @($catalog.FindAllAsync()))
    $task.GetAwaiter().GetResult() | Where-Object { $_.Id -eq 'IbisPalette' }
}

if ((Get-AppxPackage -Name 'Ibiscite.Ibis*') -or (Get-IbisProvider)) {
    throw 'Use a clean account with no Ibis registration.'
}
if (!$Package) {
    'No Ibis Command Palette registration.'
    return
}

$path = (Resolve-Path -LiteralPath $Package).ProviderPath
$archive = [IO.Compression.ZipFile]::OpenRead($path)
try {
    $reader = [IO.StreamReader]::new($archive.GetEntry('AppxManifest.xml').Open())
    try { [xml]$manifest = $reader.ReadToEnd() } finally { $reader.Dispose() }
} finally { $archive.Dispose() }
$identity = $manifest.Package.Identity
$allowed = if ($ZipDirectory) { 'Ibiscite.Ibis.Palette' } else { 'Ibiscite.Ibis', 'Ibiscite.IbisNightly' }
if ($identity.Publisher -cne 'CN=Ibiscite' -or $identity.Name -cnotin $allowed) {
    throw 'Expected an approved Ibis package for this configuration.'
}
$options = @{ Path = $path }
if ($ZipDirectory) {
    $options.ExternalLocation = (Resolve-Path -LiteralPath $ZipDirectory).ProviderPath
    foreach ($file in 'IbisPalette.exe','IbisPicker.exe','ibis.exe') {
        if (!(Test-Path -LiteralPath (Join-Path $options.ExternalLocation $file))) { throw "Missing $file" }
    }
}
# Windows validates the signature. Never install a certificate or remove an existing installation.
Add-AppxPackage @options
$installed = Get-AppxPackage -Name $identity.Name | Where-Object Publisher -CEQ $identity.Publisher
if (!$installed) { throw 'Installation failed.' }
try {
    $found = @(Get-IbisProvider)
    if ($found.Count -ne 1 -or $found[0].Package.Id.FullName -cne $installed.PackageFullName -or
        !$found[0].Package.Status.VerifyIsOK()) { throw 'Catalog did not find the installed provider.' }
} finally {
    Remove-AppxPackage -Package $installed.PackageFullName
}
if ((Get-IbisProvider) -or (Get-AppxPackage -Name $identity.Name)) { throw 'Registration survived removal.' }
"Verified discovery and removal for $($identity.Name)."
