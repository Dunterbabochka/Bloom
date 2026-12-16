$ErrorActionPreference = 'Stop'
$project = Join-Path $PSScriptRoot 'src\Bloom\Bloom.csproj'
$output = Join-Path $PSScriptRoot 'dist'
dotnet publish $project -c Release -r win-x64 --self-contained true -o $output `
    -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true `
    -p:EnableCompressionInSingleFile=false -p:DebugType=None
if ($LASTEXITCODE -ne 0) { throw 'Bloom publish failed.' }
Get-Item -LiteralPath (Join-Path $output 'Bloom.exe')
