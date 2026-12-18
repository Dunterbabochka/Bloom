param([switch]$Archive, [switch]$Test, [switch]$FullFFmpeg, [string]$OutputDir = 'dist\rust')

function Test-CompactBuild([string]$Media) {
    foreach ($manifest in 'recipe.sha256', 'SHA256SUMS') {
        $list = Join-Path $Media $manifest
        if (!(Test-Path -LiteralPath $list)) { return $false }
        $expected = if ($manifest -eq 'recipe.sha256') {
            @('scripts/build-ffmpeg.sh', 'scripts/ffmpeg.sha256')
        } else {
            @('bin/ffmpeg.exe', 'bin/ffprobe.exe')
        }
        $root = if ($manifest -eq 'recipe.sha256') { $PSScriptRoot } else { $Media }
        $lines = Get-Content -LiteralPath $list
        foreach ($name in $expected) {
            $file = Join-Path $root $name
            if (!(Test-Path -LiteralPath $file)) { return $false }
            $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
            if ($lines -notcontains "$hash  $name") { return $false }
        }
    }
    return $true
}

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

    # Use the same portable binaries for the media tests and the release.
    $cache = New-Item -ItemType Directory -Force -Path '.build'
    if ($FullFFmpeg) {
        $build = 'ffmpeg-9.1-essentials_build'
        $sha256 = 'B9BBBB3ACECE000CBEEC994F856649354E52C773807841E78908374B24D658FD'
        $packagePath = Join-Path $cache.FullName "$build.zip"
        if (!(Test-Path -LiteralPath $packagePath)) {
            $download = "$packagePath.part"
            curl.exe --fail --location --retry 2 --output $download "https://www.gyan.dev/ffmpeg/builds/packages/$build.zip"
            if ($LASTEXITCODE) { throw 'Cannot download FFmpeg.' }
            if ((Get-FileHash -LiteralPath $download -Algorithm SHA256).Hash -ne $sha256) {
                throw 'Unexpected FFmpeg download checksum.'
            }
            Move-Item -LiteralPath $download -Destination $packagePath
        } elseif ((Get-FileHash -LiteralPath $packagePath -Algorithm SHA256).Hash -ne $sha256) {
            throw "Unexpected checksum. Remove the invalid cached file: $packagePath"
        }
        tar.exe -xf $packagePath -C $cache.FullName "$build/bin/ffmpeg.exe" "$build/bin/ffprobe.exe" "$build/LICENSE" "$build/README.txt"
        if ($LASTEXITCODE) { throw 'Cannot unpack FFmpeg.' }
        $media = Join-Path $cache.FullName $build
    } else {
        $media = Join-Path $cache.FullName 'compact\result'
        if (!(Test-CompactBuild $media)) {
            Write-Host 'Building compact FFmpeg with Ubuntu on WSL. This can take several minutes.'
            wsl.exe -d Ubuntu -- bash scripts/build-ffmpeg.sh
            if ($LASTEXITCODE -or !(Test-CompactBuild $media)) {
                throw 'Compact FFmpeg build failed. Check .build\compact logs or use -FullFFmpeg.'
            }
        }
    }
    foreach ($tool in 'ffmpeg.exe', 'ffprobe.exe') {
        $source = Join-Path $media "bin\$tool"
        $packed = Join-Path $cache.FullName "$tool.gz"
        $inputFile = [IO.File]::OpenRead($source)
        try {
            $outputFile = [IO.File]::Create($packed)
            try {
                $gzip = [IO.Compression.GZipStream]::new($outputFile, [IO.Compression.CompressionLevel]::Optimal)
                try { $inputFile.CopyTo($gzip) } finally { $gzip.Dispose() }
            } finally { $outputFile.Dispose() }
        } finally { $inputFile.Dispose() }
        (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash |
            Set-Content -LiteralPath "$packed.sha256" -Encoding ASCII -NoNewline
    }

    if ($Test) {
        cargo test --locked --release --features bundled-ffmpeg
        if ($LASTEXITCODE) { throw 'Bloom tests failed.' }
        cargo test --locked --release --features bundled-ffmpeg convert::tests::media_ -- --ignored
        if ($LASTEXITCODE) { throw 'Bloom media tests failed.' }
    }
    cargo build --locked --release --features bundled-ffmpeg
    if ($LASTEXITCODE) { throw 'Bloom build failed.' }
    $output = New-Item -ItemType Directory -Force -Path $OutputDir
    $exe = Copy-Item -LiteralPath 'target\release\Bloom.exe' -Destination $output.FullName -PassThru
    $exe
    if (!$Archive) { return }

    $hostLine = rustc -vV | Select-String -Pattern '^host: (.+)$'
    $triple = $hostLine.Matches.Groups[1].Value
    if ($triple -notlike 'x86_64-pc-windows-*') { throw 'Windows x64 is required for this archive.' }
    $metadata = cargo metadata --format-version 1 --locked --features bundled-ffmpeg --filter-platform $triple | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cannot read dependency licenses.' }
    $files = @{
        'Bloom.exe' = $exe.FullName
        'licenses/ffmpeg/LICENSE' = "$media\LICENSE"
        'LICENSE.txt' = Join-Path $PSScriptRoot 'LICENSE'
    }
    if ($FullFFmpeg) {
        $files['licenses/ffmpeg/README.txt'] = "$media\README.txt"
    } else {
        foreach ($name in 'build-ffmpeg.sh', 'ffmpeg.sha256') {
            $files["licenses/ffmpeg/scripts/$name"] = Join-Path $PSScriptRoot "scripts\$name"
        }
        $files['licenses/ffmpeg/configure.log'] = Join-Path $cache.FullName 'compact\configure.log'
        $files['licenses/ffmpeg/SHA256SUMS'] = "$media\SHA256SUMS"
        # Some MSYS2 packages only include license texts in their source archives.
        $licenses = @("$media\licenses", "$PSScriptRoot\scripts\ffmpeg-licenses")
        foreach ($notice in Get-ChildItem -LiteralPath $licenses -Recurse -File) {
            $files["licenses/ffmpeg/$($notice.Directory.Name)/$($notice.Name)"] = $notice.FullName
        }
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
