param(
    [string]$PostgresBin = '',
    [string]$StateDirectory = (Join-Path $env:LOCALAPPDATA 'KPMPL-Live-Portable'),
    [ValidateRange(1024, 65535)][int]$WebPort = 5180,
    [ValidateRange(1024, 65535)][int]$ApiPort = 3014,
    [ValidateRange(1024, 65535)][int]$DatabasePort = 55434,
    [string]$ClamAvAddress = '127.0.0.1:3310',
    [switch]$TrustDataManCertificate,
    [switch]$InitializeOnly
)

$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
if (@($WebPort, $ApiPort, $DatabasePort | Select-Object -Unique).Count -ne 3) {
    throw 'Use three different ports for the website, API, and PostgreSQL.'
}
$node = (Get-Command node.exe -ErrorAction Stop).Source
$api = Join-Path $PSScriptRoot 'backend\bin\kpmpl-api.exe'
if (-not (Test-Path -LiteralPath $api)) { throw 'Extract the whole ZIP before launching Start.ps1.' }
if (-not $PostgresBin) {
    $initdbCommand = Get-Command initdb.exe -ErrorAction SilentlyContinue
    if ($initdbCommand) { $PostgresBin = Split-Path -Parent $initdbCommand.Source }
    else { $PostgresBin = Join-Path $env:ProgramFiles 'PostgreSQL\18\bin' }
}
$initdb = Join-Path $PostgresBin 'initdb.exe'
$pgctl = Join-Path $PostgresBin 'pg_ctl.exe'
$psql = Join-Path $PostgresBin 'psql.exe'
$createdb = Join-Path $PostgresBin 'createdb.exe'
foreach ($program in @($initdb, $pgctl, $psql, $createdb)) {
    if (-not (Test-Path -LiteralPath $program)) {
        throw 'PostgreSQL 18 command-line tools are required. Use -PostgresBin if installed in a different folder.'
    }
}

function Get-PlainText([Security.SecureString]$Secret) {
    $pointer = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($Secret)
    try { [Runtime.InteropServices.Marshal]::PtrToStringBSTR($pointer) }
    finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($pointer) }
}

New-Item -ItemType Directory -Path $StateDirectory -Force | Out-Null
$state = (Resolve-Path -LiteralPath $StateDirectory).Path
$dbData = Join-Path $state 'postgres'
$secretPath = Join-Path $state 'pg-password.dpapi'
$dbInitialized = Test-Path -LiteralPath (Join-Path $dbData 'PG_VERSION')
if (-not (Test-Path -LiteralPath $secretPath)) {
    if ($dbInitialized) { throw 'The PostgreSQL credential file is missing. Use the original Windows account and state folder.' }
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try {
        $bytes = New-Object byte[] 32
        $rng.GetBytes($bytes)
        $generated = ConvertTo-SecureString ([Convert]::ToBase64String($bytes)) -AsPlainText -Force
        ConvertFrom-SecureString $generated | Set-Content -LiteralPath $secretPath -Encoding ASCII
        $generated.Dispose()
        [Array]::Clear($bytes, 0, $bytes.Length)
    } finally { $rng.Dispose() }
}

$sqlSecret = Get-Content -LiteralPath $secretPath | ConvertTo-SecureString
$dbPassword = Get-PlainText $sqlSecret
$sqlSecret.Dispose()
$startedDatabase = $false
$apiProcess = $null
$dbArgs = @('-h', '127.0.0.1', '-p', "$DatabasePort", '-U', 'kpmpl_local', '-w')
try {
    if (-not $dbInitialized) {
        $pwFile = Join-Path $state ('init-password-' + [guid]::NewGuid().ToString('N') + '.tmp')
        try {
            Set-Content -LiteralPath $pwFile -Value $dbPassword -Encoding ASCII
            & $initdb -D $dbData -U kpmpl_local -A scram-sha-256 "--pwfile=$pwFile" --no-locale -E UTF8
            if ($LASTEXITCODE -ne 0) { throw 'PostgreSQL initialization failed.' }
        } finally {
            Remove-Item -LiteralPath $pwFile -ErrorAction SilentlyContinue
        }
    }

    & $pgctl -D $dbData status | Out-Null
    if ($LASTEXITCODE -ne 0) {
        & $pgctl -D $dbData -l (Join-Path $state 'postgres.log') -o "-h 127.0.0.1 -p $DatabasePort" -w start
        if ($LASTEXITCODE -ne 0) { throw "PostgreSQL could not start. Check the PostgreSQL log in $state." }
        $startedDatabase = $true
    }
    $env:PGPASSWORD = $dbPassword
    $dbExists = & $psql @dbArgs -d postgres -Atc "SELECT 1 FROM pg_database WHERE datname = 'kpmpl_integration'"
    if ($LASTEXITCODE -ne 0) { throw 'Could not connect to the local PostgreSQL instance.' }
    if ($dbExists -ne '1') {
        & $createdb @dbArgs kpmpl_integration
        if ($LASTEXITCODE -ne 0) { throw 'Could not create the integration database.' }
    }
    $env:DATABASE_URL = 'postgres://kpmpl_local:' + [Uri]::EscapeDataString($dbPassword) + "@127.0.0.1:$DatabasePort/kpmpl_integration"
    $dbPassword = $null
    $env:DOCUMENT_STORE_DIR = Join-Path $state 'documents'
    $env:CLAMAV_ADDR = $ClamAvAddress
    $env:BIND_ADDR = "127.0.0.1:$ApiPort"

    # The bootstrap command runs the embedded migrations and prints a one-time password.
    $hasAdmin = & $psql @dbArgs -d kpmpl_integration -Atc "SELECT to_regclass('public.users') IS NOT NULL"
    if ($LASTEXITCODE -ne 0) { throw 'Could not check the application schema.' }
    if ($hasAdmin -eq 't') {
        $hasAdmin = & $psql @dbArgs -d kpmpl_integration -Atc "SELECT EXISTS (SELECT 1 FROM users WHERE username = 'integration-admin')"
        if ($LASTEXITCODE -ne 0) { throw 'Could not check the application administrator.' }
    }
    if ($hasAdmin -ne 't') {
        & $api --create-admin integration-admin
        if ($LASTEXITCODE -ne 0) { throw 'Application administrator setup failed.' }
    }
    & $psql @dbArgs -d kpmpl_integration -v ON_ERROR_STOP=1 -f (Join-Path $PSScriptRoot 'Provision-Users.sql')
    if ($LASTEXITCODE -ne 0) { throw 'Application role account setup failed.' }
    Remove-Item Env:PGPASSWORD -ErrorAction SilentlyContinue
    if ($InitializeOnly) { return }

    $dataManSecret = Read-Host 'DataMan password for pravahax_readonly (press Enter to skip DataMan)' -AsSecureString
    try {
        if ($dataManSecret.Length -gt 0) {
            $env:DATAMAN_DATABASE_URL = 'mssql://pravahax_readonly:' +
                [Uri]::EscapeDataString((Get-PlainText $dataManSecret)) +
                '@192.168.1.200:1433/KAYGAONNew24?encrypt=true'
            $env:DATAMAN_TRUST_CERT = if ($TrustDataManCertificate) { '1' } else { '0' }
        } else {
            Remove-Item Env:DATAMAN_DATABASE_URL, Env:DATAMAN_TRUST_CERT -ErrorAction SilentlyContinue
            Write-Warning 'DataMan is disabled for this run; the API will use local/manual workflows and report degraded DataMan health.'
        }
    } finally { $dataManSecret.Dispose() }
    $apiLog = Join-Path $state 'api.log'
    $apiErrorLog = Join-Path $state 'api-error.log'
    $apiProcess = Start-Process -FilePath $api -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput $apiLog -RedirectStandardError $apiErrorLog
    Remove-Item Env:DATAMAN_DATABASE_URL, Env:DATABASE_URL -ErrorAction SilentlyContinue

    $deadline = [DateTime]::UtcNow.AddSeconds(45)
    $ready = $false
    while ([DateTime]::UtcNow -lt $deadline -and -not $apiProcess.HasExited) {
        try {
            $ready = (Invoke-WebRequest -UseBasicParsing -TimeoutSec 2 -Uri "http://127.0.0.1:$ApiPort/readyz").StatusCode -eq 200
            if ($ready) { break }
        } catch { Start-Sleep -Milliseconds 350 }
    }
    if (-not $ready) {
        $loginRejected = Select-String -LiteralPath $apiLog -SimpleMatch 'code=18456' -Quiet
        if ($loginRejected) {
            throw "DataMan SQL Server rejected the login (18456). Ask the DataMan administrator to check the server error state for pravahax_readonly and verify access to KAYGAONNew24. See $apiLog."
        }
        throw "The API did not become ready. Check $apiLog and $apiErrorLog."
    }

    Write-Host "API log: $apiLog"
    & $node (Join-Path $PSScriptRoot 'Serve.mjs') $WebPort $ApiPort
    if ($LASTEXITCODE -ne 0) { throw "Frontend server exited with code $LASTEXITCODE." }
} finally {
    if ($apiProcess -and -not $apiProcess.HasExited) {
        Stop-Process -InputObject $apiProcess -ErrorAction SilentlyContinue
    }
    Remove-Item Env:DATABASE_URL, Env:DATAMAN_DATABASE_URL, Env:DATAMAN_TRUST_CERT, Env:PGPASSWORD, Env:DOCUMENT_STORE_DIR, Env:CLAMAV_ADDR, Env:BIND_ADDR -ErrorAction SilentlyContinue
    if ($startedDatabase) { & $pgctl -D $dbData -w -m fast stop }
}
