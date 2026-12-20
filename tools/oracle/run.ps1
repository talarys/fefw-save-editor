# Runs the reference editor over copies of the slots and dumps JSON for the Rust tests.
# The reference code is downloaded code: it runs only here, in its own venv, with `python -I`
# and without any GitHub token in the environment.
param(
    [string]$Reference = "<scratchpad>/ref/src"
)
$ErrorActionPreference = "Stop"
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$venv = Join-Path $PSScriptRoot ".venv"
Remove-Item Env:GH_TOKEN -ErrorAction SilentlyContinue
Remove-Item Env:GITHUB_TOKEN -ErrorAction SilentlyContinue
if (-not (Test-Path (Join-Path $venv "Scripts\python.exe"))) {
    python -m venv $venv
    & (Join-Path $venv "Scripts\python.exe") -m pip install --quiet zstandard
    if ($LASTEXITCODE -ne 0) { throw "pip install zstandard failed" }
}
& (Join-Path $venv "Scripts\python.exe") -I (Join-Path $PSScriptRoot "dump.py") `
    $Reference (Join-Path $root "fixtures\slots") (Join-Path $root "fixtures\oracle")
if ($LASTEXITCODE -ne 0) { throw "oracle failed" }
