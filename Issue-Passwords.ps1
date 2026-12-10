param(
    [string]$ApiBase = 'http://localhost:5180/api/v1',
    [ValidateSet('plant-head')][string]$OnlyAccount
)

$ErrorActionPreference = 'Stop'
$api = $ApiBase.TrimEnd('/')
Add-Type -AssemblyName System.Net.Http
$handler = [System.Net.Http.HttpClientHandler]::new()
$handler.UseCookies = $false
$handler.AllowAutoRedirect = $false
$client = [System.Net.Http.HttpClient]::new($handler)
$null = $client.DefaultRequestHeaders.TryAddWithoutValidation('X-Requested-With', 'kpmpl-web')

function Invoke-IntegrationRequest($method, $path, $json, $key) {
    $request = [System.Net.Http.HttpRequestMessage]::new([System.Net.Http.HttpMethod]::new($method), "$api$path")
    try {
        if ($json) { $request.Content = [System.Net.Http.StringContent]::new($json, [Text.Encoding]::UTF8, 'application/json') }
        if ($key) { $null = $request.Headers.TryAddWithoutValidation('Idempotency-Key', $key) }
        $response = $client.SendAsync($request).GetAwaiter().GetResult()
        try {
            $null = $response.EnsureSuccessStatusCode()
            if ($path -eq '/auth/login') {
                return ($response.Headers.GetValues('Set-Cookie') | Select-Object -First 1)
            }
            return ($response.Content.ReadAsStringAsync().GetAwaiter().GetResult() | ConvertFrom-Json)
        } finally {
            $response.Dispose()
        }
    } finally {
        $request.Dispose()
    }
}

$password = Read-Host 'Current password for integration-admin' -AsSecureString
$pointer = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($password)
try {
    $login = Invoke-IntegrationRequest 'POST' '/auth/login' (ConvertTo-Json @{
        username = 'integration-admin'
        password = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($pointer)
    } -Compress)
} finally {
    [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($pointer)
    $password.Dispose()
}

$cookie = ([string]$login -split ';', 2)[0]
if (-not $cookie.StartsWith('__Host-kpmpl_sid=')) { throw 'Sign-in did not return a session.' }
$accountNames = @('gate-operator', 'qc-inspector', 'qc-reviewer', 'document-operator',
    'document-authority', 'head-office', 'accountant', 'integration-admin', 'plant-head')
if ($OnlyAccount) { $accountNames = @('plant-head') }
$null = $client.DefaultRequestHeaders.TryAddWithoutValidation('Cookie', $cookie)
$users = (Invoke-IntegrationRequest 'GET' '/admin/users').data
$accounts = @{}
foreach ($name in $accountNames) {
    $account = $users | Where-Object username -CEQ $name
    if (-not $account) { throw "Missing integration account '$name'." }
    $accounts[$name] = $account
}
foreach ($name in $accountNames) {
    $id = $accounts[$name].id
    $result = Invoke-IntegrationRequest 'POST' "/admin/users/$id/reset-password" $null ([guid]::NewGuid().ToString())
    if (-not $result.data.temporaryPassword) { throw "Password reset did not return a password for '$name'." }
    Write-Host "$name  $($result.data.temporaryPassword)"
}
$client.Dispose()
