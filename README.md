# Taskbar System HUD

**Small live meters on the Windows 11 taskbar: CPU, RAM, GPU and network, and those of another computer if you like.**

![The meters on a dark taskbar](assets/meters.png)

It works like the dashboard of a car. The readings sit where you already look, and you do not have to open anything to see them. Each meter has its name and figure on the left and a small moving graph on the right. It is one small program written in Rust, with nothing else to install. A version for Linux keeps a log on a server or a desktop and shows its meters on a web page, and the Windows meters can show that computer beside your own.

A [GeodeForge](https://geodeforge.com) tool.

## Install

1. Download the setup from the [Releases page](https://github.com/GeodeForge/taskbar-system-hud/releases/latest): `Taskbar-System-HUD-Setup.exe` for most computers, or `Taskbar-System-HUD-Setup-ARM64.exe` for one with an ARM processor, such as a Snapdragon laptop. If you are not sure, open Settings, then System, then About, and look at "System type".
2. Double-click it and choose Yes.

The meters appear on the taskbar, and they will be there each time you sign in. There is nothing else to set up, and no administrator approval is needed. You will need 64-bit Windows 11.

Your browser may ask whether you want to keep the file, and Windows may show a blue notice that it protected your PC, because the program is not signed and few people have downloaded it yet. If you are comfortable going ahead, select "More info" and then "Run anyway". If you would rather not run a program that you did not build, the source is here and the build is one command.

Some newer Windows 11 devices use a stricter protection called Smart App Control. Where it is on, Windows blocks unsigned programs such as this one and does not offer a way past the notice. We do not suggest that you turn it off for the sake of some meters. We hope to offer a signed version, and it is better to wait for that.

The meters are installed for your Windows account only, in `%LOCALAPPDATA%\Programs\Taskbar System HUD`, and you will find them in the Start menu. If you would rather they did not start with Windows, right-click them and untick "Start with Windows". To move to a newer version, download it and open it in the same way; your choices and your log are kept.

If you would like to look before you install, choose No. The meters open once from wherever the file is, and nothing is installed. You can still install them later from their own menu. If you would rather keep the program in a place of your own, please do not choose a new folder at the top of a drive. Windows usually lets every account on the computer change the files there, so another person could replace the program that you run.

## Your language

The menus and windows appear in Chinese (simplified), English, French, German, Japanese or Spanish, whichever comes first in the languages Windows uses for its own display; anything else is shown in English. There is no setting for it. The names on the taskbar, CPU, RAM, GPU and Net, stay as they are in every language.

The translations were made by machine and have not yet been checked by a native speaker, and the settings window says so in one line. If a word reads oddly in your language, we would be glad of a better one: post it in the forum named under "Tell us what you think", and quote the words as they appear. The Linux program's messages in a terminal are in English only. Its web page follows the language of your browser.

## What the meters show

Each meter shows its name over its figure, with a graph of the last half minute or so beside it. Numbers update once a second; the graphs move at about thirty frames a second. The line in a graph is the average, and the pale shade above it reaches the highest reading of each moment, as in the log window. Point at a meter for a note with the figures that do not fit on the taskbar.

CPU is the share of time your processor was busy. Task Manager also allows for changes in processor speed, so its figure can differ. The note gives the number of processes running. RAM is the memory in use; the note gives it in GB, out of the total.

GPU is the load on the graphics chip, and the note gives the graphics memory in use. On an NVIDIA card both come from the driver, for the first card only. On other chips they come from Windows. A chip with memory of its own is measured against that memory; a chip that borrows from RAM is measured against the share Windows allows it. A dash means there is no reading.

Temperatures appear beside the names where your device gives one that can be trusted. The GPU figure comes from the graphics driver; some graphics chips do not report one. On AMD processors with graphics built in, the CPU figure comes from AMD's graphics driver and needs nothing from you. Otherwise it is the hottest temperature zone that Windows reports, which is usually the processor or close to it. Some devices report a zone that never changes, so the figure stays hidden until it has been seen to move by three degrees Celsius. On many Intel laptops there is a better source, described in the next section. Memory and network adapters have no figure.

The colour of a temperature tells you how far the chip is from its limit. It is blue while the chip is cool, green across the ordinary working range, and it turns towards red only in the last 20 degrees Celsius before the limit. For the graphics chip the limit is the one its driver reports. Where there is none, and for the processor, the program assumes a cautious 95 °C: blue up to about 45 °C, green from about 55 °C to 75 °C, and red near 92 °C. Red is a prompt to look and not proof of a fault, and the number is always shown beside the colour.

Right-click and open "Temperature" to choose °C, °F or neither; it begins with the unit your region uses.

Net is what is arriving and leaving at this moment, in bytes per second, with the download in blue and the upload in orange. It counts everything that passes through your network adapter, including copies to another machine in your own home. Its graph uses a compressed scale so that small traffic remains visible, and a line at half height is therefore far less than half the speed.

If you would rather have figures only, right-click the meters and untick "Show graphs". They then take about half the room, and the temperatures move into the notes.

## Intel processor temperature, if you want it

Many Intel laptops run a service from Intel called Dynamic Tuning, which already knows the temperature of the processor. Windows gives that reading to administrators only. If your device has the service, right-click the meters, open "Temperature" and choose "Intel CPU temperature". Windows will ask for your approval once. The program must be in a folder that only you can change, as the installed one is. If it is not, it will say so and add nothing.

This adds a small Windows service named "Taskbar System HUD temperature". It is a copy of this program, kept in `C:\Program Files\Taskbar System HUD`, and it starts with Windows. Every two seconds, while the meters are showing a temperature, it asks Intel's service for the reading and writes one number where the meters can see it. It has no network code in use, accepts no commands from other programs, and adds no driver. If your device gives no reading, nothing is added.

To remove it, choose the same menu item again. Uninstalling the meters offers to remove it too. The service is shared by everyone who uses the computer, so leave it in place if somebody else still wants the reading. Moving to a newer version of the meters leaves the service as it was; to renew it, remove it and add it again. If you cannot remove it from the menu, open PowerShell as an administrator and run these three commands. Run them one at a time, with a few seconds after the first, because Windows needs a moment to stop the service.

```
sc.exe stop TaskbarSystemHudTemperature
sc.exe delete TaskbarSystemHudTemperature
Remove-Item -Recurse "$env:ProgramFiles\Taskbar System HUD"
```

## Choose your meters

Right-click the meters to turn CPU, RAM, GPU and Net on or off one at a time. At least one stays on, so that there is always something to click. Your choices are remembered.

## Sharing the taskbar

The meters look for free space and take only that. With centred icons they sit on the left, after the Windows widgets button if you use it. With left-aligned icons they sit beside the notification area. As space runs short the graphs narrow, and then only the numbers remain. If there is no room at all the meters hide until there is some; open the program again and its menu will appear, so you can turn a meter off or close it.

They appear on the main taskbar only.

## Top speed, if you want it

Net can also show a dotted line for the top download speed of your connection. This is off when you first run the program, because the only way to measure a connection is to use it. If you tick "Show top speed on Net", the program downloads 50 MB from Cloudflare's speed test service at speed.cloudflare.com when it starts and at the top of every hour; a start within the same hour uses the last result. That can reach about 1.2 GB in a day. If a check breaks off part way, the program waits for its next turn before it tries again. As with any download, Cloudflare sees your internet address.

You can choose how often it checks. Right-click the meters, open "Settings" and type a number of minutes or hours. The window shows how much data that can use in a full day, and the figure grows quickly: a check every ten minutes can use 7.2 GB, and a check every minute 72 GB. Once an hour is enough for most people.

The regular check is skipped when Windows marks the connection as metered. Windows does not always recognise a phone hotspot, so mark that network as metered yourself if its data is limited. A check that you start yourself runs on any connection and adds its own 50 MB. You start one when you choose "Measure top speed now", and also when you turn on the top speed line, or turn Net back on while that line is ticked.

## Keep a log, if you want one

The meters show the last half minute and then forget it. If you would like to know what your computer was doing at three in the morning, or last Tuesday, the program can keep a log. It is off until you turn it on. Right-click the meters, open "Settings" and tick "Keep a log of the readings".

Every ten seconds the log takes one line of readings from the meters that you have on. For CPU, GPU and Net it keeps the average and the highest value of those ten seconds, so that a short peak is not lost. It also keeps the use of RAM and graphics memory, the number of processes, the temperatures if you show them, and the top speed. The checks of the top speed are left out of the traffic, because they are the program's own.

The log records the names of your processor and graphics chip, and the connection that Net was reading: Wi-Fi, Ethernet or mobile, the network adapter, and the name of the network. For Wi-Fi that is normally the name you chose it by, as Windows lists it. A list of network names can show where a laptop has been, so you can untick "Record the name of the network" and the rest is kept without it. The log stays on your own computer. It is not encrypted, and anyone who can open your files can read it.

You decide how long each day is kept, in days, months or years, and what happens after that. The program can delete the day, or move it to an archive folder, where it stays until you delete it yourself. The archive needs no further squeezing, because every finished day is already packed as small as we could make it. On our laptop the readings came to about 40 KB for a full day, so a year is about 15 MB; we worked that out from one hour of use, and yours may differ. A log kept by an earlier version is read as it is, and today's file is brought up to the new layout the first time this version writes to it.

## Look at the log

Right-click the meters and choose "Show logs". A window opens with one graph for each meter and one for the temperatures, all on the same clock. It follows the light or dark setting of Windows and its accent colour.

![The graphs of the log window, drawn from made-up readings](assets/logs.png)

Turn the wheel to zoom in and out around the pointer, and drag to move through time. The buttons above the graphs do the same, and choose which meters to show. Point at a graph to read its values at that moment. The line is the average and the pale shade above it is the highest value. The CPU graph also shows the number of processes, on a scale of its own. In the Net graph a thin upright line marks the moment when another connection took over. With the keyboard, the arrow keys move and zoom, and Home and End go to the oldest and the newest reading.

To see the totals for a stretch of time, hold Shift and drag across the graphs. A strip under the dates gives the average and highest reading of each meter over that stretch, how much was downloaded and uploaded, and how much of the stretch the log covers. Hold Ctrl and Shift together to add more stretches, such as the same hour on several days, and the strip gives the totals for all of them together. Press Esc to clear them.

"Save as CSV" writes the readings in view to a plain file that any spreadsheet can open. Your log is yours, and you should not need our program to use it.

## Let an assistant read the log, if you want

You may like to ask an AI assistant on your computer why last night's work was slow. The program can give it a short report of the log: the average and highest use of CPU, RAM and GPU, the number of processes, the temperatures, the time that RAM was nearly full, and the gaps when nothing was logged. It works as a connector, by the Model Context Protocol. It is not connected to anything until you connect it yourself.

In Claude Code, one command in PowerShell adds it for your account:

```
claude mcp add --scope user taskbar-system-hud '--' "$env:LOCALAPPDATA\Programs\Taskbar System HUD\taskbar-system-hud.exe" --mcp
```

Other assistants ask for a command and its arguments: the command is the program in the folder above, and the argument is `--mcp`. You can then ask in plain words, for example "what did my computer do between nine and noon?" The report the connector gives is in English whatever your language, because assistants read it best that way.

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

To see the meters in a browser, put an address and port of that computer after `WebAddress` in the settings, such as `100.64.0.5:8770`. The page shows the live meters and the log, from the last ten minutes to the last year, and it can change nothing. It has no password and its traffic is not encrypted, so give an address that only your own devices can reach. A private network such as Tailscale is a good fit, because it reaches only your own devices and encrypts what passes between them. Please do not give an address that the internet can reach.

To remove it, run `sudo taskbar-system-hud --uninstall`. The log is kept unless you add `--delete-logs`, which removes the log and the program's account as well.

## Another computer on your taskbar

Once a Linux computer shows its web page, the Windows meters can show its CPU, RAM, GPU and Net beside your own. Right-click the meters, open "Settings", and type the page's address under "Another computer", such as `100.64.0.5:8770`. Its meters follow yours after a thin line, and pointing at them gives its name. As room runs short they all lose their graphs together, and if even the figures do not fit, your own meters are shown alone. Empty the address to remove them.

The meters ask that page for its readings once a second. They send nothing about your own computer, and they ignore any proxy, because the address is meant to be one on your own network.

## What has not been tested

We would rather tell you than have you find out. We have not yet tried the meters on a taskbar that another program has replaced or moved to a different edge. The ARM version is built from the same code, and we have not yet run it on an ARM device. The Linux version has run on a Debian NAS and on Ubuntu inside Windows, and its GPU reading has been seen on Intel built-in graphics, not yet on an AMD or NVIDIA card. The Intel temperature service has been added, used and removed from the menu on one laptop. It has not been tried on newer Intel models, across a restart of Windows, or with two people signed in at once, and we have not yet tried removing it by uninstalling the meters, or by hand. The log has been filled with made-up weeks and with real hours, and not yet with real months. If you try any of these, we would be glad to hear how it went.

## What it sends and what it keeps

With the top speed line off and no other computer named, the Windows program makes no network connections. It has no account and no update check. The log, if you keep one, is in `%LOCALAPPDATA%\Taskbar System HUD\Logs`, and the program never sends it anywhere. If you connect an assistant, the assistant gets the report described above. The program keeps your choices in the Windows registry under `HKEY_CURRENT_USER\Software\Taskbar System HUD`, and "Start with Windows" adds one entry named "Taskbar System HUD" to the usual startup list. Installing adds a Start menu shortcut and an entry in the list of installed apps. The Intel temperature service, if you add it, keeps its latest reading under `HKEY_LOCAL_MACHINE\SOFTWARE\Taskbar System HUD`, which Windows clears at each restart.

The Linux program keeps its settings and its log in `/var/lib/taskbar-system-hud`. It opens a network connection only for its web page, and only at the address you give. The page shows the readings, the name of the processor, the amount of memory, the computer's name, the kind of connection and the program's version, and nothing else.

## What it costs to run

On the 16-thread laptop it was developed on, the program used about 0.2% of the processor and 27 MB of memory of its own, with the log on or off. The log window is a separate run of the program, and its 70 MB or so are given back when you close it. Windows does a little more work to draw the moving graphs, so the GPU meter may rest a few points above zero. The optional Intel temperature service takes about 13 MB more. Your own figures will depend on your device.

## Remove it

Open Settings, then Apps, then Installed apps. Find Taskbar System HUD and choose Uninstall. The program, its shortcut, its startup entry and your saved choices are all removed. If you have a log, you are asked whether to delete it as well; if you keep it, a later install can show it again. If the Intel temperature service is on the computer, Windows asks for your approval to remove it as well. If you decline, you can choose to remove the meters alone.

If you chose not to install the meters, and you added the Intel temperature service, remove that first from the "Temperature" menu. Then untick "Start with Windows" if you had ticked it, close the meters and delete the file. Your saved choices are in the registry key named above, and the log is in the folder named above.

## Build it yourself

You will need [Rust](https://rustup.rs) with the Microsoft C++ build tools, on 64-bit Windows 11.

```
cargo build --release
cargo test
```

The finished program is `target\release\taskbar-system-hud.exe`. The download is the same program under a friendlier name. For an ARM computer, add the ARM64 build tools in the Visual Studio Installer, run `rustup target add aarch64-pc-windows-msvc`, and build with `--target aarch64-pc-windows-msvc`. The Linux program builds from the same source with `cargo build --release --target x86_64-unknown-linux-musl`.

## Tell us what you think

Ideas, questions, and what you like or miss are welcome in the GeodeForge forum on GitHub Discussions, https://github.com/GeodeForge/geodeforge/discussions, which all our products share. If something does not work the way this page says, choose Problems there and fill in the short form: what you did, what you expected and what happened. An example helps. A better word in your own language is welcome too. Everything posted in the forum is public, so leave out anything private. A security problem should not go there; [SECURITY.md](SECURITY.md) explains how to report one privately.

## We invite you to double-check our work

The places to begin are `src/speed.rs`, which holds the only code in the Windows program that reaches the internet, `src/remote.rs`, which reads another computer's page, `src/log.rs` and `src/pack.rs`, which write the log and pack it, `src/connector.rs` and `src/report.rs`, which answer an assistant, `src/helper.rs`, which holds the work done with administrator rights, `src/own.rs`, which it uses to make sure that the file it works with is the running program and that nobody else can change it, `src/setup.rs`, which installs and removes the program, and `src/place.rs`, which decides where the meters may sit. For Linux, `src/linux/web.rs` answers the web page and `src/linux/setup.rs` installs the service. If you find a fault or a claim here that does not hold, please tell us in the forum, or privately as SECURITY.md describes if it puts anyone at risk. An example helps.

## Licence

The code is under the [MIT licence](LICENSE). The names are covered in [TRADEMARKS.md](TRADEMARKS.md), and the work of others that the program includes is listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
