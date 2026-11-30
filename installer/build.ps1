param(
    [string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'

$isccCommand = Get-Command ISCC.exe -CommandType Application -ErrorAction SilentlyContinue
$iscc = if ($isccCommand) {
    $isccCommand.Source
} else {
    foreach ($base in @(${env:ProgramFiles(x86)}, "$env:LOCALAPPDATA\Programs")) {
        if ($base) {
            $candidate = Join-Path $base 'Inno Setup 6\ISCC.exe'
            if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                $candidate
                break
            }
        }
    }
}

if (-not $iscc) {
    throw 'Inno Setup 6 compiler (ISCC.exe) not found. Install Inno Setup 6 or add ISCC.exe to PATH.'
}

$root = Split-Path -Parent $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'
$binaries = @('arkhive-server', 'arkhive-client', 'arkhive-certgen')
$binaryArgs = foreach ($binary in $binaries) {
    '--bin'
    $binary
}
$isccArgs = @()
if ($OutputDirectory) {
    $outputPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
    $isccArgs += "/O$outputPath"
}
$isccArgs += Join-Path $PSScriptRoot 'arkhive.iss'

$previousEncodedFlags = $env:CARGO_ENCODED_RUSTFLAGS
$separator = [char]0x1f
$rustFlags = @(
    if ($null -ne $previousEncodedFlags) {
        $previousEncodedFlags.Split([char[]]@($separator), [StringSplitOptions]::RemoveEmptyEntries)
    } elseif ($env:RUSTFLAGS) {
        $env:RUSTFLAGS.Split([char[]]' ', [StringSplitOptions]::RemoveEmptyEntries)
    }
)

Push-Location -LiteralPath $root
try {
    $rustc = if ($env:RUSTC) { $env:RUSTC } else { 'rustc' }
    $sysroot = & $rustc --print sysroot
    if ($LASTEXITCODE -ne 0 -or -not $sysroot) {
        throw 'Could not find the Rust toolchain directory.'
    }
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
    $localPaths = @()
    foreach ($mapping in @(
        @{ Path = $root; Alias = '/arkhive' }
        @{ Path = $cargoHome; Alias = '/cargo' }
        @{ Path = $rustupHome; Alias = '/rustup' }
        @{ Path = $sysroot; Alias = '/rust-toolchain' }
    )) {
        $from = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($mapping.Path)
        $windowsPath = $from.Replace('/', '\')
        $slashPath = $from.Replace('\', '/')
        $rustFlags += "--remap-path-prefix=$windowsPath=$($mapping.Alias)"
        $rustFlags += "--remap-path-prefix=$slashPath=$($mapping.Alias)"
        $localPaths += $windowsPath, $slashPath
    }
    if ($env:USERPROFILE) {
        $localPaths += $env:USERPROFILE.Replace('/', '\'), $env:USERPROFILE.Replace('\', '/')
    }
    $rustFlags += '--remap-path-scope=object'
    $env:CARGO_ENCODED_RUSTFLAGS = $rustFlags -join $separator
    cargo build --locked --release --target $target --target-dir target @binaryArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo release build failed with exit code $LASTEXITCODE."
    }

    # Map bytes directly to characters so both narrow and wide paths can be searched.
    $byteEncoding = [Text.Encoding]::GetEncoding(28591)
    $encodedPaths = foreach ($path in ($localPaths | Select-Object -Unique)) {
        $byteEncoding.GetString([Text.Encoding]::UTF8.GetBytes($path))
        $byteEncoding.GetString([Text.Encoding]::Unicode.GetBytes($path))
    }
    $binaryDir = Join-Path $root "target/$target/release"
    foreach ($binary in $binaries) {
        $file = Join-Path $binaryDir "$binary.exe"
        $contents = $byteEncoding.GetString([IO.File]::ReadAllBytes($file))
        foreach ($path in $encodedPaths) {
            if ($contents.IndexOf($path, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
                throw "Local build path found in $binary.exe. Packaging stopped."
            }
        }
    }

    & $iscc @isccArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Inno Setup compilation failed with exit code $LASTEXITCODE."
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousEncodedFlags
    Pop-Location
}
