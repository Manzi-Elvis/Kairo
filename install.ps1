# Install the latest Kairo release on Windows:
#
#   irm https://raw.githubusercontent.com/Manzi-Elvis/Kairo/main/install.ps1 | iex
#
# Optional environment variables:
#   KAIRO_VERSION         install a specific release tag, for example v0.33.0-alpha
#   KAIRO_INSTALL_DIR     where to install (default: %LOCALAPPDATA%\Kairo)
#   KAIRO_NO_MODIFY_PATH  set to 1 to leave your PATH alone

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$repo = 'Manzi-Elvis/Kairo'
$target = 'x86_64-pc-windows-msvc'
$installDir = if ($env:KAIRO_INSTALL_DIR) { $env:KAIRO_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Kairo' }

$headers = @{ 'User-Agent' = 'kairo-installer' }
if ($env:GITHUB_TOKEN) { $headers['Authorization'] = "Bearer $env:GITHUB_TOKEN" }

if ($env:KAIRO_VERSION) {
    $release = Invoke-RestMethod -Headers $headers "https://api.github.com/repos/$repo/releases/tags/$($env:KAIRO_VERSION)"
} else {
    # The "latest" endpoint skips pre-releases, so list releases and take the newest.
    $release = @(Invoke-RestMethod -Headers $headers "https://api.github.com/repos/$repo/releases?per_page=1")[0]
}

$asset = $release.assets | Where-Object { $_.name -like "*$target.zip" } | Select-Object -First 1
if (-not $asset) { throw "No Windows download found in release $($release.tag_name)." }

$bin = Join-Path $installDir 'bin'
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('kairo-install-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    Write-Host "Downloading $($asset.name)..."
    $zip = Join-Path $tmp 'kairo.zip'
    Invoke-WebRequest -Headers @{ 'User-Agent' = 'kairo-installer' } -Uri $asset.browser_download_url -OutFile $zip
    Expand-Archive -Path $zip -DestinationPath $tmp
    $exe = Get-ChildItem -Path $tmp -Recurse -Filter kairo.exe | Select-Object -First 1
    if (-not $exe) { throw 'kairo.exe was not found in the download.' }

    New-Item -ItemType Directory -Force -Path $bin | Out-Null
    Copy-Item $exe.FullName (Join-Path $bin 'kairo.exe') -Force
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}

if ($env:KAIRO_NO_MODIFY_PATH -ne '1') {
    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($userPath -split ';') -notcontains $bin) {
        $newPath = if ($userPath) { "$userPath;$bin" } else { $bin }
        [Environment]::SetEnvironmentVariable('Path', $newPath, 'User')
        Write-Host "Added $bin to your PATH. Open a new terminal to use it."
    }
}

Write-Host "Installed: $(& (Join-Path $bin 'kairo.exe') --version)"