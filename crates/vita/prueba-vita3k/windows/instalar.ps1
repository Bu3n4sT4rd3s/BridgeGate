$ErrorActionPreference = 'Continue'
$V = Join-Path $env:USERPROFILE 'Vita3K-puente'
New-Item -ItemType Directory -Force $V | Out-Null
$job = Get-Location
if (-not (Test-Path "$V\Vita3K.exe")) {
  [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
  Invoke-WebRequest 'https://github.com/Vita3K/Vita3K/releases/download/continuous/windows-latest.zip' -OutFile "$V\v.zip" -UseBasicParsing
  Expand-Archive "$V\v.zip" -DestinationPath $V -Force; Remove-Item "$V\v.zip"
}
Get-ChildItem $V | Select-Object Name | Out-String
function Corre($argz, $secs) {
  $p = Start-Process "$V\Vita3K.exe" -ArgumentList $argz -WorkingDirectory $V -PassThru
  $t = 0; while (-not $p.HasExited -and $t -lt $secs) { Start-Sleep 2; $t += 2 }
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; "cortado tras $t s: $argz" } else { "salió ($($p.ExitCode)) en $t s: $argz" }
}
Corre "--firmware `"$job\PSVUPDAT.PUP`"" 180
Corre "--firmware `"$job\PSP2UPDAT.PUP`"" 120
Corre "`"$job\vpk\puente-vita.vpk`"" 60
Get-ChildItem $V -Recurse -Depth 3 -Directory | Where-Object { $_.FullName -match 'ux0\\app|vs0' } | Select-Object -First 15 FullName | Out-String -Width 200
Get-ChildItem $V -Recurse -Filter config.yml | ForEach-Object { $_.FullName; Get-Content $_.FullName | Select-String 'pref-path|backend-renderer|show-welcome|gpu' }
Get-ChildItem $V -Filter *.log -Recurse | ForEach-Object { "== $($_.FullName)"; Get-Content $_.FullName -Tail 30 }
