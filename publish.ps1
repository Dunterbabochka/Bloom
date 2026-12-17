param([switch]$Archive, [switch]$Test)

$ErrorActionPreference = 'Stop'
$previousPath = $env:Path
$previousCargo = $env:CARGO_HOME
Push-Location $PSScriptRoot
try {
    if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue) -and
        (Test-Path -LiteralPath '.build\toolchain\bin\cargo.exe')) {
        $env:CARGO_HOME = "$PSScriptRoot\.build\cargo"
        $local = "$PSScriptRoot\.build\toolchain"
        $tools = "$local\lib\rustlib\x86_64-pc-windows-gnu\bin"
        $env:Path = "$local\bin;$PSScriptRoot\.build\msys\mingw64\bin;$tools;$tools\self-contained;$env:Path;C:\Program Files\Git\mingw64\bin"
    }
    if ($Test) {
        cargo test --locked --release
        if ($LASTEXITCODE) { throw 'Bloom tests failed.' }
    }
    cargo build --locked --release
    if ($LASTEXITCODE) { throw 'Bloom build failed.' }
    $output = New-Item -ItemType Directory -Force -Path 'dist\rust'
    $exe = Copy-Item -LiteralPath 'target\release\Bloom.exe' -Destination $output.FullName -PassThru
    $exe
    if (!$Archive) { return }

    $hostLine = rustc -vV | Select-String -Pattern '^host: (.+)$'
    $triple = $hostLine.Matches.Groups[1].Value
    if ($triple -notlike 'x86_64-pc-windows-*') { throw 'Windows x64 is required for this archive.' }
    $metadata = cargo metadata --format-version 1 --locked --filter-platform $triple | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot read dependency licenses.' }
    $files = @{
        'Bloom.exe' = $exe.FullName
        'LICENSE.txt' = Join-Path $PSScriptRoot 'LICENSE'
    }
    foreach ($package in $metadata.packages) {
        if (!$package.source) { continue }
        $folder = Split-Path -Parent $package.manifest_path
        $notices = Get-ChildItem -LiteralPath $folder -File |
            Where-Object Name -Match '^(COPYING|LICEN[SC]E|NOTICE|COPYRIGHT)'
        if (!$notices) { throw "No license found for $($package.name)" }
        foreach ($notice in $notices) {
            $files["licenses/$($package.name)-$($package.version)/$($notice.Name)"] = $notice.FullName
        }
    }

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $name = 'Bloom-rust-win-x64.zip'
    $archivePath = Join-Path $output.FullName $name
    $temporary = Join-Path $output.FullName ([IO.Path]::GetRandomFileName())
    $zip = [IO.Compression.ZipFile]::Open($temporary, 'Create')
    try {
        foreach ($entry in $files.GetEnumerator()) {
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $entry.Value, $entry.Key) | Out-Null
        }
    } finally {
        $zip.Dispose()
    }
    Move-Item -LiteralPath $temporary -Destination $archivePath -Force
    $hash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash
    "$hash  $name" | Set-Content -LiteralPath "$archivePath.sha256" -Encoding ASCII
    Get-Item -LiteralPath $archivePath, "$archivePath.sha256"
} finally {
    $env:Path = $previousPath
    $env:CARGO_HOME = $previousCargo
    Pop-Location
}
