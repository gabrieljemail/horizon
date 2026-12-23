# Makes the server's game files from your own copy of Minecraft. Needs JDK 25,
# Minecraft 26.4.1 installed in the official launcher, and its server.jar. Or
# copy a .local folder already prepared on another computer here instead.
param(
    [Parameter(Mandatory)][string]$ServerJar,
    [string]$MinecraftDir = "$env:APPDATA\.minecraft"
)
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot\horizon-prepare.exe" --prepare --complete --root $PSScriptRoot `
    --server-jar (Resolve-Path $ServerJar).Path --minecraft-dir $MinecraftDir
exit $LASTEXITCODE
