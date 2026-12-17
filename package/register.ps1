# Give brim.exe a package identity so Windows shares notifications with it.
# Needs Developer Mode (Settings > System > For developers), since the package
# isn't signed. Run again after moving Brim; unregister.ps1 takes it away.
#   powershell -ExecutionPolicy Bypass -File package\register.ps1 [folder with brim.exe]
param([string]$Folder = (Join-Path $PSScriptRoot "..\target\release"))
$ErrorActionPreference = "Stop"
$Folder = (Resolve-Path $Folder).Path
if (-not (Test-Path (Join-Path $Folder "brim.exe"))) { throw "No brim.exe in $Folder" }
Get-AppxPackage -Name Brim | Remove-AppxPackage
Add-AppxPackage -Register (Join-Path $PSScriptRoot "AppxManifest.xml") -ExternalLocation $Folder
"Registered Brim for $Folder. Start Brim from there; Windows asks once to allow notification access."
