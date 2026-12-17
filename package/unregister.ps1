# Take back the package identity register.ps1 gave brim.exe. Brim keeps working,
# without access to notifications. Settings in %APPDATA%\Brim are untouched.
Get-AppxPackage -Name Brim | Remove-AppxPackage
"Unregistered Brim's package."
