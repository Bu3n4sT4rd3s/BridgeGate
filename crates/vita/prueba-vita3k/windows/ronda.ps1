param([int]$instalar = 0, [int]$espera = 30, [string]$teclado = '')
. .\comun.ps1
$D = "$PREF\ux0\data\puente"
New-Item -ItemType Directory -Force fotos, "$D\capturas" | Out-Null
if ($instalar) {
  Get-Process Vita3K -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  $pinst = Start-Process "$V\Vita3K.exe" -ArgumentList "`"$((Get-Location).Path)\vpk\puente-vita.vpk`"" -WorkingDirectory $V -PassThru
  Start-Sleep 12; Stop-Process -Id $pinst.Id -Force -ErrorAction SilentlyContinue; Start-Sleep 1
}
Get-ChildItem "$D\capturas" -Filter *.bmp -ErrorAction SilentlyContinue | Remove-Item -Force
if ($teclado) { Copy-Item $teclado "$D\prueba-teclado.txt" -Force }
if (-not (Get-Process Vita3K -ErrorAction SilentlyContinue)) {
  Start-Process "$V\Vita3K.exe" -ArgumentList "-r BRGT00001" -WorkingDirectory $V | Out-Null; Start-Sleep 12
}
Copy-Item o.txt "$D\prueba-ordenes.txt" -Force
$t = 0; while ((Test-Path "$D\prueba-ordenes.txt") -and $t -lt 20) { Start-Sleep 1; $t++ }
"ordenes recogidas tras $t s"
Start-Sleep $espera
Get-ChildItem "$D\capturas" -Filter *.bmp | ForEach-Object { $b = [System.Drawing.Image]::FromFile($_.FullName); $b.Save("fotos\" + $_.BaseName + ".png", [System.Drawing.Imaging.ImageFormat]::Png); $b.Dispose() }
$j = Juego; "ventana: $($j[1])"
"== puente.log"; Get-Content "$D\puente.log" -Tail 40 -ErrorAction SilentlyContinue
