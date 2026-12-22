[CmdletBinding()]
param(
    [string]$PackagePath = '',
    [string]$ExternalLocation = '',
    [switch]$Unregister
)

$ErrorActionPreference = 'Stop'
$packageName = 'NobodyNot543.Norbanner'

try {
    if ($Unregister) {
        $packages = @(Get-AppxPackage -Name $packageName -ErrorAction SilentlyContinue)
        foreach ($package in $packages) {
            Remove-AppxPackage -Package $package.PackageFullName -ErrorAction Stop
            Write-Host "Removed Norbanner package identity: $($package.PackageFullName)"
        }
        exit 0
    }

    if ([string]::IsNullOrWhiteSpace($PackagePath) -or [string]::IsNullOrWhiteSpace($ExternalLocation)) {
        throw 'PackagePath and ExternalLocation are required when registering identity.'
    }

    $packageFile = (Resolve-Path -LiteralPath $PackagePath -ErrorAction Stop).Path
    $externalDirectory = (Resolve-Path -LiteralPath $ExternalLocation -ErrorAction Stop).Path
    if ([IO.Path]::GetFileName($packageFile) -ne 'Norbanner.Identity.msix') {
        throw 'Unexpected sparse package filename.'
    }

    Add-AppxPackage -Path $packageFile -ExternalLocation $externalDirectory -ForceUpdateFromAnyVersion -ErrorAction Stop
    Write-Host "Registered Norbanner package identity at $externalDirectory"
    exit 0
} catch {
    [Console]::Error.WriteLine("Norbanner package identity registration failed: $($_.Exception.Message)")
    exit 1
}
