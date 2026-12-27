param(
	[Parameter(Mandatory)]
	[ValidateSet("x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc")]
	[string]$Target
)

$ErrorActionPreference = "Stop"
$arch = if ($Target -eq "x86_64-pc-windows-msvc") { "x64" } else { "arm64" }
$metadata = cargo metadata --locked --no-deps --format-version 1
if ($LASTEXITCODE) { throw "Could not read Cargo metadata" }
$package = ($metadata | ConvertFrom-Json).packages | Where-Object name -eq "picoforge"
if ($package.version -notmatch '^\d+\.\d+\.\d+$') {
	throw "Expected a stable PicoForge version, got '$($package.version)'"
}
$version = [version]$package.version
if ($version.Major -ge 65535 -or $version.Minor -gt 65535 -or $version.Build -gt 65535) {
	throw "Version $version exceeds the MSIX version limits"
}
$msixVersion = "$($version.Major + 1).$($version.Minor).$($version.Build).0"

$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
	Sort-Object { [version]$_.Directory.Parent.Name } |
	Select-Object -Last 1
if (!$makeappx) { throw "MakeAppx.exe was not found in the Windows SDK" }

$stage = "target/$Target/msix"
if (Test-Path -LiteralPath $stage) {
	Remove-Item -LiteralPath $stage -Recurse -Force
}
New-Item -ItemType Directory -Path "$stage/Assets" -Force | Out-Null
Copy-Item "target/$Target/release/picoforge.exe" $stage
foreach ($logo in "StoreLogo", "Square150x150Logo", "Square44x44Logo") {
	Copy-Item "static/appIcons/$logo.png" "$stage/Assets"
}
$manifest = Get-Content data/AppxManifest.xml -Raw
$manifest.Replace("@VERSION@", $msixVersion).Replace("@ARCH@", $arch) |
	Set-Content "$stage/AppxManifest.xml" -Encoding utf8

$output = "target/$Target/picoforge_${msixVersion}_${arch}.msix"
& $makeappx.FullName pack /o /d $stage /p $output
if ($LASTEXITCODE) { throw "MakeAppx failed for $Target" }
if ($env:GITHUB_OUTPUT) {
	"package=$output" >> $env:GITHUB_OUTPUT
}
