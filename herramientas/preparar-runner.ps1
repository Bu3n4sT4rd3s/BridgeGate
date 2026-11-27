# Prepara este PC (PC2) como máquina de la CI de Puente en GitHub («self-hosted runner»):
# compila, firma y publica cada versión sin gastar minutos de GitHub.
# Ejecutar UNA vez en PowerShell como administrador. __TOKEN__ caduca en 1 hora.
$ErrorActionPreference = 'Continue'
$token = '__TOKEN__'
$repo = 'https://github.com/Bu3n4sT4rd3s/puente'
$ver = '__VER__'
function Paso($t) { Write-Host "`n==> $t" -ForegroundColor Cyan }
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) { Write-Host "Abre PowerShell como ADMINISTRADOR y vuelve a pegarlo." -ForegroundColor Red; return }
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

Paso "Programas necesarios (Git, LLVM, GitHub CLI, PowerShell 7, 7-Zip)"
foreach ($a in 'Git.Git', 'LLVM.LLVM', 'GitHub.cli', 'Microsoft.PowerShell', '7zip.7zip') {
  winget install --id $a -e --silent --scope machine --accept-package-agreements --accept-source-agreements | Out-Null
  Write-Host "  $a (código $LASTEXITCODE)"
}

Paso "Herramientas de compilación de Microsoft (C++) - tarda 5-15 minutos, no cierres"
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --silent --accept-package-agreements --accept-source-agreements --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended" | Out-Null
Write-Host "  Build Tools (código $LASTEXITCODE)"

Paso "Rust (para todo el PC, en C:\rust)"
[Environment]::SetEnvironmentVariable('RUSTUP_HOME', 'C:\rust\rustup', 'Machine')
[Environment]::SetEnvironmentVariable('CARGO_HOME', 'C:\rust\cargo', 'Machine')
$env:RUSTUP_HOME = 'C:\rust\rustup'; $env:CARGO_HOME = 'C:\rust\cargo'
Invoke-WebRequest https://win.rustup.rs/x86_64 -OutFile "$env:TEMP\rustup-init.exe"
& "$env:TEMP\rustup-init.exe" -y --default-toolchain stable --profile minimal --no-modify-path | Out-Null
$mp = [Environment]::GetEnvironmentVariable('Path', 'Machine')
if ($mp -notlike '*C:\rust\cargo\bin*') { [Environment]::SetEnvironmentVariable('Path', "$mp;C:\rust\cargo\bin", 'Machine') }
& C:\rust\cargo\bin\rustc.exe --version

Paso "Excluir de Defender las carpetas de compilación (va mucho más rápido)"
Add-MpPreference -ExclusionPath 'C:\rust', 'C:\actions-runner', 'C:\ffmpeg'

Paso "Máquina de la CI de GitHub (servicio de Windows)"
New-Item -ItemType Directory -Force C:\actions-runner | Out-Null
Set-Location C:\actions-runner
if (-not (Test-Path .\config.cmd)) {
  Invoke-WebRequest "https://github.com/actions/runner/releases/download/v$ver/actions-runner-win-x64-$ver.zip" -OutFile runner.zip
  Expand-Archive runner.zip -DestinationPath . -Force
  Remove-Item runner.zip
}
# (el servicio hereda el PATH nuevo: se configura al final)
$env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine')
.\config.cmd --unattended --replace --url $repo --token $token --name "PC2-$env:COMPUTERNAME" --labels puente --work _work --runasservice --windowslogonaccount "NT AUTHORITY\SYSTEM"
if ($LASTEXITCODE -eq 0) {
  Write-Host "`nLISTO: este PC ya compila y publica Puente. Puedes cerrar esta ventana." -ForegroundColor Green
} else {
  Write-Host "`nAlgo ha fallado al registrar la máquina (código $LASTEXITCODE). Copia lo de arriba y pásaselo a Claude." -ForegroundColor Red
}
