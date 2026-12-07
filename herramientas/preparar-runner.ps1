# Prepara este PC (PC2) como maquina de la CI de Puente en GitHub ("self-hosted runner"):
# compila, firma y publica cada version sin gastar minutos de GitHub.
# Ejecutar UNA vez en PowerShell como administrador. __TOKEN__ caduca en 1 hora.
$ErrorActionPreference = 'Continue'
$token = '__TOKEN__'
$repo = 'https://github.com/Bu3n4sT4rd3s/BridgeGate'
$ver = '__VER__'
function Paso($t) { Write-Host "`n==> $t" -ForegroundColor Cyan }
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { Write-Host "Abre PowerShell como ADMINISTRADOR y vuelve a pegarlo." -ForegroundColor Red; return }
$ProgressPreference = 'SilentlyContinue'
# (la linea que lo descarga cambia la validacion de certificados con un bloque de script: rompe las
# demas descargas con "Error inesperado de envio" -> se deja como estaba y se descarga con curl.exe)
[Net.ServicePointManager]::ServerCertificateValidationCallback = $null
function Bajar($url, $out) {
  & curl.exe -fsSL --retry 3 -o $out $url
  if ($LASTEXITCODE -ne 0 -or -not (Test-Path $out)) { Write-Host "  No se pudo descargar $url" -ForegroundColor Red; return $false }
  return $true
}

Paso "Programas necesarios (Git, LLVM, GitHub CLI, PowerShell 7, 7-Zip)"
foreach ($a in 'Git.Git', 'LLVM.LLVM', 'GitHub.cli', 'Microsoft.PowerShell', '7zip.7zip') {
  winget install --id $a -e --silent --scope machine --accept-package-agreements --accept-source-agreements | Out-Null
  Write-Host "  $a (codigo $LASTEXITCODE)"
}

Paso "Herramientas de compilacion de Microsoft (C++) - tarda 5-15 minutos, no cierres"
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --silent --accept-package-agreements --accept-source-agreements --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended" | Out-Null
Write-Host "  Build Tools (codigo $LASTEXITCODE)"

Paso "Rust (para todo el PC, en C:\rust)"
[Environment]::SetEnvironmentVariable('RUSTUP_HOME', 'C:\rust\rustup', 'Machine')
[Environment]::SetEnvironmentVariable('CARGO_HOME', 'C:\rust\cargo', 'Machine')
$env:RUSTUP_HOME = 'C:\rust\rustup'; $env:CARGO_HOME = 'C:\rust\cargo'
if (-not (Test-Path C:\rust\cargo\bin\rustc.exe)) {
  if (Bajar https://win.rustup.rs/x86_64 "$env:TEMP\rustup-init.exe") {
    & "$env:TEMP\rustup-init.exe" -y --default-toolchain stable --profile minimal --no-modify-path | Out-Null
  }
}
$mp = [Environment]::GetEnvironmentVariable('Path', 'Machine')
if ($mp -notlike '*C:\rust\cargo\bin*') { [Environment]::SetEnvironmentVariable('Path', "$mp;C:\rust\cargo\bin", 'Machine') }
& C:\rust\cargo\bin\rustc.exe --version

Paso "Excluir de Defender las carpetas de compilacion (va mucho mas rapido)"
Add-MpPreference -ExclusionPath 'C:\rust', 'C:\actions-runner', 'C:\ffmpeg'

Paso "Maquina de la CI de GitHub (servicio de Windows)"
New-Item -ItemType Directory -Force C:\actions-runner | Out-Null
Set-Location C:\actions-runner
if (-not (Test-Path .\config.cmd)) {
  if (Bajar "https://github.com/actions/runner/releases/download/v$ver/actions-runner-win-x64-$ver.zip" runner.zip) {
    Expand-Archive runner.zip -DestinationPath . -Force
    Remove-Item runner.zip
  }
}
# (el servicio hereda el PATH nuevo: se configura al final)
$env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine')
.\config.cmd --unattended --replace --url $repo --token $token --name "PC2-$env:COMPUTERNAME" --labels puente --work _work --runasservice --windowslogonaccount "NT AUTHORITY\SYSTEM"
if ((Test-Path .\.runner) -and (Get-Service 'actions.runner.*' -ErrorAction SilentlyContinue)) {
  Write-Host "`nLISTO: este PC ya compila y publica Puente. Puedes cerrar esta ventana." -ForegroundColor Green
} else {
  Write-Host "`nAlgo ha fallado al registrar la maquina (codigo $LASTEXITCODE). Copia lo de arriba y pasaselo a Claude." -ForegroundColor Red
}
