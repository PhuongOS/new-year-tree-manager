#Requires -Version 5.1
<#
.SYNOPSIS
  1-click Cloudflare Worker deploy helper for Festival Gift Studio License Server.
.DESCRIPTION
  1. Logs into your free Cloudflare account via browser (`npx wrangler login`).
  2. Deploys `worker.js` first so the Worker exists on Cloudflare.
  3. Uploads your local Ed25519 license private key (`.pk8`) to Cloudflare Secret `LICENSE_ED25519_PKCS8_B64`.
  4. Prompts for your GitHub Fine-Grained PAT (Contents: Read & Write on `PhuongOS/new-year-tree-manager`)
     and uploads it to Cloudflare Secret `GITHUB_TOKEN`.
#>
$ErrorActionPreference = 'Stop'
$env:TEMP = 'B:\Phuong_Data\Festival_Gift_Studio\_tmp'
$env:TMP = $env:TEMP
$env:npm_config_cache = 'B:\Phuong_Data\Festival_Gift_Studio\_tmp\npm-cache'
New-Item -ItemType Directory -Force -Path $env:npm_config_cache | Out-Null
$WorkerDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$KeyPath = 'C:\Users\NTH\.fgs-release-keys\fgs-license-ed25519.pk8'

if (-not (Test-Path $KeyPath)) {
  Write-Error "Khong tim thay khoa rieng Ed25519 tai: $KeyPath"
  exit 1
}

Set-Location $WorkerDir
Write-Host "`n=== BUOC 1/4: Dang nhap Cloudflare Workers (mien phi 100.000 luot/ngay) ===" -ForegroundColor Cyan
npx -y wrangler@latest login
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "`n=== BUOC 2/4: Khoi tao va Deploy Worker len Cloudflare ===" -ForegroundColor Cyan
npx -y wrangler@latest deploy
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "`n=== BUOC 3/4: Nap khoa ky Ed25519 vao Cloudflare Secret ===" -ForegroundColor Cyan
$KeyB64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes($KeyPath))
$KeyB64 | npx -y wrangler@latest secret put LICENSE_ED25519_PKCS8_B64
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "`n=== BUOC 4/4: Nap GitHub Token (quyen Contents: Read & Write tren repo new-year-tree-manager) ===" -ForegroundColor Cyan
Write-Host "Hay dan GitHub Fine-Grained PAT (hoac Classic PAT quyen repo) roi nhan Enter:" -ForegroundColor Yellow
npx -y wrangler@latest secret put GITHUB_TOKEN
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "`nHOAN TAT! Hay copy URL https://fgs-license-worker.<ten>.workers.dev o Buoc 2" -ForegroundColor Green
Write-Host "va gui lai cho tro ly de gan vao config/flags.json va phat hanh ngay!" -ForegroundColor Green
