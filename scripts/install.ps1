# PowerShell 7. Install a pinned Windows release in a private version directory.
param([string]$Version)
$ErrorActionPreference = 'Stop'
if ($Version -cnotmatch '^[0-9]+\.[0-9]+\.[0-9]+\z' -or $args.Count) {
    throw 'Usage: ./install.ps1 <major.minor.patch>'
}
if (-not $IsWindows) { throw 'Windows required' }
$arch = switch ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()) {
    'X64' { 'x86_64' }
    'Arm64' { 'arm64' }
    default { throw 'Unsupported Windows architecture' }
}
$root = $env:FRICK_INSTALL_DIR ?? (Join-Path $env:LOCALAPPDATA 'Frick')
if (![IO.Path]::IsPathFullyQualified($root)) { throw 'FRICK_INSTALL_DIR must be absolute' }
$null = [IO.Directory]::CreateDirectory($root)
$tmp = Join-Path $root ([guid]::NewGuid().ToString())
$null = [IO.Directory]::CreateDirectory($tmp)
try {
    $name = "frick-$Version-windows-$arch.zip"
    $base = "https://github.com/briannadoubt/Frick/releases/download/$Version"
    foreach ($file in @("$name.sha256", $name)) {
        Invoke-WebRequest -Uri "$base/$file" -OutFile (Join-Path $tmp $file) -TimeoutSec 300
    }
    $zip = Join-Path $tmp $name
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    if ([IO.File]::ReadAllText("$zip.sha256").TrimEnd() -cne "$hash  $name") {
        throw 'Invalid archive or checksum'
    }
    $tools = Join-Path $tmp 'tools'
    $null = [IO.Directory]::CreateDirectory($tools)
    $dest = Join-Path $root "$Version-windows-$arch-$hash"
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        foreach ($tool in 'frick','frick-server') {
            $exe = Join-Path $tools "$tool.exe"
            [IO.Compression.ZipFileExtensions]::ExtractToFile($archive.GetEntry("$tool.exe"), $exe)
            $actual = & $exe --version
            if ($LASTEXITCODE -ne 0 -or "$actual" -cne "$tool $Version") { throw "Unexpected $tool version" }
            if ([IO.Directory]::Exists($dest)) {
                $existing = Join-Path $dest "$tool.exe"
                if ((Get-FileHash -LiteralPath $existing).Hash -ne (Get-FileHash -LiteralPath $exe).Hash) {
                    throw "Existing $tool differs from verified release"
                }
            }
        }
    } finally { $archive.Dispose() }
    if (![IO.Directory]::Exists($dest)) { [IO.Directory]::Move($tools, $dest) }
    # Let the caller select this pair for the current shell without editing a profile.
    Write-Output $dest
} finally { [IO.Directory]::Delete($tmp, $true) }
