# Security policy

## Supported versions

Security fixes go to the latest release. Update the app before you report a problem.

## Report a vulnerability

Do not open a public issue, pull request or discussion for a vulnerability.

1. Open the [private report form](https://github.com/Dalibex/mc-server-manager/security/advisories/new).
2. Describe the problem, the steps to reproduce it and what an attacker could do.
3. Leave out passwords, IP addresses and the data of other players.

Only the maintainer can read the report. The maintainer answers there, prepares a fix and then publishes the report.

## What the app can access

The app reads the folder that you choose. It also reads the folders where Java is usually installed, to find the versions that you have, and the `.minecraft` folder, to show the items of the game as icons and the stone of your main color. It saves its own settings, what each server used of the computer in the last day, how many people played in each hour of the last weeks and how its tasks went, only on this computer. When you start a server, it runs Java or `docker compose` in the folder of that server. It uses the RCON password in `server.properties`, only on this computer, to talk to a server that another program started and to read the answer of each command. When you change an option of a server with Docker, it writes it in the Compose file of that server, and keeps a copy of the file next to it. The window never receives the passwords of those files, with one exception: it shows in full the options for Java of a server with Docker, so a password that you write there is visible. If you ask for it, the app opens one of them in your text editor, which shows them. To show which servers are running, it lists the Java processes of the computer, runs `docker ps` and asks each running server for its status. If you create a server, the app writes its files in a new subfolder of the folder that you chose. If you delete one, it sends the folder of that server to the trash of the system, and removes its containers with `docker compose down`. It never deletes the volumes of Docker, or a folder for good. To show how to invite friends, it reads the addresses of this computer and of its router. If you ask for it, it opens the page of the router in your browser. It opens no network port. It connects to the internet in these cases:

- **You create a server.** The app asks Mojang for the versions of the game, at `piston-meta.mojang.com`, when you open that page. If you create the server, it reads the details of the version there and downloads the game from `piston-data.mojang.com` or `launcher.mojang.com`, and checks the SHA-1 of both files. It accepts no other address. Mojang receives the requests, and nothing about you or your servers. The app does not offer versions before 1.18.1, because they have the Log4Shell hole.
- **A server needs a Java that is not installed.** The app asks `api.adoptium.net` which one to use, and downloads it from GitHub if you accept. It checks the SHA-256 of the file.
- **You open the players of a server.** The app sends the name or the UUID of each player on the screen to Mojang, at `api.minecraftservices.com` and `sessionserver.mojang.com`, and downloads the skins from `textures.minecraft.net`. It keeps each skin on this computer and asks again after 24 hours. You can turn the skins off in the same tab.
- **You add a player to the whitelist of a stopped server.** If the server checks the accounts and does not remember that player, the app sends the name to Mojang, at `api.minecraftservices.com`, to find the identifier of the account.
- **A new version of the app.** When it opens and once a day, the app asks GitHub for the file `latest.json` of the last release, and downloads the installer if it is newer. It only accepts an installer with the signature of this project. GitHub receives the request, and nothing about you or your servers. You can turn it off in the settings of the app.
- **You check whether a server answers from outside.** Only when you press that button, the app asks Cloudflare, at `one.one.one.one`, for your public address, and asks `api.mcstatus.io` whether the server answers there. Both receive your public address, and the second one also the port. mcstatus.io then connects to your server and sees the same as the server list of the game, such as its message and its players. The app keeps nothing of this.

A mod or a server file is code from another person, and it runs with your permissions. The app does not check whether that code is safe.
