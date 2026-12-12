# Usage: .\scripts\release.ps1 -Branch feat/x -Version 0.33.0-alpha -Message "what changed"
param(
    [Parameter(Mandatory)] [string]$Branch,
    [Parameter(Mandatory)] [string]$Version,
    [Parameter(Mandatory)] [string]$Message
)

function Run([string]$Command) {
    Write-Host "> $Command"
    Invoke-Expression $Command
    if ($LASTEXITCODE -ne 0) { throw "failed: $Command" }
}

if (git status --porcelain) { throw "working tree is not clean; commit or stash first" }
Run "git rev-parse --verify $Branch"
Run "git fetch origin"

# Refuse to continue if local dev/main have diverged from origin.
foreach ($b in 'dev', 'main') {
    Run "git checkout $b"
    Run "git merge --ff-only origin/$b"
}

Run "git checkout $Branch"

# Keep the crate version in step with the release tag.
$cargoPath = Join-Path $PWD 'Cargo.toml'
$cargo = [System.IO.File]::ReadAllText($cargoPath)
$bumped = [regex]::Replace($cargo, '(?m)^version = ".*"', "version = `"$Version`"", 1)
if ($bumped -ne $cargo) {
    [System.IO.File]::WriteAllText($cargoPath, $bumped, (New-Object System.Text.UTF8Encoding($false)))
    Run "cargo build"
    Run "git add Cargo.toml Cargo.lock"
    Run "git commit -m `"chore: bump version to $Version`""
}

# Test the feature branch before anything is merged or pushed.
Run "cargo test"
Run ".\scripts\check-examples.ps1"

Run "git checkout dev"
Run "git merge --no-ff $Branch -m `"merge: $Branch into dev`""
Run "git push -u origin dev"
Run "git push -u origin $Branch"

Run "git checkout main"
Run "git merge --no-ff dev -m `"release: merge dev into main for v$Version`""
Run "git push origin main"
Run "git tag -a v$Version -m `"v${Version}: $Message`""
Run "git push origin v$Version"
Run "git checkout dev"