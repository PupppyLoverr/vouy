# Builds vo.uy Design for Windows. With Inno Setup installed it also makes the installer.
$ErrorActionPreference = "Stop"
$Root = Resolve-Path "$PSScriptRoot\..\.."
$Version = (Select-String -Path "$Root\app\Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
Push-Location $Root
try {
    cargo build --release --locked -p vouy-design --target-dir "$Root\target"
    if ($LASTEXITCODE -ne 0) { throw "The build failed" }
    New-Item -ItemType Directory -Force "$Root\dist" | Out-Null
    $Iscc = Get-Command iscc -ErrorAction SilentlyContinue
    if (-not $Iscc) { $Iscc = Get-Command "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" -ErrorAction SilentlyContinue }
    if ($Iscc) {
        & $Iscc "/DVERSION=$Version" "$PSScriptRoot\vouy-design.iss"
        if ($LASTEXITCODE -ne 0) { throw "The installer failed" }
    } else {
        Write-Host "Inno Setup is missing, so there is no installer. The program is target\release\vouy-design.exe"
    }
} finally {
    Pop-Location
}
