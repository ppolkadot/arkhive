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
Push-Location -LiteralPath $root
try {
    cargo build --release --target x86_64-pc-windows-msvc --target-dir target --bin arkhive-server --bin arkhive-client --bin arkhive-certgen
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo release build failed with exit code $LASTEXITCODE."
    }

    & $iscc (Join-Path $PSScriptRoot 'arkhive.iss')
    if ($LASTEXITCODE -ne 0) {
        throw "Inno Setup compilation failed with exit code $LASTEXITCODE."
    }
} finally {
    Pop-Location
}
