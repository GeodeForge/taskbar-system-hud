# Taskbar System HUD

**Small live meters on the Windows 11 taskbar: CPU, RAM, GPU and network, and those of up to sixteen other computers if you like.**

![The meters on a dark taskbar](assets/meters.png)

[Watch the animated tour](https://claude.ai/artifact/BRixzVouh7mbTPVRzq1RNJ) to see it move. It opens on claude.ai, and the computers and readings in it are made up.

It works like the dashboard of a car. The readings sit where you already look, and you do not have to open anything to see them. Each meter has its name and figure on the left and a small moving graph on the right. It is one small program written in Rust, with nothing else to install. A version for Linux keeps a log on a server or a desktop and shows its meters on a web page. The Windows meters can follow up to sixteen other computers, Windows or Linux: two or three beside your own on the taskbar, each on a tile with its name, and all of them in a panel.

A [GeodeForge](https://geodeforge.com) tool.

## Install

### From the Microsoft Store

Open [Taskbar System HUD in the Microsoft Store](https://apps.microsoft.com/detail/9N58RMBZDKN0) and choose Install, or search for the name in the Store app on your computer. The publisher is shown there as Geode Dev. Microsoft has tested and signed this copy, so Windows shows no notice about it, and the Store keeps it up to date. If you have turned automatic updates off there, a notice tells you when a newer version has been waiting for a few days; untick "Tell me when there is a new version" in the menu if you would rather not hear of it. It suits most people, and it is the one to choose where Smart App Control is on.

It is the same program at the same version as the download, with three differences. It starts with Windows only after you tick "Start with Windows" in its menu. It cannot add the Intel temperature service described further down, because the Store does not take a program that asks for administrator rights; it does show the reading once the service is there, and the service has a small download of its own. It also keeps its choices and its log in a place of its own, so it does not see those of the download, and Windows deletes both when you uninstall it.

Please use one copy or the other. If both are installed, only the one that was opened first shows its meters.

### From this page

1. Download the setup from the [Releases page](https://github.com/GeodeForge/taskbar-system-hud/releases/latest): `Taskbar-System-HUD-Setup.exe` for most computers, or `Taskbar-System-HUD-Setup-ARM64.exe` for one with an ARM processor, such as a Snapdragon laptop. If you are not sure, open Settings, then System, then About, and look at "System type".
2. Double-click it and choose Yes.
3. On many Intel laptops you are then asked whether to show the processor temperature as well. Choose Yes and approve the Windows prompt, or choose No and add it later from the meters' Temperature menu, which offers it while they show no processor temperature. You are not asked if MSI Afterburner is running and already gives the temperature.

The meters appear on the taskbar, and they will be there each time you sign in. There is nothing else to set up, and the meters themselves need no administrator approval. You will need 64-bit Windows 11.

Your browser may ask whether you want to keep the file, and Windows may show a blue notice that it protected your PC, because this copy is not signed and few people have downloaded it yet. If you are comfortable going ahead, select "More info" and then "Run anyway". If you would rather not run a program that you did not build, the source is here and the build is one command.

Some newer Windows 11 devices use a stricter protection called Smart App Control. Where it is on, Windows blocks unsigned programs such as this one and does not offer a way past the notice. We do not suggest that you turn it off for the sake of some meters. The copy in the Microsoft Store is signed, and it is the better choice there.

The download is installed for your Windows account only, in `%LOCALAPPDATA%\Programs\Taskbar System HUD`, and you will find them in the Start menu. If you would rather they did not start with Windows, right-click them and untick "Start with Windows". To move to a newer version, download it and open it in the same way; your choices and your log are kept, and a notice says once what is new. If you would like to hear of new versions, right-click the meters and tick "Tell me when there is a new version".

If you would like to look before you install, choose No. The meters open once from wherever the file is, and nothing is installed. You can still install them later from their own menu. If you would rather keep the program in a place of your own, please do not choose a new folder at the top of a drive. Windows usually lets every account on the computer change the files there, so another person could replace the program that you run.

## Your language

The menus and windows appear in Chinese (simplified), English, French, German, Japanese or Spanish, whichever comes first in the languages Windows uses for its own display; anything else is shown in English. There is no setting for it. The names on the taskbar, CPU, RAM, GPU and Net, stay as they are in every language.

The translations were made by machine and have not yet been checked by a native speaker, and the settings window says so in one line. If a word reads oddly in your language, we would be glad of a better one: post it in the forum named under "Tell us what you think", and quote the words as they appear. The Linux program's messages in a terminal are in English only. Its web page follows the language of your browser.

## What the meters show

Each meter shows its name over its figure, with a graph of the last half minute or so beside it. Numbers update once a second; the graphs move at about thirty frames a second. The line in a graph is the average, and the pale shade above it reaches the highest reading of each moment, as in the log window. Point at a meter for a note with the figures that do not fit on the taskbar; the one over CPU also says how long the computer has been running, how fast its disks are reading and writing, and whether updates or a restart are waiting. The program only counts updates, and never installs one.

CPU is the share of time your processor was busy. Task Manager also allows for changes in processor speed, so its figure can differ. The note gives the number of processes running. RAM is the memory in use; the note gives it in GB, out of the total.

GPU is the load on the graphics chip, and the note gives the graphics memory in use. On an NVIDIA card both come from the driver, for the first card only. On other chips they come from Windows. A chip with memory of its own is measured against that memory; a chip that borrows from RAM is measured against the share Windows allows it. A dash means there is no reading.

Temperatures appear beside the names where your device gives one that can be trusted. The GPU figure comes from the graphics driver; some graphics chips do not report one. The CPU figure can come from several places, described in the next section. Memory and network adapters have no figure.

The colour of a temperature tells you how far the chip is from its limit. It is blue while the chip is cool, green across the ordinary working range, and it turns towards red only in the last 20 degrees Celsius before the limit. For the graphics chip the limit is the one its driver reports. Where there is none, and for the processor, the program assumes a cautious 95 °C: blue up to about 45 °C, green from about 55 °C to 75 °C, and red near 92 °C. Red is a prompt to look and not proof of a fault, and the number is always shown beside the colour.

Right-click and open "Temperature" to choose °C, °F or neither; it begins with the unit your region uses.

Net is what is arriving and leaving at this moment, in bytes per second, with the download in blue and the upload in orange. It counts everything that passes through your network adapter, including copies to another machine in your own home. Its graph uses a compressed scale so that small traffic remains visible, and a line at half height is therefore far less than half the speed.

If you would rather have figures only, right-click the meters and untick "Show graphs". They then take about half the room, and the temperatures move into the notes.

## Processor temperature

Windows has no simple way for a program to ask how warm the processor is, so the meters look in four places and take the first that answers. You do not have to choose. If there is no figure, right-click the meters, open "Temperature" and choose "Get the CPU temperature".

1. Intel's own service, on many Intel laptops. It needs your approval once; see below.
2. AMD's graphics driver, on AMD processors with graphics built in. It needs nothing from you.
3. MSI Afterburner, if you already use it. It needs to be running, with "CPU temperature" turned on under Monitoring in its settings. The meters only read what it shares, and there is nothing to set up in them.
4. The hottest temperature zone that Windows reports, which is usually the processor or close to it. Some devices report a zone that never changes, so this figure stays hidden until it has been seen to move by three degrees Celsius.

Where none of them answers, there is no figure. That is most often a desktop computer without AMD graphics built in, and there Afterburner is the way to get one. Reading such a chip directly takes a driver with deep access to Windows, and we would rather not ask you to install one for the sake of a number.

### The Intel service

Many Intel laptops run a service from Intel called Dynamic Tuning, which already knows the temperature of the processor. Windows gives that reading to administrators only, so a small service of ours has to pass it on.

- If you use the download, the setup offers it to you, unless MSI Afterburner is already giving the temperature. The service has the advantage that nothing else needs to be running. You can also add it later: if there is no figure, right-click the meters, open "Temperature" and choose "Get the CPU temperature". The program must be in a folder that only you can change, as the installed one is. If it is not, it will say so and add nothing.
- If your meters come from the Microsoft Store, download `Taskbar-System-HUD-Temperature.exe` from the [Releases page](https://github.com/GeodeForge/taskbar-system-hud/releases/latest), open it and choose Yes. It is not signed, so Windows may show the notice described under "From this page", and Smart App Control blocks it where that is on.

Either way, Windows will ask for your approval once.

This adds a small Windows service named "Taskbar System HUD temperature". It is a copy of this program, kept in `C:\Program Files\Taskbar System HUD`, and it starts with Windows. Every two seconds, while the meters are showing a temperature, it asks Intel's service for the reading and writes one number where the meters can see it. It has no network code in use, accepts no commands from other programs, and adds no driver. If your device gives no reading, nothing is added.

To remove it, open "Temperature" and choose "Remove the Intel temperature service", or open the small download again. Uninstalling the meters that you downloaded offers to remove it too; uninstalling the Store copy does not. The service is shared by everyone who uses the computer, so leave it in place if somebody else still wants the reading. Moving to a newer version of the meters leaves the service as it was; to renew it, remove it and add it again. If you cannot remove it from the menu, open PowerShell as an administrator and run these three commands. Run them one at a time, with a few seconds after the first, because Windows needs a moment to stop the service.

```
sc.exe stop TaskbarSystemHudTemperature
sc.exe delete TaskbarSystemHudTemperature
Remove-Item -Recurse "$env:ProgramFiles\Taskbar System HUD"
```

## Choose your meters

Right-click the meters to turn CPU, RAM, GPU and Net on or off one at a time. At least one stays on, so that there is always something to click. Your choices are remembered.

In "Settings", the first line under "Computers" says where on the taskbar the meters go: "taskbar left", "taskbar center" or "taskbar right", just before the clock and the icons beside it. With the taskbar's own icons in the centre, left is the left edge and centre is just before the Start button. With the icons on the left, left is just after them and centre is the middle of the taskbar, or as near it as the icons allow. If the place you chose has no room, they go where there is some. The next line is this computer. Choose "taskbar graphs" to show its meters with their graphs, "small taskbar" to show them without graphs, "mini bars" to show them as a few small bars, or "panel only" to keep them off the taskbar altogether. The icon by the clock stays either way, and a click on it opens the panel.

### Mini bars

![Three computers as mini bars, one of them with the triangle that asks for a look](assets/mini-bars.png)

"mini bars" draws a computer as four small upright bars with the first eight letters of its name under them: CPU, RAM, GPU, then download and upload side by side. CPU and GPU take the colour of their temperature, from blue when cool to red near the limit, and are plain blue and orange when there is none. RAM is bronze, and download and upload are blue and orange, as in the log window. The last two share the compressed scale of the Net graph. A computer without a GPU reading has no GPU bar. Where two names begin alike, the last places go to the letters that tell them apart: homeserver1 and homeserver2 read homeser1 and homeser2. Point at the bars for the whole name and every figure. They show even when graphs are turned off, and in the room one computer takes with its graphs, several fit as mini bars.

## Click for the whole picture

Click the meters, or choose "Show all computers" from their menu, and a panel opens above them with the latest readings of every computer you have listed, including those you keep off the taskbar. It shows eight computers at a time; turn the wheel over it for the rest, or drag its top edge (its bottom edge, if your taskbar is at the top) to show more or fewer. Drag it anywhere else to move it. It always stays wholly on a screen, and it comes back onto one if a screen is unplugged. It closes when you press Esc or click somewhere else. Turn on "Keep open" at its top if you would like it to stay; it then stays where you put it. Under each computer's name is the space left on its fullest drive, in red when it runs low (see "Alerts"), or, in red after a warning sign, a disk that reports a problem or a RAID that is missing one. At the right are the speed of its disks, how long it has been running and updates or a restart that are waiting; anything else that needs a look comes first there, in red. On a screen too narrow for that part it is left out, and the red line under the name says how many things need a look.

## Alerts

When something needs a look, the icon by the clock gives a Windows notice. These are the causes:

- a computer in your list stops answering for five minutes
- a drive has less than 15% of its space left, or less than 15 GB, which a large Windows update can need. These are two warnings, and drives under 50 GB, such as a memory card, are spared the second unless you set an amount of your own. Choose "Drive limits" on the Alerts card to set both figures for each computer, and whether one is enough ("or") or both have to be true ("and"), which gives one warning; 0 leaves a figure out
- a disk reports a problem, no longer answers or has dropped out, or a RAID is missing a disk or has stopped
- a container on a Linux computer has failed, keeps restarting or calls itself unhealthy
- a temperature stays at the top of its scale for a minute and a half

The notice makes no sound, and Windows' own notification settings apply to it. A computer that is silent or hot is mentioned at most once an hour, and a disk, a RAID or a container once a day while the trouble lasts, or at once if it gets worse. A full drive is mentioned once, and again only if it had room in between. The program remembers this when it starts again. Trouble that was over for an hour and comes back counts as new. When several things happen at once they share a notice, and what does not fit follows in another ten seconds later. A computer that has not answered since the meters started is left alone, since it may simply be switched off.

Until you have had a look, a small gold triangle pulses on the icon by the clock, and over the name of the computer in question if you show it as mini bars. Click the notice or the icon to open the panel, and the triangle goes for the computers in view there; scroll to the others. It comes back when something new needs a look.

Alerts are on from the start; turn them off under "Alerts" in "Settings". They are set on each Windows computer for itself: that computer watches all the computers in its own list. A Linux computer can also send alerts of its own to your phone, as described further down.

The disk's health comes from Windows' own storage service. On Linux it takes an optional helper, also described further down.

## The icon by the clock

A small icon by the clock shows CPU, RAM and the GPU as tiny bars, and it stays there even when the taskbar has no room for the meters. Point at it for a note with the figures, click it for the panel, and right-click it for the same menu as the meters. Windows may first put a new icon under the ^ arrow by the clock. Drag it out onto the taskbar to keep it in view.

## Sharing the taskbar

The meters look for free space and take only that. At first, with centred icons, they sit at the left, after the Windows widgets button if you use it; with left-aligned icons they sit beside the notification area. "Where on the taskbar" in "Settings" moves them. As space runs short the graphs narrow, and then only the numbers remain. If there is no room at all the meters hide until there is some, and the icon by the clock keeps their menu within reach.

They appear on the main taskbar only.

## Top speed, if you want it

Net can also show a dotted line for the top download speed of your connection. This is off when you first run the program, because the only way to measure a connection is to use it. If you tick "Show top speed on Net", the program downloads 50 MB from Cloudflare's speed test service at speed.cloudflare.com when it starts and at the top of every hour; a start within the same hour uses the last result. That can reach about 1.2 GB in a day. If a check breaks off part way, the program waits for its next turn before it tries again. As with any download, Cloudflare sees your internet address.

You can choose how often it checks. Right-click the meters, open "Settings" and type a number of minutes or hours. The window shows how much data that can use in a full day, and the figure grows quickly: a check every ten minutes can use 7.2 GB, and a check every minute 72 GB. Once an hour is enough for most people.

The regular check is skipped when Windows marks the connection as metered. Windows does not always recognise a phone hotspot, so mark that network as metered yourself if its data is limited. A check that you start yourself runs on any connection and adds its own 50 MB. You start one when you choose "Measure top speed now", and also when you turn on the top speed line, or turn Net back on while that line is ticked.

The Linux version can run the same check. It is off there too, and is turned on in its settings file.

## Keep a log, if you want one

The meters show the last half minute and then forget it. If you would like to know what your computer was doing at three in the morning, or last Tuesday, the program can keep a log. It is off until you turn it on. Right-click the meters, open "Settings" and tick "Keep a log of the readings".

Every ten seconds the log takes one line of readings from the meters that you have on. For CPU, GPU and Net it keeps the average and the highest value of those ten seconds, so that a short peak is not lost. It also keeps the use of RAM and graphics memory, the number of processes, the temperatures if you show them, and the top speed. Uptime, disk speed, updates and containers are shown but not logged. The checks of the top speed are left out of the traffic, because they are the program's own.

The log records the names of your processor and graphics chip, and the connection that Net was reading: Wi-Fi, Ethernet or mobile, the network adapter, and the name of the network. For Wi-Fi that is normally the name you chose it by, as Windows lists it. A list of network names can show where a laptop has been, so you can untick "Record the name of the network" and the rest is kept without it. The log stays on your own computer. It is not encrypted, and anyone who can open your files can read it.

You decide how long each day is kept, in days, months or years, and what happens after that. The program can delete the day, or move it to an archive folder, where it stays for good or for one, two or five years, as you choose. While the archive holds anything, "Clear the archive" in the Logs card deletes all of it, after asking, since that cannot be undone. The archive needs no further squeezing, because every finished day is already packed as small as we could make it. On our laptop the readings came to about 40 KB for a full day, so a year is about 15 MB; we worked that out from one hour of use, and yours may differ. Each other computer you list adds up to about 35 KB a day, and the settings window shows the estimate. A log kept by an earlier version is read as it is, and today's file is brought up to the new layout the first time this version writes to it.

Save keeps the settings window open and greys itself until you change something again, so you can see that it was saved. Close then shuts the window. Hold Alt to see the underlined letters that reach each setting from the keyboard; the window says so at the bottom.

This version writes the log as 0.3.0 did, so you can go back to 0.3.0 and lose nothing. You can go back to 0.2.0 too, but it cannot read the days that 0.3.0 wrote. It sets the day in progress aside under a name ending in `.unread` rather than write over it, and starts that day afresh. Neither version shows a day that has been set aside, but it stays in the log folder until you delete it.

## Look at the log

Right-click the meters and choose "Show logs". A window opens with one graph for each meter and one for the temperatures, all on the same clock. It follows the light or dark setting of Windows and its accent colour.

![The graphs of the log window, drawn from made-up readings](assets/logs.png)

Turn the wheel to zoom in and out around the pointer, and drag to move through time. The buttons above the graphs do the same, and choose which meters to show. Point at a graph to read its values at that moment. The line is the average and the pale shade above it is the highest value. The CPU graph also shows the number of processes, on a scale of its own. In the Net graph a thin upright line marks the moment when another connection took over. With the keyboard, the arrow keys move and zoom, and Home and End go to the oldest and the newest reading.

To see the totals for a stretch of time, hold Shift and drag across the graphs. A strip under the dates gives the average and highest reading of each meter over that stretch, how much was downloaded and uploaded, and how much of the stretch the log covers. Hold Ctrl and Shift together to add more stretches, such as the same hour on several days, and the strip gives the totals for all of them together. Press Esc to clear them.

With other computers in your log, the list at the top has a tick box for each computer. Tick as many as you like; the graphs change as you tick. Each graph then draws each computer in its own colour, its second line dashed (the upload in the Net graph, the GPU's memory, the GPU's temperature), and the figures above the graph give each computer's value at the pointer under its name. Each computer's number of processes is its dashed line in the CPU graph, all on one scale, with the figure above the graph. A computer gives its number from 0.3.0 on; one with an older version, and readings logged before, have none. The shades of highest values and the top speed are left out while more than one computer is ticked, so the lines can be told apart. Where two computers' figures are alike, their lines lie on top of one another, and the window says so above the graphs. Picked stretches give each computer's totals in turn. The colours repeat after ten computers.

"Save as CSV" writes a plain file that any spreadsheet can open, with the computers ticked, in the order of the list: for the stretches you picked, or for everything in view if you picked none. Your log is yours, and you should not need our program to use it.

## Let an assistant read the log, if you want

You may like to ask an AI assistant on your computer why last night's work was slow. The program can give it a short report of the log: the average and highest use of CPU, RAM and GPU, the number of processes, the temperatures, the time that RAM was nearly full, and the gaps when nothing was logged. It works as a connector, by the Model Context Protocol. It is not connected to anything until you connect it yourself.

In Claude Code, one command in PowerShell adds it for your account:

```
claude mcp add --scope user taskbar-system-hud '--' "$env:LOCALAPPDATA\Programs\Taskbar System HUD\taskbar-system-hud.exe" --mcp
```

For the copy from the Microsoft Store, it is this one instead:

```
claude mcp add --scope user taskbar-system-hud '--' "$env:LOCALAPPDATA\Microsoft\WindowsApps\taskbar-system-hud.exe" --mcp
```

The assistant can ask for one computer alone, by the name the report gives it, such as "nas" or "raspberrypi (2)", or "this computer". From a command line the same is `--report --computer nas`.

Other assistants ask for a command and its arguments: the command is the program at the address above that fits your copy, and the argument is `--mcp`. You can then ask in plain words, for example "what did my computer do between nine and noon?" The report the connector gives is in English whatever your language, because assistants read it best that way.

The connector can read the log and nothing else. It cannot change your settings, and it opens no network connection. It leaves out the name of the network, because that can show where a computer stands, and the network speeds. Please keep in mind that an assistant usually sends what it reads to the company that runs it, so those figures would leave your computer by that road. If you update or remove the meters, the connector closes; restart your assistant to bring it back.

The same report is there for your own scripts, in your language where the console can show its letters, and in English where it cannot. It does not show by itself in a console window, so pass it on with a pipe, as here:

```
& "$env:LOCALAPPDATA\Programs\Taskbar System HUD\taskbar-system-hud.exe" --report --hours 24 | Out-String
```

For a file, write `| Out-File report.txt` in place of `| Out-String`; a plain `>` leaves an empty file in PowerShell. In place of `--hours 24` you can write `--from "2026-12-17 09:00" --to "2026-12-17 18:00"`, in your local time.

## Taskbar System HUD for Linux

The Linux version has no taskbar of its own. It is a small background program for a server, a NAS or a desktop that keeps the same log, gives the same report and connector, and can show its meters on a web page. It reads CPU, RAM, network use and the processor's temperature from the system itself. For the graphics chip it reads AMD cards and Intel built-in graphics from the system, and NVIDIA cards through NVIDIA's own `nvidia-smi` where that is installed; a computer with none of these shows no GPU meter. It needs a 64-bit Intel or AMD processor and, to run as a service, systemd, which most current distributions use.

Download `taskbar-system-hud-linux-x64` from the Releases page, and run these two commands in the folder you saved it to:

```
chmod +x taskbar-system-hud-linux-x64
sudo ./taskbar-system-hud-linux-x64 --install
```

This copies the program to `/usr/local/bin/taskbar-system-hud`, adds a system account of its own with no rights beyond its folder, and starts it as a service with the computer. Run the same two commands with a newer file to update it in place. The log is on from the start and is kept for a year. Its settings are in `/var/lib/taskbar-system-hud/settings.conf`, a plain text file that explains each line; change it with `sudo` and any text editor, and the program reads it again within a minute. `taskbar-system-hud --report --hours 24` gives the report, and `taskbar-system-hud --mcp` is the connector, as on Windows.

To remove it, run `sudo taskbar-system-hud --uninstall`. The log is kept unless you add `--delete-logs`, which removes the log and the program's account as well.

### The web page

To see the meters in a browser, put an address and port of that computer after `WebAddress` in the settings, such as `100.64.0.5:8770`. The page shows the live meters and the log, from the last ten minutes to the last year, and it can change nothing. It has no password and its traffic is not encrypted, so give an address that only your own devices can reach. A private network such as Tailscale is a good fit, because it reaches only your own devices and encrypts what passes between them. Please do not give an address that the internet can reach.

Under the computer's name the page also gives its uptime, the speed of its disks, the updates that are waiting and whether a restart is, and in red what needs a look. The updates are those that `apt`, `dnf` or `pacman` already knows of; it looks every hour, so the count can be an hour behind your system's own last check. With another package manager, such as `zypper`, or a NAS maker's own system, there is none. A restart counts as waiting when the system says so, or when a newer kernel was installed since the last start. The program never installs or fetches an update. The state of a RAID made with Linux's own `md`, or of a ZFS pool, is read without any extra rights.

### Top speed on Linux

Write `ShowTopSpeed = 1` in the settings to have the program check the top download speed as the Windows one does, with the same 50 MB from Cloudflare each time. `SpeedCheckMinutes` says how often, 60 unless you change it. The page then shows the figure and a dotted line, and so does the taskbar of a Windows computer that lists this one. It needs the program `curl`. It is skipped on a connection that NetworkManager marks as metered; a system without NetworkManager, as many servers are, has no such mark, so leave the check off there if your data is limited.

### Disk health and containers

The main program runs under an account that can do very little, so it can ask neither a disk how healthy it is nor Docker which containers have failed. Both need administrator rights. If you want them, add the helper:

```
sudo taskbar-system-hud --helper disks,containers
```

Name only `disks` or only `containers` if you want one of the two, and `none` to take the helper away. It is a second small service, kept apart because it does have those rights: access to Docker's socket is as good as being the administrator. It has no network, takes no requests, and writes what it finds to one small file that the main program reads. Every half hour it asks each disk through `smartctl`, which is in the package `smartmontools`, and it leaves a sleeping disk asleep. A disk that answered before and is now awake but silent twice in a row is a warning, and so is a built-in one that the system no longer has; after you take a disk out on purpose, run `sudo systemctl restart taskbar-system-hud-helper`. The page names each disk whose health cannot be read, and says when the helper has stopped. Every half minute it asks Docker, or Podman where the administrator runs it, for the list of containers. Containers that run as they should are not shown or shared. One that you stopped, or that ended as it should, is listed as stopped. One that failed, that Docker could not start, that keeps restarting or calls itself unhealthy needs a look. For Podman, turn its socket on with `sudo systemctl enable --now podman.socket`; its list does not say which containers are unhealthy, and those that an ordinary account runs are not seen.

### Alerts on your phone

The Linux version can send a line to your phone when something on that computer needs a look: a drive below 15% or 15 GB (`DriveAlertPercent`, `DriveAlertGB` and `DriveAlertBoth` in the settings change that; add the lines if your settings file is older), a disk or RAID in trouble, a container that failed, or a processor or graphics chip that stays near 95 °C for a minute and a half. It uses [ntfy](https://ntfy.sh), a free program that you can run on a server of your own, with an app for the phone. Put the address of your ntfy server and a channel name that you make up in the settings, follow the same channel in the app, and send yourself a test:

```
AlertAddress = http://100.64.0.5:8090/hud-x7k2m9
```

```
taskbar-system-hud --test-alert
```

This is off until you give an address. If your server asks for an access token, write it after `AlertToken`; others with an account on that computer can read the file. With an address that begins with `http://` the line is not encrypted, so keep to your own network or Tailscale; one that begins with `https://` goes through `curl`. Anyone who knows the address and channel of an open server can read what is sent there, so choose a name that is hard to guess, above all on ntfy's public server.

If the server cannot be reached, the program tries again every minute for six hours, and after that it sends the news afresh if the trouble still stands. A computer that is down cannot say so itself. The Windows meters that list it will, after five minutes. The Windows version does not send alerts to a phone.

## Other computers on your taskbar

The Windows meters can show the CPU, RAM, GPU and Net of up to sixteen other computers. A taskbar has room for two or three beside your own; mark the rest "panel only", and they are a click away. Each one shares its meters at an address of its own. A Linux computer does that with its web page, as described above. A Windows computer does it from "Settings": type an address of that computer and a port under "Share these meters", such as `100.64.0.5:8770`, and choose Save. Windows may ask whether to allow the program on your network. If the address cannot be used, the window says why.

Then, on the computer where you want to see them, right-click the meters, open "Settings", and type each address under "Computers". The list shows three at a time under this computer's own line; turn the wheel over it, or use the up and down arrow keys in an address box, to reach the rest. Beside each one, choose how it is shown. "taskbar graphs" puts it on the taskbar with its graphs, which it keeps as long as there is room. "small taskbar" puts it there without graphs. "mini bars" puts it there as a few small bars. "panel only" keeps it off the taskbar and shows it only in the panel. On the taskbar each computer sits on a tile of its own, with its name on the left; mini bars have no tile, and their name is under them. If the tiles do not fit, the computers are shown without them before any is left off, and then those marked "small taskbar" give way, then the others one at a time from the last in the list. A computer that is turned off or stops answering leaves the taskbar after half a minute, and comes back as soon as it answers. Any computer left off the taskbar is still in the panel. A computer that has not answered yet is called by its address until it does. Empty a box to remove that computer.

The meters ask each computer for its readings once a second. They send nothing about your own computer, and they ignore any proxy, because each address is meant to be one on your own network. Sharing has no password and its traffic is not encrypted, so the same advice holds as for the Linux web page: give an address that only your own devices can reach, such as one on Tailscale, and never one that the internet can reach.

### Wake a computer from sleep

When a computer in your list does not answer, the panel can offer a Wake button, which sends the usual wake signal ("Wake on LAN") to it. For that the meters need the computer's hardware address, and they learn it while the computer is awake. Where both are on the same local network, Windows finds it, unless the computer is listed by an IPv6 address. Otherwise let the other computer share it: turn on "Let them wake this computer from sleep" under "Share these meters" there, or write `ShareWake = 1` in the settings of the Linux version. It is off at first, because a hardware address tells one computer from every other.

The signal reaches only your local network, so it does not wake a computer that you reach through Tailscale from somewhere else. The computer must also allow it: look for "Wake on LAN" in its BIOS and in the settings of its network adapter. Many can be woken over a cable and not over Wi-Fi. The panel says that the signal was sent; whether it worked shows when the computer answers.

If you keep a log, it records the other computers' readings too, under the names they give. In the log window, tick the computers you want from the list at the top to see their graphs. If two computers give the same name, they are told apart by their place in the list, as in "raspberrypi (2)". The report and the connector include them as well.

## What has not been tested

We would rather tell you than have you find out. We have not yet tried the meters on a taskbar that another program has replaced or moved to a different edge. Several computers on the taskbar have been tried with two at a time, and four as mini bars; the log and its report have been tried with sixteen made-up computers, and the panel and the settings window not yet with more than three real ones. The settings window's layout for a screen stood upright has been checked in a picture, not yet on such a screen. The ARM version is built from the same code, and we have not yet run it on an ARM device, from the Store or from this page. We have installed, updated and restarted the Store copy on one laptop, and not yet uninstalled it. The triangle, the mini bars and the panel's new figures have been checked in pictures and with made-up computers as well as with a few real ones. The wake signal has been checked byte by byte, and not yet with a real sleeping computer. On Linux, disk health, ZFS pools and containers have been read on a NAS where all was well; a failing disk, a RAID in trouble and a failed container have been tried only with stand-ins, and Podman not at all. Phone alerts have been sent to a real ntfy server and read back from it, and not yet seen on a phone. The top speed check there has run on Ubuntu inside Windows, not yet on a server. Counting updates with `dnf` (above all the newer `dnf5`) and reading a real `md` RAID are untried too. The Linux version has run on a Debian NAS and on Ubuntu inside Windows, and its GPU reading has been seen on Intel built-in graphics, not yet on an AMD or NVIDIA card. The Intel temperature service has been added, used and removed from the menu on one laptop. The setup's offer to add it, and its small download, are new. The reading from MSI Afterburner has been seen on one Intel laptop, not yet on an AMD computer. The Intel service has not been tried on newer Intel models, across a restart of Windows, or with two people signed in at once, and we have not yet tried removing it by uninstalling the meters, or by hand. The log has been filled with made-up weeks and with real hours, and not yet with real months. If you try any of these, we would be glad to hear how it went.

## What it sends and what it keeps

With the top speed line off, no other computer listed, nothing shared and "Tell me when there is a new version" unticked, the Windows program makes no network connections. That line is in the meters' menu. Ticked, the download asks GitHub once a day for the number of the latest release, and sends nothing about you or your computer beyond what any visit to a page does; the Store copy, where it begins ticked, asks Windows' own Store instead. For a listed computer on your own local network it also has Windows look up the hardware address, and the wake signal goes out only when you press Wake. It has no account, and the download checks for a newer version only if you tick that line. The log, if you keep one, is in `%LOCALAPPDATA%\Taskbar System HUD\Logs`, and the program never sends it anywhere. The Store copy keeps its log and its choices in its own folder under `%LOCALAPPDATA%\Packages`, and Windows, not the program, looks after its updates, its Start menu entry and its place in the startup list. If you connect an assistant, the assistant gets the report described above. The program keeps your choices in the Windows registry under `HKEY_CURRENT_USER\Software\Taskbar System HUD`, including what it has already told you about and where its windows were, as numbers without names, and "Start with Windows" adds one entry named "Taskbar System HUD" to the usual startup list. Installing adds a Start menu shortcut and an entry in the list of installed apps. If you share your meters, the program answers at the address you gave, and only there, with this second's readings, the temperatures you show, the space on its fixed drives and their names (such as C:), what each disk says of its health and its model name, the speed of its disks, how long it has been running, how many updates are waiting and whether a restart is, whether a drive is below the limits you set, the top speed if you show it, the computer's name and the program's version, and nothing else; its hardware address is added only if you turn on "Let them wake this computer from sleep". Updates are counted from what Windows already knows, without going online. It keeps no web page and shares no log. The Intel temperature service, if you add it, keeps its latest reading under `HKEY_LOCAL_MACHINE\SOFTWARE\Taskbar System HUD`, which Windows clears at each restart.

The Linux program keeps its settings and its log in `/var/lib/taskbar-system-hud`. It answers on the network only for its web page, and only at the address you give. It reaches out only for what you turn on: the top speed check, to Cloudflare, and phone alerts, to the address you give, with the computer's name and what needs a look. The page and `/now` beside it give the readings, the name of the processor, the amount of memory, the space on each of its file systems, where each is mounted and whether it is below the limits you set (a ZFS pool counts as one, with the files of all its mounted datasets; a `/home` on a partition of its own is hidden from the service and is not among them), the state of its RAID, the speed of its disks, its uptime, how many updates are waiting and whether a restart is, the top speed if you show it, the computer's name, the kind of connection and the program's version, and nothing else. With the helper they add each disk's model and health, what the helper cannot see, and the names of the containers that are not running as they should. With `ShareWake` they add the hardware address. Waiting updates and the names of containers tell a stranger more than a processor figure does, which is one more reason to give an address that only your own devices can reach.

## What it costs to run

On the 16-thread laptop it was developed on, the program used about 0.2% of the processor and 31 MB of memory of its own, with the log on or off. The log window is a separate run of the program, and its 70 MB or so are given back when you close it. Windows does a little more work to draw the moving graphs, so the GPU meter may rest a few points above zero. The optional Intel temperature service takes about 13 MB more. Your own figures will depend on your device.

## Remove it

Open Settings, then Apps, then Installed apps. Find Taskbar System HUD and choose Uninstall. The program, its shortcut, its startup entry and your saved choices are all removed. If you have a log, you are asked whether to delete it as well; if you keep it, a later install can show it again. If the Intel temperature service is on the computer, Windows asks for your approval to remove it as well. If you decline, you can choose to remove the meters alone.

The Store copy is removed in the same place. Windows does it without a question about the log, and the log and your choices go with it.

If you chose not to install the meters, and you added the Intel temperature service, remove that first from the "Temperature" menu. Then untick "Start with Windows" if you had ticked it, close the meters and delete the file. Your saved choices are in the registry key named above, and the log is in the folder named above.

## Build it yourself

You will need [Rust](https://rustup.rs) with the Microsoft C++ build tools, on 64-bit Windows 11.

```
cargo build --release
cargo test
```

The finished program is `target\release\taskbar-system-hud.exe`. The download is the same program under a friendlier name. For an ARM computer, add the ARM64 build tools in the Visual Studio Installer, run `rustup target add aarch64-pc-windows-msvc`, and build with `--target aarch64-pc-windows-msvc`. The Linux program builds from the same source with `cargo build --release --target x86_64-unknown-linux-musl`.

## Tell us what you think

Ideas, questions, and what you like or miss are welcome in the GeodeForge forum on GitHub Discussions, https://github.com/GeodeForge/geodeforge/discussions, which all our products share. "Contact us", at the top right of the settings window, the log window and the Linux web page, opens it at the posts about these meters. If something does not work the way this page says, choose Problems there and fill in the short form: what you did, what you expected and what happened. An example helps. A better word in your own language is welcome too. Everything posted in the forum is public, so leave out anything private. A security problem should not go there; [SECURITY.md](SECURITY.md) explains how to report one privately.

## We invite you to double-check our work

The places to begin are `src/speed.rs`, which holds the only code in the Windows program that reaches the internet (`src/news.rs` uses it to ask GitHub about new versions, and asks the Store through Windows), `src/remote.rs`, which reads the other computers' readings, `src/share.rs` and `src/serve.rs`, which share yours, `src/log.rs` and `src/pack.rs`, which write the log and pack it, `src/connector.rs` and `src/report.rs`, which answer an assistant, `src/helper.rs`, which holds the work done with administrator rights, `src/own.rs`, which it uses to make sure that the file it works with is the running program and that nobody else can change it, `src/setup.rs`, which installs and removes the download, `src/store.rs`, which holds what is different in the Store copy, and `src/place.rs`, which decides where the meters may sit. For Linux, `src/linux/web.rs` answers the web page, `src/linux/speed.rs` and `src/linux/phone.rs` are what reaches out, `src/linux/helper.rs` is the helper with administrator rights, and `src/linux/setup.rs` installs the services. `src/wake.rs` sends the wake signal. If you find a fault or a claim here that does not hold, please tell us in the forum, or privately as SECURITY.md describes if it puts anyone at risk. An example helps.

## Licence

The code is under the [MIT licence](LICENSE). The names are covered in [TRADEMARKS.md](TRADEMARKS.md), and the work of others that the program includes is listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
