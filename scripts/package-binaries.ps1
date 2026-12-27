param([string]$Version, [string]$OutDir)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $Version -cnotmatch '^[0-9]+\.[0-9]+\.[0-9]+\z' -or
    $Version -cne (Get-Content -Raw packages/client/package.json | ConvertFrom-Json).version) {
    throw 'Expected Windows and a matching stable version'
}
$target = switch ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()) {
    'X64' { 'x86_64' }
    'Arm64' { 'aarch64' }
    default { throw 'Unsupported Windows architecture' }
}
$triple = "$target-pc-windows-msvc"
rustup target add $triple
if ($LASTEXITCODE) { throw 'Missing Rust target' }
cargo build --locked --release --target $triple --bin frick --bin frick-server
if ($LASTEXITCODE) { throw 'Cargo build failed' }
$arch = if ($target -eq 'aarch64') { 'arm64' } else { 'x86_64' }
$name = "frick-$Version-windows-$arch.zip"
$null = [IO.Directory]::CreateDirectory($OutDir)
$zip = Join-Path $OutDir $name
$bin = Join-Path ($env:CARGO_TARGET_DIR ?? 'target') "$triple/release"
Compress-Archive -LiteralPath "$bin/frick.exe","$bin/frick-server.exe" -DestinationPath $zip
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$zip.sha256", "$hash  $name" + [Environment]::NewLine)
