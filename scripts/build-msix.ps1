# Build an unsigned Store package from the checked native Windows zip.
# Run from the repository root. Partner Center signs the published package.
param(
  [Parameter(Mandatory)][string]$Package,
  # The release version, such as 0.4.0 or 0.4.1-nightly.20261128000000.
  [Parameter(Mandatory)][string]$Version,
  [Parameter(Mandatory)][ValidateSet('Ibis', 'Ibis Nightly')][string]$Product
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

# The Store takes Major.Minor.Build.0; a nightly keeps its numbered version.
if (-not ($Version -match '^(\d+)\.(\d+)\.(\d+)(-.*)?$')) { throw "Version $Version is not X.Y.Z." }
$packageVersion = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"
$name = if ($Product -eq 'Ibis') { $Identity.Name } else { "$($Identity.Name)Nightly" }

$description = if ($Product -eq 'Ibis Nightly') {
  'Preview upcoming Ibis features and cite from your library with a shortcut.'
} else {
  'Cite from your library with a shortcut in the stable edition of Ibis.'
}

$stage = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
try {
  Expand-Archive -LiteralPath $Package -DestinationPath $stage
  python native/windows/package/package.py check $stage
  if ($LASTEXITCODE -ne 0) { throw 'The native package did not pass verification.' }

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

  # Index the scale and target-size images, so Windows picks the right one.
  $makepri = Get-SdkTool 'makepri.exe'
  $config = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString() + '.xml')
  Invoke-Tool $makepri @('createconfig', '/cf', $config, '/dq', 'en-US', '/pv', '10.0.0', '/o')
  # One package holds every image: no separate resource packs per scale.
  [xml]$pri = Get-Content $config -Raw
  $pri.resources.packaging | ForEach-Object { $_.ParentNode.RemoveChild($_) | Out-Null }
  $pri.Save($config)
  Invoke-Tool $makepri @('new', '/pr', $stage, '/cf', $config, '/of', (Join-Path $stage 'resources.pri'), '/o')

  New-Item -ItemType Directory -Force store | Out-Null
  Invoke-Tool (Get-SdkTool 'makeappx.exe') @('pack', '/d', $stage, '/p', 'store/Ibis-Windows.msix', '/o')
  "Built store/Ibis-Windows.msix: $name $packageVersion"
} finally {
  Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
  if ($config) { Remove-Item $config -Force -ErrorAction SilentlyContinue }
}
