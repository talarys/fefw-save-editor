# Recreates fixtures/run/ from fixtures/slots/ for smoke runs; prints the path.
$root = Split-Path $PSScriptRoot -Parent
$src = Join-Path $root "fixtures\slots"
$dest = Join-Path $root "fixtures\run"
if (Test-Path $dest) { Remove-Item -Recurse -Force $dest }
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item -Path (Join-Path $src "*") -Destination $dest -Force
$dest
