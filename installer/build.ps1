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

$rustFlags += @(
    "--remap-path-prefix=$($root.Replace('/', '\'))=/arkhive"
    "--remap-path-prefix=$($root.Replace('\', '/'))=/arkhive"
    '--remap-path-scope=object'
)

Push-Location -LiteralPath $root
try {
    $env:CARGO_ENCODED_RUSTFLAGS = $rustFlags -join $separator
    cargo build --release --target x86_64-pc-windows-msvc --target-dir target --bin arkhive-server --bin arkhive-client --bin arkhive-certgen
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo release build failed with exit code $LASTEXITCODE."
    }

    & $iscc @isccArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Inno Setup compilation failed with exit code $LASTEXITCODE."
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousEncodedFlags
    Pop-Location
}
