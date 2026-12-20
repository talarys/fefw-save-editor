param(
    [string]$Source = "S:\Recomps\Fire Emblem Fortune's Weave\save\account\0100000000000000706d635257464546\000"
)
$dest = Join-Path (Split-Path $PSScriptRoot -Parent) "fixtures\slots"
New-Item -ItemType Directory -Force $dest | Out-Null
Get-ChildItem -LiteralPath $Source -File |
    Where-Object { $_.Name -notlike '*.bak*' -and $_.Name -ne 'Global' } |
    ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $dest -Force }
"Copied: " + (Get-ChildItem $dest -File).Count + " files to $dest"
