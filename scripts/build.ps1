param(
    [switch]$DebugBuild,
    [switch]$CheckOnly,
    [ValidateSet('x64','x86','arm64')]
    [string]$Arch
)
$ErrorActionPreference = 'Stop'
& {
    Push-Location (Join-Path $PSScriptRoot '..')
    $previousRustFlags = $env:RUSTFLAGS
    try {
        $env:RUSTFLAGS = ($previousRustFlags + ' -C target-feature=+crt-static').Trim()
        $arguments = @('--locked','--message-format','short','--bin','AppStackClassic')
        if ($Arch) {
            $target = switch ($Arch) {
                'x64'   { 'x86_64-pc-windows-msvc' }
                'x86'   { 'i686-pc-windows-msvc' }
                'arm64' { 'aarch64-pc-windows-msvc' }
            }
            $arguments += @('--target', $target)
        }
        if ($CheckOnly) { $operation = 'check' } else { $operation = 'build'; if (-not $DebugBuild) { $arguments += '--release' } }
        cargo $operation @arguments
        if ($LASTEXITCODE -ne 0) { throw 'AppStack compilation failed' }
    } finally { $env:RUSTFLAGS = $previousRustFlags; Pop-Location }
}
