# Installs a setup without questions, opens the app, looks for its window, and removes it again.
param([string]$Setup, [string]$Folder, [string]$Exe, [string]$Entry, [string]$Picture)
$ErrorActionPreference = "Stop"
function Check($what, $good) { if ($good) { "ok    $what" } else { throw "FAILED $what" } }
$place = Join-Path $env:LOCALAPPDATA "Programs\$Folder"
$program = Join-Path $place $Exe
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$Entry"

foreach ($time in "first", "second") {
    $done = Start-Process $Setup "/S" -Wait -PassThru
    Check "$time install ends with 0" ($done.ExitCode -eq 0)
}
Check "program is there" (Test-Path $program)
Check "entry in the list of apps" (Test-Path $key)
"      version $((Get-ItemProperty $key).DisplayVersion)"

$before = @(Get-Process | ForEach-Object Id)
$app = Start-Process $program -PassThru
$window = $null
foreach ($i in 1..60) {
    Start-Sleep -Milliseconds 500
    $window = Get-Process | Where-Object { $before -notcontains $_.Id -and $_.Path -like "$place*" -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1
    if ($window) { break }
}
if ($window) { "      window '$($window.MainWindowTitle)' of $($window.ProcessName)" }
Start-Sleep 6
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
[System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
$bmp.Save($Picture)
Check "a window opened" ($null -ne $window)
Check "still open after 6 seconds" ($null -ne (Get-Process -Id $window.Id -ErrorAction SilentlyContinue))
"      memory $([int]((Get-Process -Id $window.Id).WorkingSet64 / 1MB)) MB"

# Only programs from the folder of the app are closed.
Get-Process | Where-Object { $_.Path -like "$place*" } | Stop-Process -Force
Start-Sleep 3
$remove = (Get-ItemProperty $key).UninstallString.Trim('"')
Start-Process $remove "/S" -Wait
foreach ($i in 1..60) { if (-not (Test-Path $program) -and -not (Test-Path $key)) { break }; Start-Sleep -Milliseconds 500 }
Check "program is gone" (-not (Test-Path $program))
Check "entry is gone" (-not (Test-Path $key))
