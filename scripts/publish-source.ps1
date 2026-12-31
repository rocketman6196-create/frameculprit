# Publishes the committed source to the public repository's main branch as one new commit.
#
#   scripts\publish-source.ps1          # builds the commit in a temp folder and shows what changed
#   scripts\publish-source.ps1 -Push    # the same, then pushes it
#
# Only tracked, committed files go out (git archive), authored with the GitHub no-reply address, so the private
# history and the e-mail address in it stay private. It never force-pushes, and it doesn't touch Releases.
# See docs/RELEASING.md, "Publish the source".

param(
    [switch]$Push,
    [string]$Ref = 'HEAD',
    [string]$Message
)

$ErrorActionPreference = 'Stop'

$Repo = 'https://github.com/rocketman6196-create/frameculprit.git'
$Name = 'rocketman6196-create'
$Email = '240169194+rocketman6196-create@users.noreply.github.com'

$root = Split-Path -Parent $PSScriptRoot
$version = (Get-Content (Join-Path $root 'package.json') -Raw | ConvertFrom-Json).version
if (-not $Message) { $Message = "FrameCulprit $version source code" }

$dirty = git -C $root status --porcelain
if ($dirty) { Write-Warning 'There are uncommitted changes; they will not be published.' }

$work = Join-Path ([IO.Path]::GetTempPath()) ("frameculprit-source-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
git clone --quiet $Repo $work
if ($LASTEXITCODE -ne 0) { throw 'git clone failed' }

# Replace the working tree with the committed tree of $Ref.
Get-ChildItem -LiteralPath $work -Force | Where-Object Name -ne '.git' | Remove-Item -Recurse -Force
$tar = Join-Path $work '.git\source.tar'
git -C $root archive --format=tar -o $tar $Ref
if ($LASTEXITCODE -ne 0) { throw 'git archive failed' }
# Windows' own tar by its full path: started from Git Bash, plain `tar` is Git's, which can't read C:\ paths.
& "$env:SystemRoot\System32\tar.exe" -xf $tar -C $work
if ($LASTEXITCODE -ne 0) { throw "Unpacking the source failed. Nothing was pushed. Folder: $work" }
Remove-Item $tar

git -C $work config user.name $Name
git -C $work config user.email $Email
git -C $work config core.autocrlf false
git -C $work add -A
if ($LASTEXITCODE -ne 0) { throw "git add failed. Nothing was pushed. Folder: $work" }

# What goes out must be every committed file and nothing else; a half-unpacked tree would delete the rest in public.
$expected = @(git -C $root ls-tree -r --name-only $Ref)
$actual = @(git -C $work ls-files)
if (-not $expected -or (Compare-Object $expected $actual)) {
    throw "The files to publish ($($actual.Count)) aren't the committed ones ($($expected.Count)). Nothing was pushed. Folder: $work"
}

if (-not (git -C $work status --porcelain)) {
    Write-Host 'Nothing changed since the last published source.'
    Remove-Item -Recurse -Force $work
    return
}

# Last check: the e-mail address the private commits use must not be in what goes out, nor in the new commit.
$personal = git -C $root config user.email
if ($personal) {
    $leak = git -C $work grep --cached -I -l -i -F $personal
    if ($leak) { throw "Your git e-mail address is in: $($leak -join ', '). Nothing was pushed. Folder: $work" }
}

git -C $work commit --quiet -m $Message
git -C $work show --stat --format='%h %an <%ae>%n%s%n' HEAD | Select-Object -Last 15

if ($Push) {
    git -C $work push origin HEAD:main
    if ($LASTEXITCODE -ne 0) { throw "git push failed. Folder: $work" }
    Remove-Item -Recurse -Force $work
    Write-Host 'Published to rocketman6196-create/frameculprit main.'
} else {
    Write-Host "Not pushed. Review the commit in $work, then run again with -Push."
}
