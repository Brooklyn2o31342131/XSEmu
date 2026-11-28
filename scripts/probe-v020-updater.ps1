$ErrorActionPreference = 'Stop'
$root = Join-Path $env:RUNNER_TEMP 'probe-v020'
$null = New-Item -ItemType Directory -Path $root
$zip = Join-Path $root 'published.zip'
$base = 'https://github.com/zortos293/XSEmu/releases/download/v0.2.0'
$name = 'XSEmuLauncher-windows.zip'
$manifest = Invoke-RestMethod "$base/xsemu-manifest.json"
Invoke-WebRequest "$base/$name" -OutFile $zip
$expected = $manifest.launcher.sha256
$original = (Get-FileHash $zip).Hash
Write-Host "Published source: $((Get-Item $zip).Length) bytes; $original"
if ($original -ne $expected) { throw 'Published ZIP does not match its manifest' }
Expand-Archive $zip -DestinationPath $root
$app = Join-Path $root 'XSEmuLauncher/bin'
$env:XSEMU_LAUNCHER_DATA = Join-Path $root 'settings'
$env:XSEMU_UPDATE_TEST = 'install'
Remove-Item Env:QT_QPA_PLATFORM -ErrorAction SilentlyContinue
Remove-Item Env:XSEMU_BUSY_MARKER -ErrorAction SilentlyContinue
$testLog = Join-Path $env:XSEMU_LAUNCHER_DATA 'update-test.log'
$applyLog = Join-Path $env:TEMP 'xsemu-launcher-update.log'
$download = Join-Path $app "update/$name"
$p = Start-Process -FilePath (Join-Path $app 'XSEmuLauncher.exe') -WorkingDirectory $app -PassThru
$until = [DateTime]::UtcNow.AddSeconds(80)
try {
    while ([DateTime]::UtcNow -lt $until) {
        $p.Refresh()
        if ($p.HasExited -and -not (Test-Path $testLog)) {
            throw "The published launcher exited on startup ($($p.ExitCode))"
        }
        if (Test-Path $download) {
            $size = (Get-Item $download).Length
            $hash = (Get-FileHash $download).Hash
            Write-Host "Updater download: $size bytes; $hash"
            if ($hash -ne $expected) {
                if ($size -gt 0) {
                    $bytes = [IO.File]::OpenRead($download)
                    try {
                        $magic = [byte[]]::new(8)
                        $count = $bytes.Read($magic, 0, $magic.Length)
                        Write-Host "Updater download magic: $([Convert]::ToHexString($magic, 0, $count))"
                    } finally { $bytes.Dispose() }
                }
                throw 'Updater ZIP does not match its manifest'
            }
            break
        }
        if ((Test-Path $testLog) -and (Select-String -Quiet 'stopped after a failed step' $testLog)) { break }
        if (Test-Path $applyLog) { break }
        Start-Sleep -Milliseconds 200
    }
    if (-not (Test-Path $download) -and -not (Test-Path $applyLog)) {
        throw 'The packaged launcher never downloaded or applied the expected update'
    }
} finally {
    Start-Sleep -Seconds 4
    if (Test-Path $testLog) { Get-Content $testLog }
    if (Test-Path $applyLog) { Get-Content $applyLog -Tail 12 }
    Get-Process XSEmuLauncher -ErrorAction SilentlyContinue | Stop-Process -Force
}
