# Stops only the development build of Monet (target\fast), never an installed one.
Get-CimInstance Win32_Process -Filter "Name='monet.exe'" | ForEach-Object {
  "{0} {1}" -f $_.ProcessId, $_.CommandLine
  if ($_.ExecutablePath -like '*\Monet\target\fast\*') { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}
