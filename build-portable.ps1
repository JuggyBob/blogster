# Blogster portable build (Windows).
# Builds the Tauri app and assembles a fully portable folder:
#   portable\Blogster\
#     Blogster.exe
#     bin\        (copy your gh.exe / git / ffmpeg.exe / piper here)
#     assets\mascot\
#     settings\  data\  temp\   (created on first launch if missing)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "Building Blogster (release)..." -ForegroundColor Cyan
cargo tauri build

$exe = Get-ChildItem -Path "target\release\blogster.exe", "src-tauri\target\release\blogster.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $exe) {
    $exe = Get-ChildItem -Recurse -Filter "blogster.exe" -Path "target", "src-tauri\target" -ErrorAction SilentlyContinue | Select-Object -First 1
}
if (-not $exe) { throw "Build output blogster.exe not found in target directories" }
$exe = $exe.FullName

$out = "portable"
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Force "$out\bin" | Out-Null
New-Item -ItemType Directory -Force "$out\assets\mascot" | Out-Null
New-Item -ItemType Directory -Force "$out\settings" | Out-Null
New-Item -ItemType Directory -Force "$out\data" | Out-Null
New-Item -ItemType Directory -Force "$out\temp" | Out-Null

Copy-Item $exe "$out\Blogster.exe"
Copy-Item "bin\README.md" "$out\bin\README.md" -ErrorAction SilentlyContinue
Copy-Item "assets\mascot\README.md" "$out\assets\mascot\README.md" -ErrorAction SilentlyContinue

Write-Host ""
Write-Host "Portable build ready: $out\Blogster.exe" -ForegroundColor Green
Write-Host "Next steps:"
Write-Host "  1. Copy gh.exe (+ git/ffmpeg/piper) into portable\bin\  (see bin\README.md)"
Write-Host "  2. Clone your site repo into portable\site-repo\  (or set its path in Settings)"
Write-Host "  3. Run portable\Blogster.exe and sign in to GitHub when prompted."
