param([switch]$Archive)

$ErrorActionPreference = 'Stop'
$project = Join-Path $PSScriptRoot 'src\Bloom\Bloom.csproj'
$output = Join-Path $PSScriptRoot 'dist'
$publishDir = if ($Archive) { Join-Path $PSScriptRoot '.build\package' } else { $output }
dotnet publish $project -c Release -r win-x64 --self-contained true -o $publishDir `
    -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true `
    -p:EnableCompressionInSingleFile=false -p:DebugType=None
if ($LASTEXITCODE -ne 0) { throw 'Bloom publish failed.' }
$exe = Get-Item -LiteralPath (Join-Path $publishDir 'Bloom.exe')
if (!$Archive) { return $exe }

# Only ship the application and explicit notices, even when dist contains older builds.
$assets = Get-Content -Raw (Join-Path $PSScriptRoot 'src\Bloom\obj\project.assets.json') | ConvertFrom-Json
$downloads = $assets.project.frameworks.PSObject.Properties.Value.downloadDependencies
$files = @{
    'Bloom.exe' = $exe.FullName
    'LICENSE.txt' = Join-Path $PSScriptRoot 'LICENSE'
}
foreach ($pack in 'Microsoft.NETCore.App.Runtime.win-x64', 'Microsoft.WindowsDesktop.App.Runtime.win-x64') {
    $item = $downloads | Where-Object name -EQ $pack
    if (!$item) { throw "Missing runtime pack: $pack" }
    $version = $item.version.TrimStart('[').Split(',')[0]
    $folder = Join-Path $assets.project.restore.packagesPath "$pack\$version"
    $license = if ($pack -like 'Microsoft.NETCore.*') { 'LICENSE.TXT' } else { 'LICENSE' }
    $files["licenses/$pack/LICENSE.txt"] = Join-Path $folder $license
    $notices = Join-Path $folder 'THIRD-PARTY-NOTICES.TXT'
    if (Test-Path -LiteralPath $notices) { $files["licenses/$pack/THIRD-PARTY-NOTICES.txt"] = $notices }
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
New-Item -ItemType Directory -Force -Path $output | Out-Null
$archivePath = Join-Path $output 'Bloom-win-x64.zip'
$temporary = Join-Path $publishDir ([IO.Path]::GetRandomFileName())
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
"$hash  Bloom-win-x64.zip" | Set-Content -LiteralPath "$archivePath.sha256" -Encoding ASCII
Get-Item -LiteralPath $archivePath, "$archivePath.sha256"
