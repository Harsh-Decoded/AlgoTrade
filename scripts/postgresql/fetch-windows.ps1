# Gets the PostgreSQL that the Windows installer carries (brief ALG-10 rule B3): the official binaries zip that
# postgresql.org offers for including PostgreSQL in another application's installer (built by EDB), checked against
# the SHA-256 pinned in postgresql.env, trimmed to the server, initdb and pg_ctl with their libraries and files (no
# pgAdmin, StackBuilder, documents, headers or debug symbols). It lists the libraries it keeps and any licence files
# the zip holds, for the third-party notices (rule E2).
#
# Usage: pwsh scripts/postgresql/fetch-windows.ps1 -Destination DEST
param([Parameter(Mandatory = $true)] [string] $Destination)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$settings = Get-Content (Join-Path $PSScriptRoot 'postgresql.env') -Raw | ConvertFrom-StringData
$zipName = "postgresql-$($settings.PG_WINDOWS_BUILD)-windows-x64-binaries.zip"
$work = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
    $zip = Join-Path $work $zipName
    Invoke-WebRequest -Uri "https://get.enterprisedb.com/postgresql/$zipName" -OutFile $zip `
        -MaximumRetryCount 3 -RetryIntervalSec 10
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
    if ($hash -ne $settings.PG_WINDOWS_SHA256) {
        throw "$zipName has SHA-256 $hash, not the pinned $($settings.PG_WINDOWS_SHA256)"
    }
    Write-Output "$zipName SHA-256 $hash matches"
    # Windows' own tar reads zip files, and much faster than Expand-Archive.
    & (Join-Path $env:SystemRoot 'System32\tar.exe') -xf $zip -C $work
    if ($LASTEXITCODE -ne 0) { throw "tar could not unpack $zipName" }
    $pgsql = Join-Path $work 'pgsql'
    Write-Output "The zip holds: $((Get-ChildItem -LiteralPath $pgsql).Name -join ', ')"

    if (Test-Path -LiteralPath $Destination) { Remove-Item -Recurse -Force -LiteralPath $Destination }
    $bin = New-Item -ItemType Directory -Force -Path (Join-Path $Destination 'bin')
    $lib = New-Item -ItemType Directory -Force -Path (Join-Path $Destination 'lib')
    foreach ($program in 'postgres.exe', 'initdb.exe', 'pg_ctl.exe') {
        Copy-Item -LiteralPath (Join-Path $pgsql "bin\$program") -Destination $bin
    }
    Copy-Item -Path (Join-Path $pgsql 'bin\*.dll') -Destination $bin
    Copy-Item -Path (Join-Path $pgsql 'lib\*.dll') -Destination $lib
    Copy-Item -Recurse -LiteralPath (Join-Path $pgsql 'share') -Destination (Join-Path $Destination 'share')
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'COPYRIGHT') -Destination $Destination

    # Licence files the zip carries for the libraries beside PostgreSQL, kept for the notices.
    $licences = Get-ChildItem -LiteralPath $pgsql -Recurse -File |
        Where-Object { $_.Name -match 'licen[cs]e|copying|copyright|notice' -and $_.FullName -notmatch 'pgAdmin|StackBuilder' }
    if ($licences) {
        $kept = New-Item -ItemType Directory -Force -Path (Join-Path $Destination 'licences')
        foreach ($file in $licences) {
            $name = $file.FullName.Substring($pgsql.Length + 1) -replace '[\\/]', '_'
            Copy-Item -LiteralPath $file.FullName -Destination (Join-Path $kept $name)
        }
        Write-Output "Licence files kept: $(($licences | ForEach-Object { $_.FullName.Substring($pgsql.Length + 1) }) -join ', ')"
    } else {
        Write-Output 'The zip holds no licence files for its libraries'
    }

    Write-Output 'Libraries kept beside the programs:'
    Get-ChildItem -LiteralPath $bin -Filter '*.dll' | ForEach-Object {
        $info = $_.VersionInfo
        Write-Output ("  {0}  {1}  {2}" -f $_.Name, $info.ProductName, $info.ProductVersion)
    }
    & (Join-Path $bin 'pg_ctl.exe') --version
    if ($LASTEXITCODE -ne 0) { throw 'pg_ctl does not run from its new folder' }
    & (Join-Path $bin 'postgres.exe') --version
    if ($LASTEXITCODE -ne 0) { throw 'postgres does not run from its new folder' }
    $size = (Get-ChildItem -LiteralPath $Destination -Recurse -File | Measure-Object -Sum Length).Sum
    Write-Output ("PostgreSQL for Windows ready in {0}: {1:N0} MB" -f $Destination, ($size / 1MB))
} finally {
    Remove-Item -Recurse -Force -LiteralPath $work -ErrorAction SilentlyContinue
}
