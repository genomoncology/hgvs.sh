# Install the x64 command from a local release. Requires PowerShell 7.
#requires -Version 7
param(
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][string]$Checksums,
    [string]$Directory = (Join-Path $HOME '.local\bin')
)
$ErrorActionPreference = 'Stop'
$name = [IO.Path]::GetFileName($Archive)
if ($name -cnotmatch '^hgvs-([0-9]+\.[0-9]+\.[0-9]+)-windows-x86_64\.zip$') {
    throw 'Choose the hgvs Windows x64 release zip.'
}
$version = $Matches[1]
$entries = @(foreach ($line in Get-Content -LiteralPath $Checksums) {
    $fields = $line.Trim() -split '\s+'
    if ($fields.Length -ge 2 -and $fields[1] -cin @($name, "*$name")) {
        if ($fields.Length -ne 2 -or $fields[0] -notmatch '^[a-fA-F0-9]{64}$') {
            throw "Invalid SHA-256 entry for $name."
        }
        $fields[0]
    }
})
if ($entries.Length -ne 1) { throw "Expected exactly one SHA-256 entry for $name." }

# Keep the verified archive open without write or delete sharing until extraction ends.
$stream = [IO.File]::OpenRead((Resolve-Path -LiteralPath $Archive).ProviderPath)
try {
    if ((Get-FileHash -InputStream $stream -Algorithm SHA256).Hash -ne $entries[0]) {
        throw "SHA-256 mismatch for $name."
    }
    $stream.Position = 0
    $zip = [IO.Compression.ZipArchive]::new($stream, 'Read')
    try {
        $names = @($zip.Entries.FullName | Sort-Object)
        if ($names.Length -ne 3 -or ($names -join '|') -cne 'hgvs.exe|LICENSE-APACHE|LICENSE-MIT') {
            throw 'Unexpected archive contents.'
        }
        $folder = [IO.Directory]::CreateDirectory($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Directory))
        $target = Join-Path $folder.FullName 'hgvs.exe'
        foreach ($path in @($folder.FullName, $target)) {
            if ((Test-Path -LiteralPath $path) -and ((Get-Item -Force -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                throw "Refusing to install through a link at $path."
            }
        }
        $stage = Join-Path $folder.FullName ('.hgvs-' + [guid]::NewGuid() + '.exe')
        try {
            [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry('hgvs.exe'), $stage)
            $reported = & $stage --version
            if ($LASTEXITCODE -ne 0 -or "$reported" -cne "hgvs $version") { throw 'Unexpected command version.' }
            [IO.File]::Move($stage, $target, $true)
        } finally {
            [IO.File]::Delete($stage)
        }
    } finally {
        $zip.Dispose()
    }
} finally {
    $stream.Dispose()
}
Write-Output "Installed $target"
