# Build an x64 MSVC Windows ZIP containing QCDesigner.exe, any DLLs found beside
# it, the licence files and a first-run README. Output goes to dist\ at the
# repository root. Run from PowerShell on Windows with the MSVC Rust toolchain.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot '..')
Set-Location $RepoRoot

if (-not $IsWindows -and $PSVersionTable.PSVersion.Major -ge 6) {
    throw 'This script must run on Windows.'
}

$AppName = 'QCDesigner'
$BinName = 'QCDesigner.exe'
$VersionLine = Select-String -Path 'Cargo.toml' -Pattern '^version = "(.*)"' | Select-Object -First 1
$Version = $VersionLine.Matches[0].Groups[1].Value
$PkgName = "$AppName-$Version-windows-x64"
$Dist = Join-Path $RepoRoot 'dist'
$Staging = Join-Path $Dist 'windows-staging'
$Stage = Join-Path $Staging $PkgName
$ZipName = "$PkgName.zip"
$Zip = Join-Path $Dist $ZipName
$Binary = Join-Path $RepoRoot "target\release\$BinName"

Write-Host '==> Building release binary (locked)'
cmd /c 'cargo build --release --locked < NUL'
if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }

if (-not (Test-Path $Binary)) { throw "Binary not found at $Binary" }

Write-Host "==> Staging $PkgName"
if (Test-Path $Staging) { Remove-Item -Recurse -Force $Staging }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
Copy-Item $Binary (Join-Path $Stage $BinName)
Copy-Item (Join-Path $RepoRoot 'LICENSE') $Stage
Copy-Item (Join-Path $RepoRoot 'THIRD_PARTY_FONTS.md') $Stage

# Copy any runtime DLLs the build placed beside the executable. None are expected
# because fonts and assets are embedded; the list is recorded in the metadata.
$Dlls = @(Get-ChildItem -Path (Join-Path $RepoRoot 'target\release') -Filter '*.dll' -File -ErrorAction SilentlyContinue)
foreach ($dll in $Dlls) { Copy-Item $dll.FullName $Stage }

$Readme = @"
QCDesigner $Version (Windows x64) - first run

1. Extract the ZIP to a folder you can write to, then run $BinName.
2. This build is not code-signed. Windows SmartScreen may show "Windows protected
   your PC" the first time. Click "More info", then "Run anyway".
3. If Windows blocks the file itself, right-click the downloaded ZIP, open
   Properties, tick "Unblock" and apply before extracting.
4. The fonts are built into the program, so no font installation is needed.
5. QCDesigner uses GPU rendering through Direct3D 11. Update your graphics
   driver if the window does not open.
   A console window may open behind the app; closing it closes the app.
6. This build has not been tested on a real desktop yet. Report results to the
   project before relying on it.

Licence: LICENSE (MIT). Bundled font licences: THIRD_PARTY_FONTS.md.
"@
Set-Content -Path (Join-Path $Stage 'README-FIRST-RUN.txt') -Value $Readme -Encoding UTF8

Write-Host "==> Creating $ZipName"
New-Item -ItemType Directory -Force -Path $Dist | Out-Null
if (Test-Path $Zip) { Remove-Item -Force $Zip }
Compress-Archive -Path $Stage -DestinationPath $Zip

Write-Host '==> Writing checksum and build metadata'
$Hash = (Get-FileHash -Algorithm SHA256 $Zip).Hash.ToLower()
Set-Content -Path "$Zip.sha256" -Value "$Hash  $ZipName" -Encoding ASCII

$Commit = (& git rev-parse HEAD 2>$null)
if (-not $Commit) { $Commit = 'unknown' }
$Dirty = (& git status --porcelain -- . 2>$null)
if ($Dirty) { $Commit = "$Commit (uncommitted changes)" }
$Os = (Get-CimInstance Win32_OperatingSystem).Caption
$Meta = @(
    "package: $AppName $Version",
    "artifact: $ZipName",
    "commit: $Commit",
    "rust: $(& rustc --version)",
    "cargo: $(& cargo --version)",
    "target: $((& rustc -vV) | Where-Object { $_ -like 'host:*' } | ForEach-Object { $_ -replace '^host: ', '' })",
    "runner: $Os",
    "bundled DLLs: $(if ($Dlls.Count) { ($Dlls | ForEach-Object Name) -join ', ' } else { 'none' })",
    "built: $((Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ'))"
)
Set-Content -Path "$Zip.build-info.txt" -Value $Meta -Encoding UTF8

Remove-Item -Recurse -Force $Staging
Write-Host '==> Done'
Write-Host $Zip
Write-Host "$Zip.sha256"
