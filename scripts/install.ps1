# Installiert die neueste gebaute Windows-App fuer den angemeldeten Benutzer. Die offizielle App bleibt unberuehrt.
#   scripts\install.ps1                      neueste Ausgabe
#   scripts\install.ps1 -Release <ausgabe>   bestimmte Ausgabe, z. B. v2.6.6-p1a2b3c4
# Ohne Klon: irm https://raw.githubusercontent.com/fwgag/opencode-eigenbau-public/main/scripts/install.ps1 | iex
# Braucht nur Windows PowerShell 5.1 oder neuer. Die Datei enthaelt bewusst keine Umlaute.
param([string] $Release = '')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$repo = 'fwgag/opencode-eigenbau-public'
$name = 'OpenCode Eigenbau'
$asset = 'opencode-eigenbau-windows-x64.zip'
$exe = 'opencode-desktop.exe'
$app = Join-Path $env:LOCALAPPDATA "Programs\$name"
$state = Join-Path $env:LOCALAPPDATA 'opencode-eigenbau'
$stamp = Join-Path $state 'installed'
$headers = @{ 'User-Agent' = 'opencode-eigenbau-install'; 'Accept' = 'application/vnd.github+json' }
# Nur fuer automatische Laeufe: mit Anmeldung gilt eine hoehere Abfragegrenze.
if ($env:GH_TOKEN) { $headers['Authorization'] = "Bearer $env:GH_TOKEN" }

$url = if ($Release) { "https://api.github.com/repos/$repo/releases/tags/$Release" } else { "https://api.github.com/repos/$repo/releases/latest" }
$info = Invoke-RestMethod -Uri $url -Headers $headers
$Release = $info.tag_name
$zipUrl = ($info.assets | Where-Object { $_.name -eq $asset }).browser_download_url
$sumUrl = ($info.assets | Where-Object { $_.name -eq "$asset.sha256" }).browser_download_url
if (-not $zipUrl -or -not $sumUrl) { throw "Die Ausgabe $Release hat keine Windows-Datei." }

if ((Test-Path (Join-Path $app $exe)) -and (Test-Path $stamp) -and ((Get-Content $stamp -TotalCount 1) -eq $Release)) {
    Write-Host "$Release ist bereits installiert."
    return
}
$running = Get-Process | Where-Object { $_.Path -and $_.Path.StartsWith("$app\", [StringComparison]::OrdinalIgnoreCase) }
if ($running) { throw "$name ist noch offen. Bitte beenden und erneut starten." }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("opencode-eigenbau-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
$old = "$app.alt"
try {
    $zip = Join-Path $tmp $asset
    Invoke-WebRequest -Uri $zipUrl -OutFile $zip -UseBasicParsing
    $sum = Join-Path $tmp "$asset.sha256"
    Invoke-WebRequest -Uri $sumUrl -OutFile $sum -UseBasicParsing
    $expected = (Get-Content -LiteralPath $sum -TotalCount 1).Trim().Split()[0]
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash
    if ($actual -ne $expected) { throw "SHA-256 der geladenen Datei stimmt nicht: $actual statt $expected." }

    $new = Join-Path $tmp 'app'
    Expand-Archive -LiteralPath $zip -DestinationPath $new
    if (-not (Test-Path (Join-Path $new $exe))) { throw "In der Ausgabe fehlt $exe." }

    New-Item -ItemType Directory -Force -Path (Split-Path $app) | Out-Null
    if (Test-Path $old) { Remove-Item -Recurse -Force $old }
    if (Test-Path $app) { Move-Item -LiteralPath $app -Destination $old }
    try {
        Move-Item -LiteralPath $new -Destination $app
    } catch {
        if ((Test-Path $old) -and -not (Test-Path $app)) { Move-Item -LiteralPath $old -Destination $app }
        throw
    }
    if (Test-Path $old) { Remove-Item -Recurse -Force $old }

    New-Item -ItemType Directory -Force -Path $state | Out-Null
    Set-Content -LiteralPath $stamp -Value $Release -Encoding ASCII
    $link = Join-Path ([Environment]::GetFolderPath('Programs')) "$name.lnk"
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
    $shortcut.TargetPath = Join-Path $app $exe
    $shortcut.WorkingDirectory = $env:USERPROFILE
    $shortcut.Description = $name
    $shortcut.Save()
    Write-Host "$Release installiert: $app"
    Write-Host "Start ueber das Startmenue: $name"
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
