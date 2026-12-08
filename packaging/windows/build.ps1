# Build both Windows installers from a release build:
#   cargo build --release -p zrzur-cafe-box -p zrzur-cafe-player
#   powershell -File packaging/windows/build.ps1 -LiveKit <folder with livekit-server.exe> [-Target <cargo target dir>] [-Out <folder>]
# Needs NSIS (makensis); cargo-packager's copy is found by itself.
param(
    [Parameter(Mandatory = $true)][string]$LiveKit,
    [string]$Target = "",
    [string]$Out = ""
)
$ErrorActionPreference = "Stop"
$repo = (Resolve-Path "$PSScriptRoot\..\..").Path
if (-not $Target) { $Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$repo\target" } }
if (-not $Out) { $Out = "$Target\installers" }
$version = (Select-String -Path "$repo\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$nsis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $nsis) { $nsis = "$env:LOCALAPPDATA\.cargo-packager\NSIS\makensis.exe" }
if (-not (Test-Path $nsis)) { throw "makensis not found: install NSIS" }
$release = "$Target\release"
foreach ($f in "$release\zrzur-cafe.exe", "$release\zrzur-cafe-box.exe", "$LiveKit\livekit-server.exe") {
    if (-not (Test-Path $f)) { throw "missing $f" }
}
New-Item -ItemType Directory -Force $Out | Out-Null
$stage = "$Out\stage"
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$stage\player", "$stage\server" | Out-Null
Copy-Item "$release\zrzur-cafe.exe", "$repo\LICENSE", "$repo\NOTICE" "$stage\player"
Copy-Item "$release\zrzur-cafe-box.exe", "$LiveKit\livekit-server.exe", "$repo\LICENSE", "$repo\NOTICE" "$stage\server"
Copy-Item "$repo\packaging\linux\LIVEKIT-LICENSE" "$stage\server"
$icon = "$repo\player\assets\icon.ico"
Push-Location "$repo\packaging\windows"
try {
    $player = "$Out\Zrzur-Cafe-$version-windows-setup.exe"
    $server = "$Out\Zrzur-Cafe-Server-$version-windows-setup.exe"
    & $nsis /INPUTCHARSET UTF8 /V2 "/DVERSION=$version" "/DSRC=$stage\player" "/DICON=$icon" "/DOUT=$player" player.nsi
    if ($LASTEXITCODE) { throw "player installer failed" }
    & $nsis /INPUTCHARSET UTF8 /V2 "/DVERSION=$version" "/DSRC=$stage\server" "/DICON=$icon" "/DOUT=$server" server.nsi
    if ($LASTEXITCODE) { throw "server installer failed" }
} finally { Pop-Location }
Get-Item $player, $server | ForEach-Object { "{0}  {1:N1} MB" -f $_.Name, ($_.Length / 1MB) }
