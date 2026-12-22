# Mide un ytmusic-tui que ya esté abierto en otra ventana (Windows, PowerShell 5.1 o 7).
# Uso: .\medir.ps1 [-Segundos 30]
param([int]$Segundos = 30)
$p = Get-Process ytmusic-tui -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { Write-Error 'Abre primero ytmusic-tui en otra ventana.'; exit 1 }
$antes = $p.TotalProcessorTime.TotalSeconds
Start-Sleep -Seconds $Segundos
$p.Refresh()
$cpu = ($p.TotalProcessorTime.TotalSeconds - $antes) / $Segundos * 100
'RAM (working set): {0:N1} MB' -f ($p.WorkingSet64 / 1MB)
'RAM privada:       {0:N1} MB' -f ($p.PrivateMemorySize64 / 1MB)
'CPU (un núcleo):   {0:N2} %' -f $cpu
