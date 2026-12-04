# Massima 2.0 - fase 5 sul PC: idee dalla piu' pesante, 500 mazzi (1.000 partite) contro Massima
# e contro il bot umano. Ripartibile: blocchi finiti in cache\, risultati in ris\. Stop: crea il file "ferma".
Set-Location -Path $PSScriptRoot
$env:BRISCOLA_POLICY = "politica.bin"
$env:BRISCOLA_SIM_CACHE = "cache"
$env:BRISCOLA_SIM_CHUNK = "50"
if (-not $env:RAYON_NUM_THREADS) { $env:RAYON_NUM_THREADS = "12" }
[System.Diagnostics.Process]::GetCurrentProcess().PriorityClass = 'BelowNormal'
$massima = "infer:20000:1:1000:0.25"
New-Item -ItemType Directory -Force -Path ris | Out-Null
foreach ($riga in Get-Content coda_pc.txt) {
  if (-not $riga.Trim()) { continue }
  $id, $envs, $spec = $riga -split '\|', 3
  foreach ($avv in @("massima", "umano")) {
    if (Test-Path "ferma") { "FERMATO" | Out-File fine.txt; exit 0 }
    $out = "ris\${id}_$avv.txt"
    if ((Test-Path $out) -and ((Get-Item $out).Length -gt 0)) { continue }
    $o = if ($avv -eq "umano") { "umano-vero" } else { $massima }
    $t0 = Get-Date
    & .\briscola-sim.exe --player $spec --opponent $o --deals 500 --seed 20261117 > "ris\$id.tmp" 2>> log.txt
    if ($LASTEXITCODE -eq 0) {
      $s = [int]((Get-Date) - $t0).TotalSeconds
      (Get-Content "ris\$id.tmp" | Select-String "Punteggio|Punti medi" | ForEach-Object { $_.Line }) + "secondi $s" | Set-Content -Encoding utf8 $out
      Remove-Item "ris\$id.tmp"
    } else { "$(Get-Date -Format s) $id $avv ERRORE $LASTEXITCODE" | Add-Content errori.txt }
  }
}
"FINITO" | Out-File fine.txt
