# Development only. Monet started from inside a packaged app keeps its files in
# that app's private AppData. This copies them to the real one; it never
# replaces a file that is already there.
param([string]$From, [switch]$Go)
$to = Join-Path $env:APPDATA 'Monet'
Get-ChildItem $From -File | Where-Object { $_.Name -in 'yt-dlp.exe','ytm-cache.bin','claude_runs.json','hidden.json','clips.json','config.json' } | ForEach-Object {
  $t = Join-Path $to $_.Name
  if (Test-Path $t) { "keep  $($_.Name) (already there, $((Get-Item $t).Length) bytes, $((Get-Item $t).LastWriteTime))" }
  else { "copy  $($_.Name) ($($_.Length) bytes)"; if ($Go) { Copy-Item $_.FullName $t } }
}
"--- real config"; Get-Content (Join-Path $to 'config.json')
