# Smoke test of the Windows installer (brief ALG-10 rules B6, C10 and D1), run by the Installers workflow on a fresh
# GitHub machine:
#
#   pwsh scripts/smoke/windows.ps1 -Setup AlgoTrade_0.1.0_x64-setup.exe
#
#  1. The setup installs silently for this Windows user.
#  2. At the first start the app writes its settings, creates its own database, starts it and says it runs on it
#     (PostgreSQL of the pinned version on 127.0.0.1).
#  3. Opened again while it runs, no second copy starts and the running one goes on (brief ALG-21).
#  4. The setup refuses to go on while the app runs, and leaves the app running (rule D1).
#  5. The app is ended as a crash would end it, so its database is left running, as after a crash.
#  6. Uninstalling stops that database (rule D1) and keeps the data folder (rule C10).
#  7. Installed again, the app starts the same database without creating another one.
# A graceful Quit that stops the database is proven by the engine's tests, which the checks run on Windows too.
# Any failure prints the app's log and the database's logs.
param([Parameter(Mandatory = $true)] [string] $Setup)

$ErrorActionPreference = 'Stop'

$settings = Get-Content (Join-Path $PSScriptRoot '..\postgresql\postgresql.env') -Raw | ConvertFrom-StringData
$data = Join-Path $env:APPDATA 'AlgoTrade'
$installed = Join-Path $env:LOCALAPPDATA 'AlgoTrade'
$program = Join-Path $installed 'AlgoTrade.exe'
$leftRunning = Join-Path $data 'database\postmaster.pid'
$script:app = $null

# The app log's text. The app keeps the file open, so it is read with sharing allowed.
function Read-AppLog {
    $folder = Join-Path $data 'logs'
    if (-not (Test-Path -LiteralPath $folder)) { return '' }
    $text = foreach ($file in Get-ChildItem -LiteralPath $folder -Filter 'app.*.log' -File) {
        $stream = [IO.FileStream]::new($file.FullName, 'Open', 'Read', 'ReadWrite, Delete')
        $reader = [IO.StreamReader]::new($stream)
        try { $reader.ReadToEnd() } finally { $reader.Dispose() }
    }
    return ($text -join "`n")
}

function Fail([string] $Why) {
    Write-Output "::error::$Why"
    Write-Output '--- app log'
    Write-Output (Read-AppLog)
    Write-Output '--- database logs'
    $folder = Join-Path $data 'logs\database'
    if (Test-Path -LiteralPath $folder) {
        Get-ChildItem -LiteralPath $folder -File | ForEach-Object {
            Write-Output "- $($_.Name)"
            Get-Content -LiteralPath $_.FullName -Tail 40
        }
    }
    if ($script:app -and -not $script:app.HasExited) { Stop-Process -Id $script:app.Id -Force }
    exit 1
}

# How many lines of the app log carry the event.
function Count-Event([string] $Name) {
    return ([regex]::Matches((Read-AppLog), [regex]::Escape("`"event`":`"$Name`""))).Count
}

function Wait-ForEvent([string] $Name, [int] $Wanted, [int] $Seconds) {
    for ($second = 0; $second -lt $Seconds; $second++) {
        if ((Count-Event $Name) -ge $Wanted) { return }
        if ($script:app.HasExited) { Fail "the app ended before its log said $Name" }
        Start-Sleep -Seconds 1
    }
    Fail "the app log has no $Name (number $Wanted) after $Seconds s"
}

function Invoke-Setup {
    return (Start-Process -FilePath $Setup -ArgumentList '/S' -Wait -PassThru).ExitCode
}

function Start-App {
    $script:app = Start-Process -FilePath $program -PassThru
}

Write-Output 'Install silently'
$code = Invoke-Setup
if ($code -ne 0) { Fail "the setup ended with code $code" }
if (-not (Test-Path -LiteralPath $program)) { Fail "the setup did not install $program" }

Write-Output 'First start: the app writes its settings, creates its own database and starts it'
Start-App
Wait-ForEvent 'app.start' 1 240
$line = (Read-AppLog) -split "`n" | Where-Object { $_ -match '"event":"app\.start"' } | Select-Object -Last 1
if (-not $line.Contains("`"database`":`"PostgreSQL $($settings.PG_VERSION) on 127.0.0.1:")) {
    Fail "the app does not say it runs on its own PostgreSQL $($settings.PG_VERSION) on 127.0.0.1: $line"
}
if (-not (Select-String -LiteralPath (Join-Path $data 'settings.toml') -Pattern '^own_server = true' -Quiet)) {
    Fail 'settings.toml does not say own_server = true'
}
if ((Count-Event 'db.own_created') -ne 1) { Fail 'the app log does not say the database was created once' }
if ((Count-Event 'db.own_started') -ne 1) { Fail 'the app log does not say the database was started once' }

Write-Output 'Opened again while it runs: the second copy ends by itself, the running one goes on'
$again = Start-Process -FilePath $program -PassThru
$null = $again.Handle # kept open, so the code it ends with can be read
if (-not $again.WaitForExit(30000)) {
    Stop-Process -Id $again.Id -Force
    Fail 'a second copy of the app keeps running'
}
if ($again.ExitCode -ne 0) { Fail "the second copy ended with code $($again.ExitCode)" }
Wait-ForEvent 'app.opened_again' 1 30
if ((Count-Event 'app.starting') -ne 1) { Fail 'the second copy went on to its start-up' }
if ((Count-Event 'db.own_stopped') -ne 0) { Fail 'the second copy stopped the database of the running one' }
if ($script:app.HasExited) { Fail 'the running copy ended when the app was opened again' }

Write-Output 'The setup refuses while the app runs'
$code = Invoke-Setup
if ($code -eq 0) { Fail 'the setup went on while the app was running' }
if ($script:app.HasExited) { Fail 'the setup closed the app' }
Write-Output "The setup stopped with code $code and left the app running"

Write-Output 'End the app as a crash would; its database stays running'
Stop-Process -Id $script:app.Id -Force
$script:app.WaitForExit()
if (-not (Test-Path -LiteralPath $leftRunning)) { Fail 'the database did not stay running after the app was ended' }

Write-Output 'Uninstall: it stops the database left running and keeps the data folder'
# _?= runs the uninstaller in place, so it is waited for (it then cannot delete itself).
$uninstaller = Join-Path $installed 'uninstall.exe'
$code = (Start-Process -FilePath $uninstaller -ArgumentList '/S', "_?=$installed" -Wait -PassThru).ExitCode
if ($code -ne 0) { Fail "the uninstaller ended with code $code" }
if (Test-Path -LiteralPath $program) { Fail "the uninstaller left $program" }
if (Test-Path -LiteralPath $leftRunning) { Fail 'the uninstaller did not stop the database left running' }
foreach ($kept in 'settings.toml', 'database\PG_VERSION', 'logs') {
    if (-not (Test-Path -LiteralPath (Join-Path $data $kept))) { Fail "the uninstaller removed $kept from the data folder" }
}

Write-Output 'Install again: the app starts the same database'
$code = Invoke-Setup
if ($code -ne 0) { Fail "the second setup ended with code $code" }
Start-App
Wait-ForEvent 'app.start' 2 180
if ((Count-Event 'db.own_created') -ne 1) { Fail 'the second install created another database' }
if ((Count-Event 'db.own_started') -ne 2) { Fail 'the second start did not start the database' }
Stop-Process -Id $script:app.Id -Force

Write-Output "Smoke test passed: $($line -replace '.*"database":"([^"]*)".*', '$1'), in $data\database"
