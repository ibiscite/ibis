# Optional target, e.g. win-x64. Set IBIS_PDFIUM to the printed directory.
$ErrorActionPreference = "Stop"
$python = if ($env:PYTHON) { $env:PYTHON } else { "python" }
& $python "$PSScriptRoot/pdfium.py" @args
exit $LASTEXITCODE
