# Design

## Goal

Manage the Minecraft servers on one computer from one simple window. The app must work with servers that the user already has, and must not depend on how they were created.

## Parts

| Part | Contents |
| --- | --- |
| `crates/core` | Detection and management logic in Rust. It does not use Tauri. |
| `src-tauri` | The desktop app. It connects the core with the interface. |
| `src` | The interface, in Vue 3, TypeScript and Tailwind CSS. |

The core is separate so that another front end, such as a web page for a phone, can use it later.

The app opens no network port.

## Window

The app draws its own title bar, with its icon, its name and the three buttons of a window. The side panel and the bar are one surface, and the page is a sheet with a round corner over it.

- **The system still does the work.** On Windows, the bar is a caption for the system (`app-region`), so a drag, a double click, a finger and the menu of the right button work as in any window. On Linux, Tauri moves the window. On both, Tauri changes its size from the borders.
- **The menu of Windows 11 with the places for a window does not open from the button to maximize.** The page cannot tell Windows which button that is. The menu still opens with the Windows key and Z, and when the user drags the window to the top of the screen.
- **The bar also works with a question open.** Nothing out of an open dialog answers, so each dialog fills the window and has the bar too. The user can move the window to read something behind it, and a second X answers the question before the app closes.
- **The buttons do not take the focus**, as the ones of the system. The keyboard has Alt and F4, and the Windows key with the arrows.

## Detection

The app looks at the direct subfolders of the folder that the user chooses:

- A Compose file with a service that uses `itzg/minecraft-server` is a Docker server.
- A `server.properties` or `server.jar` file, with no Compose file, is a server without Docker.
- Any other folder is ignored.

A server with a file that cannot be read stays in the list, with the reason.

## New servers

The app creates a vanilla server without Docker, with a name, a version, the memory and the port. The game adds the other files and options when it starts for the first time.

- **The game comes from Mojang.** The app reads the list of versions, then the file of the version, and then downloads `server.jar`. Each step has the SHA-1 of the next one. It accepts only links of three sites of Mojang, and follows no redirect.
- **Every version that Mojang has for servers.** That is the releases from 1.2.5, and the test versions (snapshots) after 1.18.1. The user finds one by writing a part of its name. The snapshots are in a list of their own, because they can damage a world.
- **The app closes the Log4Shell hole.** From 1.7 to 1.18, with a message in the chat, a player can run programs on the computer of the server. Each time that the app starts such a server, it adds what [Mojang says](https://www.minecraft.net/en-us/article/important-message--security-vulnerability-java-edition): an option for Java from 1.17, and before that a file with other settings for the log. The app has the two files of Mojang inside, and writes the right one in the folder of the server if it is missing or different. Without it, the app does not start the server, because a damaged file leaves it without a log. The snapshots of those years are not in the list: Mojang does not say how to protect them.
- **With mods or plugins, the file is not for the app.** It would replace the settings that the loader has for the log. The app only says that the server has the hole, or that it does not know the version of a server that has already run. The option for Java changes nothing else, so every server without Docker that can have the hole gets it, also when the app does not know its version.
- **The user accepts the EULA with a checkbox.** The app never does it alone. Without it, the app can create the server but not start it.
- **Half a server is never in the list.** The app builds it in `.mcsm-new-server`, inside the folder of servers, and moves it to its name at the end. That move never replaces a file or a folder. After an error or a cancel, it deletes the temporary folder. When Windows shuts down, it cancels the creation and waits up to 4 seconds for that. With a dead connection, a forced end or a power cut, the folder can stay until the app creates another server, which deletes it first. It never follows a link there.
- **The name is the name of the folder**, with the rules of Windows on both systems, so that a server can move from one to the other. It cannot end in `!` either, and neither can any folder above it, because Java does not find the files of the game there. It is also the message of the server in the list of the game.
- **An empty folder says the version.** The game makes `versions/<version>` when it starts for the first time. The app makes it before, because it chooses the Java from the version. Before 1.18 there is no such folder, and nothing in the file of the game says its version. No two releases have a file of the same size, so the app has a table with them. A loader says the version in the name of its file, or keeps the file of Mojang next to its own.
- **The download goes on in another page or without the window.** The app does not close, update or change its folder meanwhile. If it has to close, it asks first and cancels the download.
- **Several servers can have the same port.** The app proposes a free one, and only says who uses another one.

Without a folder for the servers, the app offers to create `Minecraft Servers` in the folder of the user. It does not propose the documents, because OneDrive copies them to the internet and can hold the files of a world while the server writes them. If Minecraft is installed, `.minecraft/servers` is the other option.

## Delete a server

- **The folder goes to the trash of the system**, whole, so the user can take it back. The app never deletes a server for good. On Windows, the trash deletes what does not fit in it, so the app looks at its size first and refuses. On Linux, `gio` does it, and says before whether that disk has a trash.
- **The user writes the exact name**, as in GitHub. Until then, the button is off.
- **Only a server that is off.** Nobody can start it or begin a backup meanwhile, and the other servers go on as always. With Docker closed, the app does not know whether it is off, so it refuses.
- **The containers go first, and the volumes stay.** Before that, the app makes sure that the trash can take the folder. It reads the Compose file again, and refuses if it has more than one server or another of its containers is open, because all of them would go. It also refuses if the world is in a volume, or if a container has a volume without a name, because only that container can lead to it.
- **Nothing else goes with it.** If another server of the list is inside that folder, or has its world there, the app refuses.

## Status

The app checks the status of all servers every 2 seconds, and stops while its window is minimized. Several servers can share one port, so an open port does not tell which server is running.

A server from before 1.7 answers other questions, one until 1.3 and another one until 1.6, and neither says the names of the players. The app asks each version in its own way, because the wrong question fills the console of the server with errors.

Until 1.12, the game says that it has saved while another thread still writes the blocks. From 1.5, it says before it that they are written. Before 1.5 it never says it, so the app does not back up such a server while it runs: nobody could tell a good backup from a damaged one. Its automatic backup waits until the server closes.

| Server | How the app finds it |
| --- | --- |
| Without Docker | A Java process whose working folder is the folder of the server |
| With Docker | A container created from the Compose file in that folder, in the output of `docker ps` |

| Status | Meaning |
| --- | --- |
| Running | The server answers a [status request](https://minecraft.wiki/w/Java_Edition_protocol/Server_List_Ping), or Docker reports it as healthy. |
| Starting | The process exists but has not answered yet. |
| Stopped | There is no process, or Docker is closed. |
| Unknown | The app cannot find out, or a server that was running left three checks in a row without an answer. The app gives the reason. |

The app never shows a server as stopped when it cannot be sure. A Java process that hides its folder, or an error of Docker, makes the status unknown.

A server without Docker that has `enable-status=false` never answers, so the app shows it as running when its port opens. That can happen before the world loads.

## Time of a world

The game counts in `level.dat` how long the world has run, so the total also has the time from before the user had the app. It is the time of the game: a server that pauses without players, or that is too slow, counts less than the clock. The date when a server closed is the one of the last line of its log, and without a log, the one of the last save.

## Use of the computer

The app draws the CPU and the memory of a server in the last 10 minutes, the last hour or the last day, with the average and the highest value.

- **The core measures while the app is open**, also with the window minimized or closed. A server without Docker is measured every 5 seconds, which takes about 12 ms of one processor, and a container every minute. A server on the screen is measured more often.
- **The app keeps one line for each minute of the last day** in `usage.json`, in its own folder. It writes the file every 5 minutes and when it closes. A damaged file only loses the history.
- **Nothing measures while the app is closed.** That time is a gap in the chart. A separate service only for this would not be worth it.
- **Every minute counts the same in the average**, although the app measures more often while somebody looks.

- **The CPU is a part of the whole computer**, as in the Task Manager of Windows. The system only tells the time that a process has used since it started, so the app compares two checks.
- **The memory is the one that the system gives to Java.** Java rarely returns it, so a flat line near the limit is normal. The app knows the limit only of the servers that it started and of the containers.
- **Docker measures only the server on the screen**, because it needs one or two seconds for each container.

## Health of a server

The summary of a server starts with one sentence, such as "Doing well" or "Running slowly", and what the app knows is below it. If several things need attention, the most important one is the title. There is no score, because nobody could tell what a number means.

- **A server is slow if the game says so** twice in 10 minutes, or once if it was 10 seconds late or more. The game writes `Can't keep up!` in its log when it is two seconds late, at most once every 15 seconds. The app needs the whole message, because the chat and the name of a boat can have the same words. After a delay of more than a minute, the computer has slept, so it counts as one more, and not as a long one.
- **The first minute does not count**, because every server is late when players can begin to join. It starts with the line `Done`, and not with the process, because a large modpack needs minutes to load.
- **"Doing well" needs a proof of each thing**: the console, and a backup that the app has checked. The app reads the whole console only of the servers that it started. It reads the one of Docker or of another program only while its tab is open, so for those servers the title is "It is running". The same happens if `warn-on-overload` is off in `bukkit.yml`, because then the game never writes that line, and if the app could not read a file of the server.
- **A game that hangs can still answer**, because another part of it does that. It also stops writing in its log, so the card cannot see it until the watchdog of the game ends the server, after one minute by default.
- **Nothing warns about the memory.** The app sees what Java takes from the system, and not how much of it is free inside. That amount stays near the limit, or over it, also in a server that is doing well.
- **A checked backup is one that the user or the clock asked the app for.** The copy before a restore is not one of them, because it also keeps what is left of a damaged world. The card mentions a newer backup of another program, but nobody has checked it. It needs attention if the server was still open more than seven days after it. A closed world does not change, so that time does not count. With automatic backups on, its age is only a fact: they count minutes with players, so nobody has played.
- **A server that does not save by itself stays on the card**, also after the user has read the notice. The app looks at the same marker that it uses to repair it. Somebody can also write `save-off` by hand. In the servers that the app started, it sees that in the console, and it waits 10 minutes, because a program that copies the world does the same for a while.
- **A server that closed by itself is not doing well, although the app has started it again** and it runs without problems now. Otherwise, one that runs out of memory every night would look healthy in the morning. The card says when it closed, how many times in a row and why, and the side panel keeps its sign. Both go away when the user says that they know it, or stops or starts the server. A restart of a task does not hide them. The app remembers only the last failure, and only until it closes.
- **A stopped server has this card only if something is wrong with its last backup**, and never next to the reason why it closed by itself.

## Start and stop

Without Docker:

- **The app runs Java itself.** It does not use the scripts in the folder, because a script can wait for a key. It takes the file to start from Forge or NeoForge, or a `.jar` file.
- **The oldest Java that is enough.** Old mods fail with a newer Java. The user can choose another installed version, and the list says which one is recommended.
- **A short guide of options for Java.** Each option knows which versions of Java accept it. The guide does not add a second garbage collector if `user_jvm_args.txt` already has one, because Java does not start with two.
- **The app can download Java.** If no installed version is enough, it offers the JRE of Eclipse Temurin, checks its SHA-256 and keeps it in the folder of the app. It asks first.
- **The memory of the modpack counts.** The app reads `-Xmx` from `user_jvm_args.txt`, or from a script. The choice of the user wins, and the app does not change those files.
- **Nothing changes without a request.** The app writes its own `gestor.json` file in a server folder only when the user changes an option there.
- **One port for each server.** If another server uses the port, the user can stop that one or use another port for this start.
- **A stop waits for the server to save.** After three minutes, the app offers to end the process, and asks first.
- **A server from outside the app** can only be stopped through RCON.

The servers are children of the app. No way to close the app may end one without a save:

- **Closing the window leaves the app in the hidden icons**, also without servers. This is on by default, and the first time the app says where it goes.
- **The menu of the icon manages the servers.** It lists them with the color of their state: first the ones where something failed, with a note, and then the open ones. It starts, saves, backs up or stops each one, and asks before a stop. If a start needs an answer, such as another port, or Docker says no, the app opens its window.
- **The app does not end before the user can read what failed.** The window opens if a backup, a restore or an order to Docker fails while it is closed. An automatic backup that fails, or a server that closes by itself, waits in the menu, and the window opens only instead of the end of the app.
- **With that option off, the app asks** what to do with the servers that it started: stop them, or leave them open. In the second case the icon stays until they close. If the user closes the window again, the app saves, stops them and closes.
- **A page with something of its own only hides**, such as changes without saving, or a server that starts again when it has stopped. It closes when that ends. The app also waits in the hidden icons for a backup, a restore or Docker.
- **A task can need the user**, such as a restart whose server cannot start again. The window opens with the question, also if nobody is there to read it.
- **If the page has failed, it cannot ask.** After three seconds without a sign of it, the app goes to the hidden icons and the servers stay open.
- **Windows waits for the worlds** when it shuts down or the user signs out. The app stops its servers, and asks the other ones to save, because Docker opens its containers again later. Windows only gives time to an app with a visible window, so a window of one pixel waits out of the screen. Until the computer turns off or the user cancels it, no server and no backup can begin. On Linux, the system asks Java to end, and the game saves.
- **If the app fails, the servers continue**, but the app can no longer write in their console.

With Docker, the app runs `docker compose up --detach` and `docker compose stop` in the folder of the server. Before a stop it saves the world with `rcon-cli`, because the image waits only `STOP_DURATION` for the server, 60 seconds by default. The app gives Docker one hour, so Docker does not end the process on its own. These servers continue without the app, so the app does not ask about them when its window closes.

## Console

| Server | Where the text comes from | How a command arrives |
| --- | --- | --- |
| Started by the app | Its output | RCON if it is on, or its input |
| Started by another program | `logs/latest.log` | RCON, if it is on |
| With Docker | `docker logs` | `rcon-cli` inside the container |

The app keeps the last 2000 lines of each console. While the window is minimized it does not ask for them, and it shows them when the window opens again.

The commands of the user and their answers have their own panel. RCON and Docker give each answer on its own. The input of a server does not: its answer arrives in the log, between other lines. The app then takes what the main thread of the game writes in the next 1.5 seconds, and says that it is a guess. If RCON does not let the app in, the command goes through the input, and never through both.

A copy of a server can use the same port and password for its RCON. The app uses the RCON of a server that it started only if the port was free at that moment, and only after the server says in its log that it opened it. A command for one of them does not reach the other.

The log shows in another color the lines that the commands of the user write, such as `[Rcon] hello` after `say hello`. The game gives the same name to every program that uses RCON, so the app cannot tell its own lines from those of a script.

The log hides the two lines that the game writes for each RCON connection from this computer. A search finds them.

## When a server closes by itself

The summary of a server without Docker that the app started says why it closed, and what the user can do. The core finds the cause in the last report of `crash-reports` and in the end of the console, on this computer. It sends nothing to other services.

- **A guess looks like a guess.** The app is sure of a mod only when the error says that this mod, and no other, failed. A mod in `Suspected Mods` is a guess, and so is one that only has a class in the stack trace.
- **An old report never explains a new failure.** A report counts only if its date is between the start and the end of that run. A server can also go on after a report, so once it was ready, an old one needs an error in the console that closes the server.
- **The last error wins.** A server goes on after many errors. If the port does not open, that is the cause. If not, the app looks at the error of the report, and then at the error of the console after which the server closed. After the server was ready, what its start wrote does not count. An error that a server can survive, such as a plugin that does not load, is not a cause without another one, because the system can end Java at any moment.
- **A player cannot invent a cause.** The names of the animals and the commands of the players appear in the console and in the details of a report. So a text only counts at the start of an error, and the app does not believe the messages with the level `INFO` or `WARN`. The exceptions are two warnings of the start, such as the one of the port, because nobody can play yet.
- **A crash can look like a normal stop.** After an error in the game, the server saves its worlds and Java can end without an error code. The error `Encountered an unexpected exception` in the console tells them apart, also if the user presses the button to stop it after the crash.
- **The app says that changes can be missing** when the server was ready and the console does not have the last line of the final save.
- **The reason stays when the app starts the server again**, until the user knows it. The page then does not say when the world was last saved, because the server that runs now has saved it again.
- **The app does not change the mods.** It opens their folder, and shows the name of a file only if it is there. For a damaged world, it goes to the backups, which ask before a restore.
- **The text to ask for help loses too much rather than too little.** The app takes out the IP addresses, the name of the user in the paths, the values of options such as `password` or `token`, the keys of links, and the commands of the players. A version with four numbers stays only in the name of a `.jar` file and in the list of mods of the report. The chat and the names of the players stay, and the page says so.

## Options of the game

- **The app shows all the options** that `server.properties` has, because each version of the game has different ones. It explains the usual ones and shows the others with their name in the file. Changes that are not saved stay until the app closes. Any option with `password`, `secret` or `token` in its name never reaches the interface.
- **The text editor of the system opens the file** for the rest. It shows the passwords, so the app warns first.
- **Only for a closed server without Docker.** A running server writes its file again, and the Docker image creates it from the Compose file.
- **The app changes only those lines** and keeps the rest of the file as it is.
- **The lists of players change through commands** of the running server, because the server finds the identifier of each player. A button makes it read the whitelist again, for a file that somebody edited by hand.
- **The whitelist also changes while a server without Docker is closed.** The app then writes `whitelist.json` and `white-list` in `server.properties` itself. The operators and the banned players still need the server.
- **The game knows each player by an identifier**, so a name is not enough. The app looks for it in `usercache.json`, without the entries that are too old, and then asks Mojang.
- **A server without account check makes the identifier from the exact name**, and the app does the same. There, `ana` and `Ana` are two players.
- **Behind a proxy, such as Velocity or BungeeCord, a player must be added while the server runs.** That server has its account check off, but the proxy can give each player another identifier. The app cannot know it from the files, so the tab says it.
- **The app checks twice that the server is closed**, because the answer of Mojang can take seconds: before the request, and right before it writes the file. It also refuses the change during a backup, or if another server that uses the same folder is open. A damaged `whitelist.json` stays as it is.

## Options of a server with Docker

They are in the Compose file of the user, so the app shows the usual ones and changes them there. It takes their names from the [documentation of the image](https://docker-minecraft-server.readthedocs.io/en/latest/variables/).

- **Only the bytes of a value change.** The comments, the order and the ends of the lines stay as they are. A file that is written again from its data would lose them.
- **The app proves each change before it writes the file.** It reads the new text again, and it must be the same document except for that option.
- **It leaves to the user what it cannot change without risk**, and says which option it is: a value that is a variable or that another part of the file shares, a value in several lines, or an environment between braces. An option that is also in an `env_file` or in `compose.override.yaml` is not for the app either, because it does not know which value counts. The other options of the file still work.
- **It changes nothing if other files can have any option.** That is so with `extends`, `include`, a `<<` in the service, `COMPOSE_FILE` in `.env`, the options `LOAD_ENV_FROM_...`, or an `env_file` that the app cannot read. It also leaves a service that another one extends, because the change would reach both.
- **It says when another option can decide.** `MAX_MEMORY` and `INIT_MEMORY`, or `-Xmx`, `-Xms` and `-XX:MaxHeapSize` in `JVM_OPTS`, win over `MEMORY`. `WHITELIST` and `WHITELIST_FILE` turn the whitelist on. With `SKIP_SERVER_PROPERTIES`, or `OVERRIDE_SERVER_PROPERTIES` off, the image does not write `server.properties`, so the options that end there do nothing. It writes the ones of `CUSTOM_SERVER_PROPERTIES` after the others.
- **It saves a copy first**, next to the file, and never replaces one, because the user may have no other. The names are `compose.yaml.old`, `compose.yaml.old-2` and so on, and a text that already has a copy does not get another. If another program has changed the file since the app read it, the app does not write, and shows the new values.
- **The server must be off, and a change applies when it starts from the app.** The container takes its options when `docker compose up` creates it again. Docker can also open the old container by itself, such as when the computer starts, and that one goes on with the old options. With Docker closed the container cannot run, so a change is possible.
- **The app only shows the type and the version**, because a change can damage the world.
- **Only a fixed list of options leaves the core**, because the file can have passwords. The options for Java are in that list, and a user can write a password there, so the page says that they show in full.
- **An option that is not in the file shows what the server uses now**, from its `server.properties`. The image writes there only the options that it receives, so the other ones keep their value. If the app cannot read that file, the page shows what the image gives to a new server, and says so. The user can save any of them, also the value that is already there.
- **A plain number shows as Compose passes it.** `VERSION: 1.20` without quotes is the version 1.2.

## Icon of a server

`server-icon.png` is the picture of the server in the list of the game, and the app shows the same one. Without it, both show `icon.png` of the world, which the worlds of a single player have, and then the app shows the type of the server.

- **The interface makes the picture** from the part of an image that the user chooses, and writes a PNG file of 64 by 64, the only size that the game accepts. The core checks the size again before it writes the file.
- **The app never loses a picture that it did not make**, because the user may have no other copy. It signs its own files with the standard `Software` note of PNG, and copies any other one to `server-icon.old.png`, `server-icon.old-2.png` and so on before it changes the file.
- **The items of Minecraft come from the game on the computer.** They belong to Mojang, so the app does not contain them or download them. The core reads the newest `.jar` file in `.minecraft/versions`, with the names in the language of the app if the launcher has it, or in English. The interface draws a block as the inventory does.
- **The game reads the file when the server starts**, so the app says that a running server needs a restart.

## Home page

The app opens on a page with every server. The ones that are on come first, with their players and, without Docker, the time when they started. The others say when they closed and when their last backup was. A server that nobody can ask about, such as one with Docker while Docker is missing, goes with the others.

- **Each server has a banner.** The user chooses a landscape of Minecraft or their own image, and the part of it that they want, or a plain color. A banner with nothing is a transparent picture, so it has the gray of the theme. The app keeps it as `gestor-banner.png` in the folder of the server, next to `gestor.json`, so it moves with the server. The game does not use it.
- **The landscapes come from the game on the computer**, like the items. They are the ones behind its menu, and each version can bring others. The `.jar` files do not have them, so the core looks for them in `.minecraft/assets`.
- **Without a choice, the app gives a different landscape to each server**, always the same one while the servers and the versions of the game do not change. Without the game, the colors of the icon make the banner.
- **The page shows no hour for the next automatic backup.** Those backups count minutes with players, so nobody knows the hour.

## Order of the servers

The user puts the servers of the side panel in groups and in any order. The home page follows the same order.

- **Only the app knows the groups.** They are in its settings, with the folder of each server. Nothing moves on the disk.
- **A missing server keeps its place**, because its folder can come back, or the user can return to another folder of servers. A new server goes at the end, after the ones without a group.
- **A closed group does not hide a problem.** It shows a green dot if one of its servers is running, and the same warning sign as a server.
- **The app moves things with the pointer events of the page.** On Windows, Tauri takes the drag and drop of the browser for files. A finger scrolls the list, so on a touch screen the menu of each row moves a server to another group, and the order needs a mouse or a keyboard.
- **Everything works without a mouse.** Alt and the arrow keys move a server or a group. A server skips the closed groups, because it would disappear from under the focus.

## Players

- **The names come from the server.** The connected ones are in the answer to the status request, and the others are in `usercache.json`, which forgets a player after one month. The time of the last visit is the date of the file of the player in the world.
- **A player can hide from the server lists** with an option of the game. The answer to the status request then says `Anonymous Player`. It also leaves out names when there are more than 12 players, or when its option is off. When names are missing, the app runs `list uuids` through RCON or Docker, at most every 30 seconds. A server that the app started without RCON would write the answer in its console, so the app does not ask it.
- **The time of each player starts when the app first sees the name.** If the player was already inside, the app says "more than". A name can be missing in one check, and a server can fail to answer for some moments, and the time goes on. After three minutes without a look, such as with the computer asleep, the app no longer knows and says "more than" again. A restart begins again, but the app cannot see one of a container that happens between two looks.
- **An answer without a number of players is not an empty server.** The app then asks with `list` if it can, or says that the server does not tell. Some plugins write messages in the place of the names, so if one of them cannot be a name, or if there are more names than players, the app takes none.
- **The skins come from Mojang.** The core asks for them, because the interface cannot reach the internet. We do not use other web services for them, because they would receive the names of the players.
- **A server without account check invents the identifiers**, so the app looks for the skin by name. It can be the skin of another person with that name.
- **The hours of each player come from the statistics of the world**, so they also have the time from before the app. The game has changed the name of that count twice, and Minecraft 26.1 moved the files to `players/stats`. The names come from `usercache.json`, so a player who has not come for a month has no name. Two accounts with the same name count as one player.

## When people play

A table with the days of the week and the hours shows the average of players in the last 4 weeks. The data stays on this computer.

- **The app counts the players of each minute once**, in the checks of the status, also with the window minimized or closed. A server that is off has no players. A minute does not count if the app cannot know them: the server starts, does not answer or hides its players, or its Docker is closed. A later check of the same minute can still count.
- **A time without data is not a time without players.** Nothing measures while the app is closed, so an hour without players is gray, and one that the app never measured has a dashed border. Every cell says its data in words, and how many minutes the app measured if they are less than an hour.
- **The app keeps the last 840 measured hours**, which are 35 whole days, in `play-hours.json`, in its own folder, and writes it when it writes `usage.json`. The limit is a number and not an age, so a computer with a wrong date does not delete them, and the hours that are farthest from now leave first. If the app cannot read the file, such as while another program has it open, it does not write over it: it tries again at each save, and then joins the old hours with the new ones. It forgets a server when its folder does not exist and its last hour is more than 35 days old. The core counts hours since 1970, and the interface turns them into local time. Where the clock differs in half an hour, each hour of the core goes in two cells, half in each one.
- **The strongest green is the busiest hour** with half an hour of data or more, and it means at least one player.
- **The sentence above the table never says more than the data**, because the user can choose from it when to restart a server. It needs one whole day of data, from three different days, and it says when some hours do not have enough. The usual hours are the shortest part of the day with three quarters of the players. It must have 10 hours or less, all of them measured, with twice the players of the rest. An hour counts there only with data on 4 of the 7 days of the week. The best hour needs a quarter more players than any other one. Both need players on two different dates.

## Invite friends

A tab of the server has one card for each way to play: in the same home, with Hamachi, and through the router. Each card has the address for the friends, and few words. The app only says what to do. It does not open the port of the router by itself or send the game through another company.

- **The address in the home comes from a real card**, with a cable or Wi-Fi, that has a private address and a router in the same network. The adapters of a VPN, Docker or WSL do not count. With two networks, the page shows both, and first the one that is the way to the internet. A cable and Wi-Fi to the same router are one network. An address has the port only when that is not 25565, because the game adds that one.
- **A VPN changes the public address**, so the page asks to turn it off before the check. The app notices it because the way to the internet leaves by an adapter that a program made.
- **A server can listen at one address only**, because of `server-ip` or of the port in its Compose file. The page then shows only what works with that address, and says what to change. A server that listens only on this computer has no addresses, no check and no steps.
- **Only the internet can tell whether a server answers from outside.** From the same home, a router can answer in another way. The app asks two services, and only when the user presses the button, after the page has said who receives the address: `one.one.one.one`, of Cloudflare, tells the public address of the user, and `api.mcstatus.io` looks whether the server answers there.
- **A check that fails says nothing about the server.** The page tells apart a server that answers, one that does not, a service that failed and a computer without internet. With `enable-status=false` nobody can check the server, so the app asks nobody and says why.
- **Another server can answer at the public address**, because the router can send the port to another computer. The app compares the version, the message and the maximum of players with the ones that the server gives here. Only another version means another server, because a plugin can change the rest, and then the page says that it does not know.
- **Without IPv4, the public address is one of IPv6.** Only friends with IPv6 can use it. The steps for the router do not help, so the page hides them.
- **Opening the tab asks nothing more to the server.** The port comes from the check that the app already repeats, because one more without an answer can make a slow server look closed.
- **mcstatus.io repeats an answer for one minute.** The page says so, because the user opens the port and checks again at once.
- **Hamachi is for the friends who cannot touch the router.** Its card has a link to the site of Hamachi, and the app does not install it. When this computer has an address of Hamachi, in `25.0.0.0/8` and on the adapter of that name, the address takes the place of the link.
- **The interface never sends the address of a page.** The core has the list of the links, and the interface chooses one by its name. For the page of the router, the core looks for the router again. An error in the interface cannot open another page.
- **An open port is for everybody.** The card of the router warns when the whitelist is off, and when the server does not check the accounts of Minecraft. Without a danger, it says nothing. The warning is there too when the app does not know who can reach the address of the server. It reads the options as the game does: only `true`, also in capital letters, is true.
- **The page says what it does not know**, such as the port or the options in a volume of Docker, because the user does in the router what the page says.

## Backups

- **One method for all servers.** Backups are `.zip` files in the `backups` folder of the server. The app reads each one again in full before it reports success. It does not use the system `tar` command: on Windows, `tar.exe` 3.8.9 crashed on files that some mods create.
- **The server saves before the copy.** The app sends `save-off` and `save-all flush`, copies, and sends `save-on`, also after an error. If `save-on` fails, the app says so. Meanwhile, the console does not accept the commands that write the world, such as `save-all`. The app discards the backup if the server answers that it already saved by itself, because somebody else turned it on, or if no file of the world changes with `save-all`, because the server uses another world. A file with blocks that changes while the app reads it is read again. Without commands, such as in a server from outside the app without RCON, a backup needs a stopped server.
- **Nobody may open a closed server during a backup or a restore.** The app cannot prevent it, so it looks at the size and the date of each file of the world before and after a copy, and discards a backup if one has changed. A restore looks again at the files and at the servers right before it replaces the world.
- **With Docker closed, a backup is possible and a restore is not.** The container can start by itself when Docker opens. The app also discards the backup if Docker is open after the copy. A restore replaces the world, so there a container that starts would do more harm.
- **What is inside.** The three dimensions of the world, `config`, `defaultconfigs`, `datapacks`, `server.properties` and the lists of players. A restore replaces only the world.
- **A restore first saves the current world** in another backup, also if it is damaged. It extracts the new world next to the old one and then moves the folders, so a failure or a power cut does not leave a server without a world.
- **Automatic backups count minutes with players.** They need the app, with its window or in the hidden icons. The app deletes only its own automatic backups.
- **A failed backup is visible** in the window until the user reads it, also if a later automatic backup is good.
- **A volume of Docker is out of reach.** The app needs a folder of the computer in `/data`.

## Tasks of a server

A task restarts a server, writes a message in its chat or sends a command to its console, at the same hour of the days that the user chooses.

- **The tasks run only while the app is open**, with its window or in the hidden icons, and the app says so. It has no service of its own, and the task scheduler of the system would start a program that knows nothing about the servers of the app.
- **A task never runs late.** The app looks at the tasks in the loop that measures the servers, every 5 seconds. A task that nobody looked at for 5 minutes, because the computer slept or the app was closed, waits for its next day, and its row says so. If another program has `gestor.json` open at that moment, the app tries again during the same 5 minutes.
- **The hour is the one of the clock of the computer.** When the clock jumps over an hour in spring, the task runs at the next one that exists. An hour that happens twice in autumn runs once. The standard library has no local time, so the core uses the `time` crate, which Tauri already brings.
- **A restart never surprises the players.** It warns in the chat at the chosen minute and one minute before. If the computer slept at that moment, or a backup came after the warning, the app warns again and restarts a minute later. A new task also waits until nobody plays, for up to 3 hours. If the server does not say whether somebody plays, the app does as if somebody did.
- **A restart is a stop and a start of the user**, with the same port, but it lives in the core, because the window can be closed. It only applies to a server that is running, and it waits for a backup. Before the stop, the app checks that the server could start again: its file, its Java, the EULA and the Compose file. If the answer is still no after 5 minutes, it leaves the server on. While the server closes, its page says that it will start again. The user can cancel that there, and a stop or the end of the process cancels it too. If the start needs an answer, the window opens with the question.
- **The app can start again a server that closes by itself.** It is off by default. After an error, the game often closes as after `stop`, with the same exit code, so the app also looks for that error in the console. The app waits 10 seconds and tries up to 5 times in a row, 3 by default. A run of 30 minutes begins the count again, and so does a start of the user. It does nothing after a stop of the user, of a task, of the app or of the system, nor after the user ends the process. With Docker, the Compose file has its own option for that.
- **Nothing begins while the app or the computer closes.** The app does not end by itself while a server is about to start again. If the computer shuts down in the middle of a restart with Docker, `tasks.json` remembers it, and the app starts the server when it opens again. Docker would not do it, because an order stopped that container.

The tasks are in `gestor.json`, so they move with the folder of the server. Each part of the app reads that file again before it changes only its own part, and a task that only another version of the app understands stays there. How each task went is in `tasks.json`, in the folder of the app. When a task begins, that file already says that it was not done, in case the app does not reach its end.

## Updates of the app

The app looks for a new version on GitHub when it opens and once a day, and downloads it. The option is on by default.

- **It never closes a server to update.** The installer needs the app closed, and its servers would lose their console. With a server of the app open, a backup or a new server in progress, or changes without saving, the button waits and says why.
- **It installs a version alone only right after it opens**, in the first minute, on Windows and with nothing open. Later, the user is doing something, so the app shows a button. On Linux the system asks for the password, so there is only the button. The app asks once, with the window of the system: the way of the updater of Tauri goes on asking after a no, and ends in the terminal, where nobody looks.
- **It tries each version alone once.** If an installer fails, the old version stays, and it must not repeat that each time that it opens. The page says what went wrong, and the button tries again.
- **The new version goes over the old one**, without removing it first. The settings are in another folder.
- **Each installer has a signature**, also for its version number, so nobody can offer an old version as a new one. A job of its own signs them, so the programs that build the app never see the private key. That key is only in the secrets of the repository and with the maintainer. Without it, the installed apps could not update again.
- **A draft release reaches nobody.** The apps read the last release that is public.

## Theme, color and language

The user chooses the theme and the language, or leaves both to the system. The interface uses only the color names of `src/style.css`, and each theme gives them values. Text has a contrast of 4.5 or more in both themes and with each main color. The console and the preview of the message are always dark, as in the game.

- **The main color is a stone of the game**: amethyst, or another one that the user chooses. The grays take a little of it. The buttons have a little relief, and the border of all of them lights up under the pointer.
- **Green only says that something goes well**, such as a server that runs. It is not a color of the buttons, unless the user chooses emerald.
- **The stone in the title bar belongs to Mojang**, so the app does not contain it. It comes from the Minecraft on the computer. Without the game, or with a version from before that stone, its place is empty.

The settings live in the core. What another version of the app wrote in `settings.json` stays there, and a group that this one cannot read does not take the others with it. The page also keeps the last look in its own storage, only to paint the first frame with the right colors. The width of the side panel, and whether it is collapsed, live only there, because the core does not need them.

## Motion

The game runs on the same computer, so the interface moves only when something changes. The only animations without an end are the ones of a server that starts or stops, and the ones of a backup. They use `transform` and `opacity`, and they follow the option of the system that reduces the motion.

A slow computer can do without three things, each one with its own option: the motion, the blur with the shadows, and the graphics card. The last one is only for Windows, where the browser inside the app takes it as an argument. All the windows of a run share that browser, so a change waits until the app opens again.

## Not decided

A version for the terminal, without a window, would need a separate process that keeps the servers of the app.

## Lessons from earlier scripts

- Test backups with a real modded server. A simulated world did not show the `tar` failure.
- Turn automatic saving on again when a backup fails.
- Skip `session.lock`. The running server locks it.
- The GraalVM variant of Java 21 made the Forge 1.20.1 installer fail in Docker with a checksum error.
- Before a start, check that the port is free and that there is enough memory.
