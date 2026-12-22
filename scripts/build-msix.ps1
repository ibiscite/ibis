# Build an unsigned Store package from the checked native Windows zip.
# Run from the repository root. Partner Center signs the published package.
param(
  [Parameter(Mandatory)][string]$Package,
  # The release version, such as 0.4.0 or 0.4.1-nightly.20261128000000.
  [Parameter(Mandatory)][string]$Version,
  [Parameter(Mandatory)][ValidateSet('Ibis', 'Ibis Nightly')][string]$Product,
  [string]$Output = 'store/Ibis-Windows.msix'
)
$ErrorActionPreference = 'Stop'

# The product identity Partner Center reserved for the name Ibis
# (Product management > Product identity). Nightly is never listed.
$Identity = @{
  Name = 'Ibiscite.Ibis'
  Publisher = 'CN=Ibiscite'
  PublisherName = 'Ibiscite'
}

function Get-SdkTool([string]$Name) {
  $tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\$Name" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
  if (-not $tool) { throw "The Windows SDK's $Name was not found." }
  $tool.FullName
}

function Invoke-Tool([string]$Tool, [string[]]$Arguments) {
  & $Tool @Arguments
  if ($LASTEXITCODE -ne 0) { throw "$(Split-Path -Leaf $Tool) failed with exit code $LASTEXITCODE." }
}

# Numbered packages use the Store's Major.Minor.Build.0. The separate Nightly
# identity orders builds by UTC year, hour of year, and second of hour. That
# preserves one-second ordering and keeps each component within 16 bits.
$numbered = '(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)'
if ($Product -eq 'Ibis Nightly') {
  if ($Version -cnotmatch "^${numbered}-nightly\.([0-9]{14})$") { throw "Expected X.Y.Z-nightly.YYYYMMDDHHMMSS: $Version" }
  $time = [datetime]::ParseExact($Matches[1], 'yyyyMMddHHmmss', [Globalization.CultureInfo]::InvariantCulture)
  $hourOfYear = ($time.DayOfYear - 1) * 24 + $time.Hour
  $secondOfHour = $time.Minute * 60 + $time.Second
  $packageVersion = "$($time.Year).$hourOfYear.$secondOfHour.0"
} else {
  if ($Version -notmatch "^$numbered$") { throw "Expected a numbered release X.Y.Z: $Version" }
  $packageVersion = "$Version.0"
}
$name = if ($Product -eq 'Ibis') { $Identity.Name } else { "$($Identity.Name)Nightly" }

$description = if ($Product -eq 'Ibis Nightly') {
  'Preview upcoming Ibis features and cite from your library with a shortcut.'
} else {
  'Cite from your library with a shortcut in the stable edition of Ibis.'
}

$temp = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$work = Join-Path $temp "ibis-msix-$([guid]::NewGuid())"
$stage = Join-Path $work 'package'
$index = Join-Path $work 'index'
New-Item -ItemType Directory -Path $work | Out-Null
try {
  Expand-Archive -LiteralPath $Package -DestinationPath $stage
  python native/windows/package/package.py check $stage
  if ($LASTEXITCODE -ne 0) { throw 'The native package did not pass verification.' }

  # This package owns its own registration. Leave the ZIP identity out.
  Remove-Item -LiteralPath (Join-Path $stage 'IbisPalette.msix')
  $source = 'native/windows/package/msix'
  Copy-Item "$source/Assets" $stage -Recurse -Force
  $manifest = (Get-Content "$source/AppxManifest.xml" -Raw).
    Replace('{{name}}', $name).
    Replace('{{publisher}}', $Identity.Publisher).
    Replace('{{publisher_name}}', $Identity.PublisherName).
    Replace('{{version}}', $packageVersion).
    Replace('{{product}}', $Product).
    Replace('{{description}}', $description)
  if ($manifest -match '\{\{') { throw 'The manifest still has a value to fill.' }
  [IO.File]::WriteAllText((Join-Path $stage 'AppxManifest.xml'), $manifest)

  # Merge the picker's compiled resources with the Store images. Indexing the
  # whole ZIP stage would also merge overlapping WinUI SDK resources.
  New-Item -ItemType Directory -Path $index | Out-Null
  Copy-Item "$source/Assets" $index -Recurse
  Copy-Item (Join-Path $stage 'IbisPicker.pri') $index
  $makepri = Get-SdkTool 'makepri.exe'
  $config = Join-Path $work 'priconfig.xml'
  Invoke-Tool $makepri @('createconfig', '/cf', $config, '/dq', 'en-US', '/pv', '10.0.0', '/o')
  # One package holds every image: no separate resource packs per scale.
  [xml]$pri = Get-Content $config -Raw
  $pri.resources.packaging | ForEach-Object { $_.ParentNode.RemoveChild($_) | Out-Null }
  $pri.Save($config)
  Invoke-Tool $makepri @('new', '/pr', $index, '/cf', $config, '/in', $name, '/of', (Join-Path $stage 'resources.pri'), '/o')

  $outputPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
  New-Item -ItemType Directory -Force (Split-Path -Parent $outputPath) | Out-Null
  Invoke-Tool (Get-SdkTool 'makeappx.exe') @('pack', '/d', $stage, '/p', $outputPath, '/o')
  "Built ${Output}: $name $packageVersion"
} finally {
  if ((Resolve-Path -LiteralPath $work).ProviderPath -eq $work -and (Split-Path -Parent $work) -eq $temp) {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
  }
}
