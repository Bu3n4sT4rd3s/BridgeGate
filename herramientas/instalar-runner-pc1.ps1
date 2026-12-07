# Instala el ejecutor de pruebas de GitHub en el PC1 (portátil), como servicio de Windows.
# Etiqueta «puente-pc1»: solo hace las pruebas entre PCs, nunca compila (eso es del PC2).
# Uso: PowerShell como administrador → pegar el comando que da Claude (lleva el TOKEN, caduca en 1 h).
param([Parameter(Mandatory = $true)][string]$Token)
$ErrorActionPreference = 'Stop'
$ver = '2.338.2'
$dir = 'C:\actions-runner'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Set-Location $dir
if (-not (Test-Path "$dir\config.cmd")) {
    $zip = "$dir\runner.zip"
    Invoke-WebRequest -UseBasicParsing "https://github.com/actions/runner/releases/download/v$ver/actions-runner-win-x64-$ver.zip" -OutFile $zip
    Expand-Archive -Force $zip $dir
    Remove-Item $zip
}
.\config.cmd --unattended --url https://github.com/Bu3n4sT4rd3s/BridgeGate --token $Token `
    --name PC1-PORTATIL --labels puente-pc1 --no-default-labels --work _work --replace `
    --runasservice --windowslogonaccount "NT AUTHORITY\SYSTEM"
Write-Host "`nListo: el ejecutor del PC1 está instalado y en marcha." -ForegroundColor Green
