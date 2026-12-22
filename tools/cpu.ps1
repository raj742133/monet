# Monet's processor use over a few seconds, in percent of one core.
param([int]$s=8)
$a=(Get-Process monet | Measure-Object CPU -Sum).Sum; Start-Sleep $s; $b=(Get-Process monet | Measure-Object CPU -Sum).Sum
"{0:N1}% of a core" -f (($b-$a)*100/$s)
