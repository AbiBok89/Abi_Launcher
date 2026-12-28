param([int]$WaitPid,[string]$SourceFile,[string]$TargetFile,[string]$ExpectedHash)
$ErrorActionPreference = 'Stop'
if ($ExpectedHash -notmatch '^[a-fA-F0-9]{64}$') { throw 'Invalid digest' }
$marker = Join-Path $PSScriptRoot "failed-$ExpectedHash"
$backup = "$TargetFile.previous"
$temp = "$TargetFile.$([guid]::NewGuid()).tmp"
$installed = $false
try {
    if (Get-Process -Id $WaitPid -ErrorAction SilentlyContinue) {
        Wait-Process -Id $WaitPid -Timeout 30
    }
    [IO.File]::Copy($SourceFile, $temp, $false)
    if ((Get-FileHash -LiteralPath $temp).Hash -ne $ExpectedHash) { throw 'Digest mismatch' }
    [IO.File]::Replace($temp, $TargetFile, $backup)
    $installed = $true
    $child = Start-Process -FilePath $TargetFile -PassThru
    if ($child.WaitForExit(20000) -and $child.ExitCode -ne 0) { throw 'Startup failed' }
} catch {
    [IO.File]::WriteAllText($marker, 'Automatic update failed')
    if ($installed -and [IO.File]::Exists($backup)) {
        if ([IO.File]::Exists($TargetFile)) {
            [IO.File]::Replace($backup, $TargetFile, "$TargetFile.failed")
        } else {
            [IO.File]::Move($backup, $TargetFile)
        }
    }
    throw
} finally {
    if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) }
}
