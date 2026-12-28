$ErrorActionPreference='Stop'
$root=New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("Abi smoke "+[guid]::NewGuid()))
$script=Join-Path $root.FullName 'apply.ps1'
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '../src-tauri/src/portable.ps1') -Destination $script
$src=Join-Path $root.FullName 'new.bin'
$dst=Join-Path $root.FullName 'old.bin'
# Local stub. No binary is executed.
function Start-Process {
    param([string]$FilePath,[switch]$PassThru)
    if($FilePath -ne $dst -or !$PassThru){throw 'Wrong target'}
    if($case -eq 'spawn'){throw 'Simulated launch failure'}
    $child=[pscustomobject]@{ExitCode=1;Died=($case -eq 'crash')}
    $child|Add-Member -MemberType ScriptMethod -Name WaitForExit -Value {param($ms) return $this.Died}
    return $child
}
foreach($case in 'spawn','crash','corrupt','success'){
    [IO.File]::WriteAllText($src,$case)
    [IO.File]::WriteAllText($dst,'original')
    $hash=(Get-FileHash $src).Hash
    if($case -eq 'corrupt'){[IO.File]::WriteAllText($src,'modified')}
    $failed=$false
    try {& $script -WaitPid 2147483647 -SourceFile $src -TargetFile $dst -ExpectedHash $hash}
    catch {$failed=$true}
    if($case -eq 'success'){
        if($failed -or [IO.File]::ReadAllText($dst) -ne $case -or [IO.File]::ReadAllText("$dst.previous") -ne 'original'){throw 'Upgrade failed'}
    }elseif(!$failed -or [IO.File]::ReadAllText($dst) -ne 'original' -or !(Test-Path (Join-Path $root.FullName "failed-$hash"))){throw "Rollback failed $case"}
    Write-Output "ok $case"
}
