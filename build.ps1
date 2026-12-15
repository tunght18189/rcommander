# Build RCommander trên Windows và đóng gói vào thư mục dist\
#
#   .\build.ps1                 # build tất cả: bản thường + bản portable
#   .\build.ps1 -Only standard  # chỉ bản thường (.exe, cấu hình trong %APPDATA%)
#   .\build.ps1 -Only portable  # chỉ bản portable (.zip, cấu hình cạnh .exe)
#
# Yêu cầu: Rust (https://rustup.rs). Nếu PowerShell chặn script, chạy:
#   powershell -ExecutionPolicy Bypass -File .\build.ps1

param(
    [ValidateSet("all", "standard", "portable")]
    [string]$Only = "all"
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(.+)"').Matches[0].Groups[1].Value
$dist = Join-Path $PSScriptRoot "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null

function Build-Exe([string]$features, [string]$outName) {
    Write-Host "==> cargo build --release $features" -ForegroundColor Cyan
    if ($features) {
        cargo build --release --no-default-features --features $features
    } else {
        cargo build --release
    }
    if ($LASTEXITCODE -ne 0) { throw "Build thất bại ($features)" }
    Copy-Item "target\release\rcommander.exe" (Join-Path $dist $outName) -Force
}

if ($Only -in @("all", "standard")) {
    Build-Exe "" "RCommander.exe"
    Build-Exe "opengl" "RCommander-OpenGL.exe"
}

if ($Only -in @("all", "portable")) {
    $stage = Join-Path $dist "RCommander-portable"
    Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force -Path $stage | Out-Null

    Build-Exe "wgpu,portable" "RCommander-portable.exe"
    Move-Item (Join-Path $dist "RCommander-portable.exe") (Join-Path $stage "RCommander.exe") -Force
    Build-Exe "opengl,portable" "RCommander-OpenGL-portable.exe"
    Move-Item (Join-Path $dist "RCommander-OpenGL-portable.exe") (Join-Path $stage "RCommander-OpenGL.exe") -Force

    Copy-Item README.md $stage
    New-Item -ItemType File -Force -Path (Join-Path $stage "portable") | Out-Null

    $zip = Join-Path $dist "RCommander-$version-portable-win64.zip"
    Remove-Item $zip -ErrorAction SilentlyContinue
    Compress-Archive -Path "$stage\*" -DestinationPath $zip
    Write-Host "==> $zip" -ForegroundColor Green
}

Write-Host "Xong. Kết quả nằm trong: $dist" -ForegroundColor Green
Get-ChildItem $dist
