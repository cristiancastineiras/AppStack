param(
    [switch]$SkipChecks,
    [ValidateSet('x64','x86','arm64','all')]
    [string]$Arch = 'x64'
)
$ErrorActionPreference = 'Stop'
& {
    Push-Location (Join-Path $PSScriptRoot '..')
    try {
        $arches = if ($Arch -eq 'all') { @('x64','x86','arm64') } else { @($Arch) }
        $targets = @{
            'x64'   = 'x86_64-pc-windows-msvc'
            'x86'   = 'i686-pc-windows-msvc'
            'arm64' = 'aarch64-pc-windows-msvc'
        }
        if (-not $SkipChecks) {
            cargo fmt --all -- --check
            if ($LASTEXITCODE -ne 0) { throw 'Rust formatting check failed' }
            cargo clippy --all-targets --locked -- -D warnings
            if ($LASTEXITCODE -ne 0) { throw 'Clippy failed' }
            cargo test --all-targets --locked
            if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
        }
        $version = ((Get-Content 'Cargo.toml' | Select-String '^version\s*=\s*"([^"]+)"').Matches.Groups[1].Value)
        if (-not $version) { throw 'Package version was not found' }
        $binary = 'AppStackClassic'
        New-Item -ItemType Directory -Force -Path 'dist' | Out-Null

        foreach ($a in $arches) {
            $target = $targets[$a]
            Write-Output "Building $binary for $a ($target)..."
            & '.\scripts\build.ps1' -Arch $a
            $executable = Join-Path "target\$target\release" ($binary + '.exe')
            if (-not (Test-Path $executable)) {
                $executable = Join-Path 'target\release' ($binary + '.exe')
            }
            $suffix = switch ($a) { 'x64' { '-x64' } 'x86' { '-x86' } 'arm64' { '-arm64' } }
            $portable = Join-Path 'dist' ($binary + '-portable' + $suffix + '.exe')
            Copy-Item $executable $portable -Force
            Get-FileHash $portable -Algorithm SHA256
            Write-Output ('Portable executable: ' + $portable)
            $directory = Join-Path 'dist' ('installer-files' + $suffix)
            Remove-Item $directory -Recurse -Force -ErrorAction SilentlyContinue
            New-Item -ItemType Directory -Force -Path $directory | Out-Null
            Copy-Item $executable,'README.md','LICENSE','THIRD-PARTY-NOTICES.md','fonts\Inter-OFL.txt','fonts\SpaceGrotesk-OFL.txt','icons\Lucide-LICENSE.txt' $directory -Force
            $nsis = Get-Command makensis -ErrorAction SilentlyContinue
            if ($nsis) {
                $icon = Get-ChildItem "target\$target\release\build" -Filter ($binary + '.ico') -Recurse -ErrorAction SilentlyContinue |
                    Sort-Object LastWriteTime -Descending | Select-Object -First 1
                if (-not $icon) {
                    $icon = Get-ChildItem 'target\release\build' -Filter ($binary + '.ico') -Recurse -ErrorAction SilentlyContinue |
                        Sort-Object LastWriteTime -Descending | Select-Object -First 1
                }
                if (-not $icon) { throw "Icon $binary.ico not found in target build output" }
                $setup = Join-Path $PWD (Join-Path 'dist' ($binary + '-setup' + $suffix + '.exe'))
                & $nsis.Source /V2 "/DNAME=$binary" "/DEXE=$binary.exe" "/DVERSION=$version" "/DSOURCE=$(Join-Path $PWD $directory)" "/DICON=$($icon.FullName)" "/DOUTFILE=$setup" 'installer\appstack.nsi'
                if ($LASTEXITCODE -ne 0) { throw "Installer compilation failed for $a" }
                Get-FileHash $setup -Algorithm SHA256
                Write-Output ('Installer: ' + $setup)
            } else { Write-Warning 'makensis (NSIS) was not found; skipping the installer' }
        }

        # Backward-compatible aliases for the updater: x64 names without suffix
        if ($arches -contains 'x64') {
            $portableX64 = Join-Path 'dist' ($binary + '-portable-x64.exe')
            $portableLegacy = Join-Path 'dist' ($binary + '-portable.exe')
            Copy-Item $portableX64 $portableLegacy -Force
            $setupX64 = Join-Path 'dist' ($binary + '-setup-x64.exe')
            $setupLegacy = Join-Path 'dist' ($binary + '-setup.exe')
            if (Test-Path $setupX64) { Copy-Item $setupX64 $setupLegacy -Force }
        }
    } finally { Pop-Location }
}
