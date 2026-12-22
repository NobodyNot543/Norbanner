[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateNotNullOrEmpty()][string]$Publisher,
    [Parameter(Mandatory)][ValidatePattern('\A(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)\z')][string]$Version,
    [Parameter(Mandatory)][ValidateNotNullOrEmpty()][string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
if ($Publisher -match '[\r\n]' -or $Publisher.Length -gt 512) {
    throw 'The package Publisher must be a single-line certificate subject.'
}

$root = Split-Path -Parent $PSScriptRoot
$sourceLogo = Join-Path $root 'assets/brand/norbanner-1024.png'
if (-not (Test-Path -LiteralPath $sourceLogo)) {
    throw "Norbanner package logo was not found: $sourceLogo"
}

$identityDir = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $identityDir) {
    Remove-Item -LiteralPath $identityDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $identityDir | Out-Null

$assetsDir = Join-Path $identityDir 'Assets'
New-Item -ItemType Directory -Force -Path $assetsDir | Out-Null
Copy-Item -LiteralPath $sourceLogo -Destination (Join-Path $assetsDir 'StoreLogo.png') -Force
Copy-Item -LiteralPath $sourceLogo -Destination (Join-Path $assetsDir 'Square150x150Logo.png') -Force
Copy-Item -LiteralPath $sourceLogo -Destination (Join-Path $assetsDir 'Square44x44Logo.png') -Force

$packageVersion = "$Version.0"
$escapedPublisher = [Security.SecurityElement]::Escape($Publisher)
$manifest = @"
<?xml version="1.0" encoding="UTF-8"?>
<Package
  xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap3="http://schemas.microsoft.com/appx/manifest/uap/windows10/3"
  xmlns:uap6="http://schemas.microsoft.com/appx/manifest/uap/windows10/6"
  xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
  xmlns:uap11="http://schemas.microsoft.com/appx/manifest/uap/windows10/11"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap3 uap6 uap10 uap11 rescap">
  <Identity Name="NobodyNot543.Norbanner" Publisher="$escapedPublisher" Version="$packageVersion" ProcessorArchitecture="neutral" />
  <Properties>
    <DisplayName>Norbanner</DisplayName>
    <PublisherDisplayName>Norbanner</PublisherDisplayName>
    <Description>Norbanner Windows desktop shell</Description>
    <Logo>Assets\StoreLogo.png</Logo>
    <uap10:AllowExternalContent>true</uap10:AllowExternalContent>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.19041.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Resources>
    <Resource Language="en-us" />
  </Resources>
  <Applications>
    <Application Id="Norbanner" Executable="norbanner.exe" uap10:TrustLevel="mediumIL" uap10:RuntimeBehavior="win32App">
      <uap:VisualElements
        DisplayName="Norbanner"
        Description="Norbanner Windows desktop shell"
        BackgroundColor="transparent"
        Square150x150Logo="Assets\Square150x150Logo.png"
        Square44x44Logo="Assets\Square44x44Logo.png"
        AppListEntry="none" />
    </Application>
  </Applications>
  <Capabilities>
    <rescap:Capability Name="runFullTrust" />
    <rescap:Capability Name="unvirtualizedResources" />
    <uap3:Capability Name="userNotificationListener" />
    <uap6:Capability Name="graphicsCapture" />
    <!-- Older Windows 10 builds ignore this optional namespace; capture uses the system picker fallback. -->
    <uap11:Capability Name="graphicsCaptureProgrammatic" />
  </Capabilities>
</Package>
"@

$tempDirectory = Join-Path ([IO.Path]::GetTempPath()) "norbanner-sparse-$([guid]::NewGuid())"
New-Item -ItemType Directory -Force -Path $tempDirectory | Out-Null
try {
    $manifestPath = Join-Path $tempDirectory 'AppxManifest.xml'
    $packagePath = Join-Path $identityDir 'Norbanner.Identity.msix'
    Set-Content -LiteralPath $manifestPath -Value $manifest -Encoding UTF8

    $programFilesX86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
    $sdkRoot = Join-Path $programFilesX86 'Windows Kits\10\bin'
    if (-not (Test-Path -LiteralPath $sdkRoot)) {
        throw "Windows SDK was not found at $sdkRoot. Install the Windows 10/11 SDK to build the identity package."
    }

    $makeAppxCandidates = foreach ($directory in Get-ChildItem -LiteralPath $sdkRoot -Directory) {
        try {
            $sdkVersion = [version]$directory.Name
            $candidate = Join-Path $directory.FullName 'x64\MakeAppx.exe'
            if (Test-Path -LiteralPath $candidate) {
                [pscustomobject]@{ Version = $sdkVersion; Path = $candidate }
            }
        } catch {
            continue
        }
    }
    $makeAppx = ($makeAppxCandidates | Sort-Object Version -Descending | Select-Object -First 1).Path
    if (-not $makeAppx) {
        throw 'MakeAppx.exe was not found in the installed Windows SDK.'
    }

    & $makeAppx pack /d $tempDirectory /p $packagePath /o
    if ($LASTEXITCODE -ne 0) {
        throw "MakeAppx failed with exit code $LASTEXITCODE."
    }
    if (-not (Test-Path -LiteralPath $packagePath)) {
        throw 'MakeAppx completed without producing Norbanner.Identity.msix.'
    }
    Write-Host "Created sparse identity package: $packagePath"
} finally {
    if (Test-Path -LiteralPath $tempDirectory) {
        Remove-Item -LiteralPath $tempDirectory -Recurse -Force
    }
}
