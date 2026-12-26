param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [string]$ReleaseDirectory = 'src-tauri/target/release'
)

$ErrorActionPreference = 'Stop'
$app = Get-Item -LiteralPath (Join-Path $ReleaseDirectory 'kairix-pimp.exe')
$nsis = Get-Item -LiteralPath (Join-Path $ReleaseDirectory "bundle/nsis/Kairix PIMP_${Version}_x64-setup.exe")
$msi = Get-Item -LiteralPath (Join-Path $ReleaseDirectory "bundle/msi/Kairix PIMP_${Version}_x64_en-US.msi")
foreach ($file in @($app, $nsis, $msi)) {
    # Cargo can hard-link the application from its release dependency directory.
    if ($file -isnot [System.IO.FileInfo] -or $file.Length -eq 0 -or
        ($file.Attributes -band [System.IO.FileAttributes]::ReparsePoint)) {
        throw "Expected a nonempty regular file for $($file.Name)."
    }
}

foreach ($file in @($app, $nsis)) {
    $identity = $file.VersionInfo
    if ($identity.ProductName -cne 'Kairix PIMP' -or $identity.ProductVersion -cne $Version) {
        throw "Unexpected product or version inside $($file.Name)."
    }
}

# Read the Windows Installer database without running the package.
$installer = New-Object -ComObject WindowsInstaller.Installer
$database = $installer.OpenDatabase($msi.FullName, 0)
$view = $database.OpenView("SELECT Property, Value FROM Property WHERE Property='ProductName' OR Property='ProductVersion'")
$properties = @{}
try {
    $view.Execute()
    while ($row = $view.Fetch()) {
        $properties[$row.StringData(1)] = $row.StringData(2)
    }
} finally {
    $view.Close()
}
if ($properties.ProductName -cne 'Kairix PIMP' -or $properties.ProductVersion -cne $Version) {
    throw "Unexpected product or version inside $($msi.Name)."
}

# Return only the exact files checked above, even in a reused build directory.
[pscustomobject]@{ Nsis = $nsis; Msi = $msi }
