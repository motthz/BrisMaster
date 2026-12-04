# Ogni 30 minuti copia ris\*.txt nella copia locale del ramo claude/rl-stato (cartella $Repo)
# sotto massima2-fase5/ris e fa push, cosi' il cloud legge i risultati del PC.
param([string]$Repo = "..\rl-stato")
Set-Location -Path $PSScriptRoot
while ($true) {
  $dest = Join-Path $Repo "massima2-fase5\ris"
  New-Item -ItemType Directory -Force -Path $dest | Out-Null
  Copy-Item ris\*.txt $dest -Force -ErrorAction SilentlyContinue
  if (Test-Path errori.txt) { Copy-Item errori.txt (Join-Path $Repo "massima2-fase5\errori.txt") -Force }
  Push-Location $Repo
  git pull --rebase -q origin claude/rl-stato
  git add massima2-fase5
  git commit -q -m "fase 5: risultati dal PC" 2>$null
  git push -q origin HEAD:claude/rl-stato
  Pop-Location
  if (Test-Path fine.txt) { break }
  Start-Sleep -Seconds 1800
}
