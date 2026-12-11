$V = Join-Path $env:USERPROFILE 'Vita3K-puente'
$PREF = Join-Path $env:APPDATA 'Vita3K\Vita3K'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public class W {
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint f);
 [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out R r);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
 [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
 [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint c, uint t);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
 [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
 public delegate bool EP(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EP f, IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
 [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
}
'@
function Ventanas($procId) {
  $res = New-Object System.Collections.ArrayList
  [W]::EnumWindows({ param($h, $l) $p = 0; [void][W]::GetWindowThreadProcessId($h, [ref]$p)
    if ($p -eq $procId -and [W]::IsWindowVisible($h)) { $sb = New-Object System.Text.StringBuilder 256; [void][W]::GetWindowText($h, $sb, 256); [void]$res.Add(@($h, $sb.ToString())) }; $true }, [IntPtr]::Zero) | Out-Null
  return $res
}
function Foto($h, $file) {
  $r = New-Object W+R; [void][W]::GetWindowRect($h, [ref]$r); $w = $r.r - $r.l; $hh = $r.b - $r.t
  if ($w -le 0) { "sin tamaño"; return }
  $bmp = New-Object System.Drawing.Bitmap $w, $hh; $g = [System.Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
  $ok = [W]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $g.Dispose(); $bmp.Save($file); $bmp.Dispose(); "foto $file ok=$ok ${w}x$hh"
}
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Collections.Generic;
public class C { public delegate bool EP(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr p, EP f, IntPtr l);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
 public static List<IntPtr> Hijos(IntPtr p){ var r=new List<IntPtr>(); EnumChildWindows(p,(h,l)=>{r.Add(h);return true;},IntPtr.Zero); return r; } }
'@
$TECLAS = @{ X=@(0x58,0x2D,0); C=@(0x43,0x2E,0); Z=@(0x5A,0x2C,0); V=@(0x56,0x2F,0); Q=@(0x51,0x10,0); E=@(0x45,0x12,0)
  ENTER=@(0x0D,0x1C,0); RSHIFT=@(0xA1,0x36,0); UP=@(0x26,0x48,1); DOWN=@(0x28,0x50,1); LEFT=@(0x25,0x4B,1); RIGHT=@(0x27,0x4D,1)
  T=@(0x54,0x14,0); F12=@(0x7B,0x58,0); U=@(0x55,0x16,0); O=@(0x4F,0x18,0); W=@(0x57,0x11,0); S=@(0x53,0x1F,0); A=@(0x41,0x1E,0); D=@(0x44,0x20,0); P=@(0x50,0x19,0) }
function Juego { $pr = Get-Process Vita3K -ErrorAction SilentlyContinue | Select-Object -First 1; if (-not $pr) { return $null }
  foreach ($w_ in (Ventanas $pr.Id)) { if ($w_[1] -match 'BRGT') { return $w_ } }; return $null }
function Destinos($h) { $l = @($h) + @([C]::Hijos($h)); return $l }
function LParamTecla($k, $up) { $s = $k[1]; [long]$lp = 1 -bor ($s -shl 16); if ($k[2]) { $lp = $lp -bor (1 -shl 24) }; if ($up) { $lp = $lp -bor ([long]3 -shl 30) }; return [IntPtr]$lp }
function Tecla($nombres, $ms) {
  $j = Juego; if (-not $j) { "no hay ventana"; return }
  $ks = $nombres -split '\+' | ForEach-Object { $TECLAS[$_.ToUpper()] }
  foreach ($d in (Destinos $j[0])) { foreach ($k in $ks) { [void][W]::PostMessage($d, 0x100, [IntPtr]$k[0], (LParamTecla $k $false)) } }
  Start-Sleep -Milliseconds $ms
  foreach ($d in (Destinos $j[0])) { foreach ($k in $ks) { [void][W]::PostMessage($d, 0x101, [IntPtr]$k[0], (LParamTecla $k $true)) } }
}
function Toque($x, $y, $ms) { # coordenadas de la Vita (960x544) → cliente
  $j = Juego; if (-not $j) { return }
  foreach ($d in (Destinos $j[0])) { $r = New-Object W+R; [void][W]::GetClientRect($d, [ref]$r); $cw = $r.r - $r.l; $ch = $r.b - $r.t; if ($cw -le 0) { continue }
    $cx = [int]($x * $cw / 960); $cy = [int]($y * $ch / 544); $lp = [IntPtr](($cy -shl 16) -bor $cx)
    [void][W]::PostMessage($d, 0x200, [IntPtr]0, $lp); [void][W]::PostMessage($d, 0x201, [IntPtr]1, $lp) }
  Start-Sleep -Milliseconds $ms
  foreach ($d in (Destinos $j[0])) { $r = New-Object W+R; [void][W]::GetClientRect($d, [ref]$r); $cw = $r.r - $r.l; $ch = $r.b - $r.t; if ($cw -le 0) { continue }
    $cx = [int]($x * $cw / 960); $cy = [int]($y * $ch / 544); [void][W]::PostMessage($d, 0x202, [IntPtr]0, [IntPtr](($cy -shl 16) -bor $cx)) }
}
function FotoJuego($nombre) {
  $antes = Get-Date; Tecla 'F12' 80; Start-Sleep -Milliseconds 1500
  $f = Get-ChildItem $PREF, $V -Recurse -Include *.jpg, *.png -ErrorAction SilentlyContinue | Where-Object { $_.FullName -match 'screenshots' -and $_.LastWriteTime -ge $antes.AddSeconds(-1) } | Sort-Object LastWriteTime -Descending | Select-Object -First 1
  if ($f) { Copy-Item $f.FullName ("fotos\" + $nombre + $f.Extension); "foto $nombre" } else { "foto ${nombre}: NO" }
}
function Ordenes($archivo) {
  New-Item -ItemType Directory -Force fotos | Out-Null
  foreach ($l in Get-Content $archivo) { $l = $l.Trim(); if (-not $l -or $l.StartsWith('#')) { continue }; $a = $l -split '\s+'
    switch ($a[0]) {
      'tecla' { $ms = 120; if ($a.Count -gt 2) { $ms = [int]$a[2] }; Tecla $a[1] $ms; Start-Sleep -Milliseconds 250 }
      'toque' { $ms = 120; if ($a.Count -gt 3) { $ms = [int]$a[3] }; Toque ([int]$a[1]) ([int]$a[2]) $ms; Start-Sleep -Milliseconds 250 }
      'espera' { Start-Sleep -Milliseconds ([int]$a[1]) }
      'foto' { FotoJuego $a[1] }
      default { "orden desconocida: $l" } } }
}
