param([string]$Version = '0.6.3')
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid version' }
$exe = Join-Path $PSScriptRoot "../release/v$Version/AbiLauncher.exe"
$hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Output "https://www.virustotal.com/gui/file/$hash"
$key = $env:VT_API_KEY
try {
    if (!$key) {
        $secret = Read-Host 'VirusTotal API key (hidden, session only)' -AsSecureString
        $key = [System.Net.NetworkCredential]::new('', $secret).Password
    }
    if ($key -notmatch '^[a-fA-F0-9]{64}$') { throw 'Invalid key format' }
    try {
        $report = Invoke-RestMethod -Uri "https://www.virustotal.com/api/v3/files/$hash" -Headers @{'x-apikey'=$key} -MaximumRedirection 0 -TimeoutSec 30
    } catch {
        if ($_.Exception.Response.StatusCode -eq 404) { throw 'No report found. No file was uploaded.' }
        throw "VirusTotal request failed. HTTP $([int]$_.Exception.Response.StatusCode)"
    }
    $attr = $report.data.attributes
    if ($attr.sha256 -ne $hash -or !$attr.last_analysis_stats -or !$attr.last_analysis_results) { throw 'Missing or mismatched report' }
    $attr.last_analysis_stats | Format-List
    $attr.last_analysis_results.PSObject.Properties.Value | Where-Object { $_.category -in 'malicious','suspicious' } | Select-Object engine_name,category,result
} finally {
    $key = $null
    if ($secret) { $secret.Dispose() }
}
