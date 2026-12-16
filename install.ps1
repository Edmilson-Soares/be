# Installs BE on Windows: downloads the compiler of the latest release, checks it, and adds it to your PATH.
#
#   powershell -c "iex (irm https://raw.githubusercontent.com/Edmilson-Soares/be/main/install.ps1)"
#   $env:BE_VERSION = "0.5.0-beta.4"; iex (irm https://raw.githubusercontent.com/Edmilson-Soares/be/main/install.ps1)
#   .\install.ps1 -Dir D:\tools\be      another folder (the default is %USERPROFILE%\.be\bin)
#   .\install.ps1 -NoPath               does not change the PATH
#   .\install.ps1 -Uninstall
#
# It writes only to that folder and to the PATH of your user. To update, run it again.
param([string]$Dir = "", [switch]$NoPath, [switch]$Uninstall)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$repo = "Edmilson-Soares/be"
if (-not $Dir) { $Dir = if ($env:BE_INSTALL) { $env:BE_INSTALL } else { Join-Path $env:USERPROFILE ".be\bin" } }
$exe = Join-Path $Dir "be.exe"

function Get-UserPath {
    $path = [Environment]::GetEnvironmentVariable("Path", "User")
    if ($path) { @($path.Split(";") | Where-Object { $_ }) } else { @() }
}

if ($Uninstall) {
    if (Test-Path $exe) { Remove-Item $exe -Force; Write-Host "removed $exe" }
    $rest = @(Get-UserPath | Where-Object { $_.TrimEnd("\") -ne $Dir.TrimEnd("\") })
    [Environment]::SetEnvironmentVariable("Path", ($rest -join ";"), "User")
    Write-Host "removed $Dir from the PATH"
    return
}

if (-not [Environment]::Is64BitOperatingSystem) { throw "there is no BE for 32-bit Windows" }
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$version = if ($env:BE_VERSION) { $env:BE_VERSION.TrimStart("v") } else { "" }
if (-not $version) {
    # the newest one, also if it is a beta
    try {
        $releases = @(Invoke-RestMethod "https://api.github.com/repos/$repo/releases?per_page=1" -UseBasicParsing | ForEach-Object { $_ })
        if ($releases.Count -gt 0) { $version = $releases[0].tag_name.TrimStart("v") }
    } catch {
        # the API answers a limited number of times to each network; the feed has no limit
        $feed = (Invoke-WebRequest "https://github.com/$repo/releases.atom" -UseBasicParsing).Content
        if ($feed -is [byte[]]) { $feed = [Text.Encoding]::UTF8.GetString($feed) }
        # it also has the tags whose files are not there yet: the newest one with files
        foreach ($found in [regex]::Matches($feed, '/releases/tag/v([0-9A-Za-z.-]+)"') | Select-Object -First 5) {
            $v = $found.Groups[1].Value
            try {
                Invoke-WebRequest "https://github.com/$repo/releases/download/v$v/SHA256SUMS" -UseBasicParsing | Out-Null
                $version = $v
                break
            } catch { }
        }
    }
    if (-not $version) { throw "there is no release yet" }
}
if ($version -notmatch '^[0-9A-Za-z.-]+$') { throw "invalid version: $version" }

$name = "be-$version-windows-x86_64"
$url = "https://github.com/$repo/releases/download/v$version"
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("be-install-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    Write-Host "downloading BE $version for windows x86_64"
    $zip = Join-Path $tmp "$name.zip"
    $sums = Join-Path $tmp "SHA256SUMS"
    Invoke-WebRequest "$url/$name.zip" -OutFile $zip -UseBasicParsing
    Invoke-WebRequest "$url/SHA256SUMS" -OutFile $sums -UseBasicParsing
    $line = Get-Content $sums | Where-Object { ($_ -split '\s+')[1] -in "$name.zip", "*$name.zip" } | Select-Object -First 1
    $expected = if ($line) { ($line -split '\s+')[0] } else { "none" }
    $actual = (Get-FileHash $zip -Algorithm SHA256).Hash
    if ($actual -ne $expected) { throw "the file is not the published one (sha256 $actual, expected $expected)" }

    Expand-Archive $zip -DestinationPath $tmp
    New-Item -ItemType Directory -Force -Path $Dir | Out-Null
    # an executable that is running cannot be replaced, but it can have another name
    if (Test-Path $exe) {
        Remove-Item "$exe.old" -Force -ErrorAction SilentlyContinue
        Move-Item $exe "$exe.old" -Force
    }
    Copy-Item (Join-Path $tmp "$name\be.exe") $exe
    Remove-Item "$exe.old" -Force -ErrorAction SilentlyContinue
} finally {
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
$installed = & $exe --version
if ($LASTEXITCODE -ne 0) { throw "BE $version does not run on this system" }
Write-Host "installed $exe ($installed)"

if (-not (Get-Command gcc, clang -ErrorAction SilentlyContinue)) {
    Write-Host "note: 'be run' and 'be build' also need a C compiler: winget install BrechtSanders.WinLibs.POSIX.UCRT"
}
if (-not $NoPath) {
    $path = @(Get-UserPath)
    if (-not ($path | Where-Object { $_.TrimEnd("\") -eq $Dir.TrimEnd("\") })) {
        [Environment]::SetEnvironmentVariable("Path", (($path + $Dir) -join ";"), "User")
        Write-Host "added $Dir to the PATH: open a new terminal"
    }
    if (($env:Path -split ";") -notcontains $Dir) { $env:Path = "$Dir;$env:Path" }
}
Write-Host "try: be --version"
