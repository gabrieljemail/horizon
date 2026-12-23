# Deploying Pincel-Horizon (Windows x64)

## Make a package
    .\deploy\package.ps1 -JavaHome "C:\path\to\jdk-25"

This builds, then writes `client\`, `server\`, `manifest.json` and `deploy.ps1`
into `..\Sunray`.

## Install or update
    .\deploy.ps1 -Role client -Target C:\Games\Pincel-Horizon
    .\deploy.ps1 -Role server -Target \\myserver\share\pincel-horizon

Run the same command again to update. Add `-Rollback` to undo the last update.
Edited `pincel-ui` files are kept.

## First run
Game files are not included. On each machine:

    .\Prepare.ps1 -ServerJar C:\path\to\26.4.1-server.jar

Client: `Play.cmd`. Server: `Server.cmd init`, then `Server.cmd run`.

This server is Horizon's own and serves 26.4.1. It is not Paper and runs no
Bukkit plugins. To join a Paper 26.3 server, use the client:
`Play.cmd --server host:port`.
