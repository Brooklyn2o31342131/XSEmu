$ErrorActionPreference = 'Stop'
$root = Join-Path $env:RUNNER_TEMP 'probe-v020-to-v021'
$null = New-Item -ItemType Directory -Path $root
$base = 'https://github.com/zortos293/XSEmu/releases/download'

function Get-VerifiedBundle($tag, $directory) {
    $manifest = Invoke-RestMethod "$base/$tag/xsemu-manifest.json"
    if ($manifest.tag -ne $tag) { throw "Unexpected release manifest for $tag" }
    $zip = "$directory.zip"
    Invoke-WebRequest "$base/$tag/$($manifest.launcher.asset)" -OutFile $zip
    if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $manifest.launcher.sha256 -or
        (Get-Item $zip).Length -ne $manifest.launcher.size) {
        throw "Launcher ZIP for $tag does not match its manifest"
    }
    Expand-Archive $zip -DestinationPath $directory
    return $manifest
}

$old = Get-VerifiedBundle 'v0.2.0' (Join-Path $root 'old')
$new = Get-VerifiedBundle 'v0.2.1' (Join-Path $root 'new')
$app = Join-Path $root 'old/XSEmuLauncher/bin'
$exe = Join-Path $app 'XSEmuLauncher.exe'
$expectedExe = Join-Path $root 'new/XSEmuLauncher/bin/XSEmuLauncher.exe'
$newExeHash = (Get-FileHash $expectedExe -Algorithm SHA256).Hash
if ($newExeHash -eq (Get-FileHash $exe -Algorithm SHA256).Hash) { throw 'Launcher executable did not change' }

$env:XSEMU_LAUNCHER_DATA = Join-Path $root 'settings'
$env:XSEMU_UPDATE_TEST = 'install'
Remove-Item Env:QT_QPA_PLATFORM, Env:XSEMU_BUSY_MARKER -ErrorAction SilentlyContinue
$testLog = Join-Path $env:XSEMU_LAUNCHER_DATA 'update-test.log'
$applyLog = Join-Path $env:TEMP 'xsemu-launcher-update.log'
$p = Start-Process -FilePath $exe -WorkingDirectory $app -PassThru
try {
    $until = [DateTime]::UtcNow.AddSeconds(150)
    $restarted = $false
    while ([DateTime]::UtcNow -lt $until) {
        if ((Test-Path $testLog) -and (Select-String -Path $testLog -Quiet -SimpleMatch 'stopped after a failed step')) {
            throw 'The installed v0.2.0 updater reported a failed step'
        }
        if ((Test-Path $applyLog) -and (Select-String -Path $applyLog -Quiet -SimpleMatch 'files replaced; starting the new launcher')) {
            $restarted = @(Get-Process XSEmuLauncher -ErrorAction SilentlyContinue | Where-Object {
                $_.Id -ne $p.Id -and $_.Path -eq $exe
            }).Count -gt 0
            if ($restarted) { break }
        }
        Start-Sleep -Milliseconds 250
    }
    if (-not $restarted) { throw 'The new launcher did not restart' }
    if ((Get-FileHash $exe -Algorithm SHA256).Hash -ne $newExeHash) { throw 'The restarted launcher is not the v0.2.1 executable' }
    foreach ($name in $new.core.files.PSObject.Properties.Name) {
        if ((Get-FileHash (Join-Path "$app/core" $name) -Algorithm SHA256).Hash -ne $new.core.files.$name) {
            throw "Installed Core file '$name' is not the v0.2.1 release file"
        }
    }
    $coreVersion = (Get-Content "$app/core/version.json" -Raw | ConvertFrom-Json).version
    $oldVersion = (Get-Content "$app/core.old/version.json" -Raw | ConvertFrom-Json).version
    if ($coreVersion -ne $new.core.version -or $oldVersion -ne $old.core.version) {
        throw "Unexpected installed Core or backup version: $coreVersion and $oldVersion"
    }
    Start-Sleep -Seconds 10
    $lines = Get-Content $testLog
    if (@($lines | Where-Object { $_ -match 'install: the Core, 0\.2\.0 to 0\.2\.1' }).Count -ne 1 -or
        @($lines | Where-Object { $_ -match 'install: the launcher, 0 to 0\.2\.1' }).Count -ne 1 -or
        @($lines | Where-Object { $_ -match 'install: the (?:Core|launcher),' }).Count -ne 2) {
        throw 'Update order, target version or no-repeat check failed'
    }
    Write-Host "Upgrade verified: the v0.2.1 launcher restarted, all Core files matched, and Core $oldVersion remains recoverable."
} finally {
    if (Test-Path $testLog) { Get-Content $testLog }
    if (Test-Path $applyLog) { Get-Content $applyLog -Tail 16 }
    Get-Process XSEmuLauncher -ErrorAction SilentlyContinue | Stop-Process -Force
}
