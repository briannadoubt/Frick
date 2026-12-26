param([string]$Version, [string]$Dist)
$ErrorActionPreference = 'Stop'
$installer = Join-Path $PSScriptRoot 'install.ps1'
$tmp = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$old = $env:FRICK_INSTALL_DIR
$env:FRICK_INSTALL_DIR = Join-Path $tmp 'local tools'
function Invoke-WebRequest($Uri, $OutFile, $TimeoutSec) {
    $file = Split-Path -Leaf $OutFile
    if ($Uri -cne "https://github.com/briannadoubt/Frick/releases/download/$Version/$file") { throw 'Unexpected URL' }
    Copy-Item -LiteralPath (Join-Path $Dist $file) -Destination $OutFile
    if ($corrupt -and $file.EndsWith('.zip')) { [IO.File]::AppendAllText($OutFile, 'broken') }
}
try {
    $corrupt = $false
    $active = & $installer $Version
    if ((& $installer $Version) -cne $active) { throw 'Reinstallation failed' }
    $corrupt = $true
    try { & $installer $Version; throw 'Corruption accepted' }
    catch { if ($_.Exception.Message -ne 'Invalid archive or checksum') { throw } }
    foreach ($tool in 'frick','frick-server') {
        $actual = & (Join-Path $active "$tool.exe") -V
        if ($LASTEXITCODE -ne 0 -or "$actual" -cne "$tool $Version") { throw 'Incorrect installed tool' }
    }
    Write-Host 'Windows installation checks passed'
} finally {
    $env:FRICK_INSTALL_DIR = $old
    if ([IO.Directory]::Exists($tmp)) { [IO.Directory]::Delete($tmp, $true) }
}
