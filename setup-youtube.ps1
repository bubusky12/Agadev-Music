# Downloads yt-dlp and Deno from their official GitHub releases into the app's folder
# and checks SHA-256. Run again at any time to update them.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$target = $PSScriptRoot
# When run from the source tree, install next to the built program.
if (-not (Test-Path "$target\agadev-music.exe") -and (Test-Path "$target\target\release\agadev-music.exe")) {
    $target = "$target\target\release"
}
$temp = Join-Path ([IO.Path]::GetTempPath()) ("agadev-setup-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $temp | Out-Null

function Get-Verified($url, $sumUrl, $name) {
    Write-Host "Mengunduh $name ..."
    Invoke-WebRequest -UseBasicParsing $url -OutFile "$temp\$name"
    Invoke-WebRequest -UseBasicParsing $sumUrl -OutFile "$temp\$name.sums"
    $hash = (Get-FileHash "$temp\$name" -Algorithm SHA256).Hash
    if (-not (Select-String -Path "$temp\$name.sums" -Pattern $hash -Quiet)) {
        throw "Checksum $name tidak cocok. Tidak dipasang."
    }
}

try {
    $yt = 'https://github.com/yt-dlp/yt-dlp/releases/latest/download'
    Get-Verified "$yt/yt-dlp.exe" "$yt/SHA2-256SUMS" 'yt-dlp.exe'
    $deno = 'https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip'
    Get-Verified $deno "$deno.sha256sum" 'deno.zip'
    Expand-Archive "$temp\deno.zip" -DestinationPath $temp
    Copy-Item "$temp\yt-dlp.exe", "$temp\deno.exe" -Destination $target -Force
    Write-Host "Selesai. yt-dlp.exe dan deno.exe ada di $target"
}
finally {
    Remove-Item $temp -Recurse -Force -ErrorAction SilentlyContinue
}
