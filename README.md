# Taskbar System HUD

**Four small live meters on the Windows 11 taskbar: CPU, RAM, GPU and network.**

![The four meters on a dark taskbar](assets/meters.png)

It works like the dashboard of a car. The readings sit where you already look, and you do not have to open anything to see them. Each meter has its numbers on the left and a moving graph on the right. It is one small program written in Rust, with nothing else to install.

A [GeodeForge](https://geodeforge.com) tool.

## Install

1. Download `Taskbar-System-HUD-Setup.exe` from the [Releases page](https://github.com/GeodeForge/taskbar-system-hud/releases/latest).
2. Double-click it and choose Yes.

The meters appear on the taskbar, and they will be there each time you sign in. There is nothing else to set up, and no administrator approval is needed. You will need 64-bit Windows 11.

Your browser may ask whether you want to keep the file, and Windows may show a blue notice that it protected your PC, because the program is not signed and few people have downloaded it yet. If you are comfortable going ahead, select "More info" and then "Run anyway". If you would rather not run a program that you did not build, the source is here and the build is one command.

Some newer Windows 11 devices use a stricter protection called Smart App Control. Where it is on, Windows blocks unsigned programs such as this one and does not offer a way past the notice. We do not suggest that you turn it off for the sake of some meters. We hope to offer a signed version, and it is better to wait for that.

The meters are installed for your Windows account only, in `%LOCALAPPDATA%\Programs\Taskbar System HUD`, and you will find them in the Start menu. If you would rather they did not start with Windows, right-click them and untick "Start with Windows". To move to a newer version, download it and open it in the same way; your choices are kept.

If you would like to look before you install, choose No. The meters open once from wherever the file is, and nothing is installed. You can still install them later from their own menu. If you would rather keep the program in a place of your own, please do not choose a new folder at the top of a drive. Windows usually lets every account on the computer change the files there, so another person could replace the program that you run.

## What the meters show

The gold line is the last half minute or so, and the red line marks the highest reading since the meters started. Numbers update once a second; the graphs move at about thirty frames a second.

CPU is the share of time your processor was busy. Task Manager also allows for changes in processor speed, so its figure can differ. Below it, marked P, is the number of processes running. RAM is the memory in use, out of the total.

GPU is the load on the graphics chip and the graphics memory in use. On an NVIDIA card both come from the driver, for the first card only. On other chips they come from Windows. A chip with memory of its own is measured against that memory; a chip that borrows from RAM is measured against the share Windows allows it. A dash means there is no reading.

Temperatures appear beside the titles where your device gives one that can be trusted. The GPU figure comes from the graphics driver; some graphics chips do not report one. On AMD processors with graphics built in, the CPU figure comes from AMD's graphics driver and needs nothing from you. Otherwise it is the hottest temperature zone that Windows reports, which is usually the processor or close to it. Some devices report a zone that never changes, so the figure stays hidden until it has been seen to move by three degrees Celsius. On many Intel laptops there is a better source, described in the next section. Memory and network adapters have no figure.

The colour of a temperature runs from green through orange to red as the chip nears its limit. It turns orange at about 15 degrees Celsius below the limit and red just before it. For the graphics chip the limit is the one its driver reports. Where there is none, and for the processor, the program assumes a cautious 95 °C, so red is a prompt to look and not proof of a fault.

Right-click and open "Temperature" to choose °C, °F or neither; it begins with the unit your region uses.

Net is what is arriving and leaving at this moment, in bytes per second. It counts everything that passes through your network adapter, including copies to another machine in your own home. Its graph uses a compressed scale so that small traffic remains visible, and a line at half height is therefore far less than half the speed.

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

## What has not been tested

We would rather tell you than have you find out. We have not yet tried the meters with display scaling above 100%, on a taskbar that another program has replaced or moved to a different edge, or on a device with an ARM processor. The Intel temperature service has been added, used and removed from the menu on one laptop. It has not been tried on newer Intel models, across a restart of Windows, or with two people signed in at once, and we have not yet tried removing it by uninstalling the meters, or by hand. If you try any of these, we would be glad to hear how it went.

## Top speed, if you want it

Net can also show a green line for the top download speed of your connection. This is off when you first run the program, because the only way to measure a connection is to use it. If you tick "Show top speed on Net", the program downloads 50 MB from Cloudflare's speed test service at speed.cloudflare.com when it starts and at the top of every hour. That can reach about 1.2 GB in a day. If a check breaks off part way, the program waits for the next hour before it tries again. As with any download, Cloudflare sees your internet address.

The hourly check is skipped when Windows marks the connection as metered. Windows does not always recognise a phone hotspot, so mark that network as metered yourself if its data is limited. A check that you start yourself runs on any connection and adds its own 50 MB. You start one when you choose "Measure top speed now", and also when you turn on the top speed line, or turn Net back on while that line is ticked.

## What it sends and what it keeps

With the top speed line off, the program makes no network connections. It has no account and no update check. It keeps your choices in the Windows registry under `HKEY_CURRENT_USER\Software\Taskbar System HUD`, and "Start with Windows" adds one entry named "Taskbar System HUD" to the usual startup list. Installing adds a Start menu shortcut and an entry in the list of installed apps. The Intel temperature service, if you add it, keeps its latest reading under `HKEY_LOCAL_MACHINE\SOFTWARE\Taskbar System HUD`, which Windows clears at each restart.

## What it costs to run

On the 16-thread laptop it was developed on, the program used about 0.2% of the processor and 27 MB of memory of its own. Windows does a little more work to draw the moving graphs, so the GPU meter may rest a few points above zero. The optional Intel temperature service takes about 13 MB more. Your own figures will depend on your device.

## Remove it

Open Settings, then Apps, then Installed apps. Find Taskbar System HUD and choose Uninstall. The program, its shortcut, its startup entry and your saved choices are all removed. If the Intel temperature service is on the computer, Windows asks for your approval to remove it as well. If you decline, you can choose to remove the meters alone.

If you chose not to install the meters, and you added the Intel temperature service, remove that first from the "Temperature" menu. Then untick "Start with Windows" if you had ticked it, close the meters and delete the file. Your saved choices are in the registry key named above.

## Build it yourself

You will need [Rust](https://rustup.rs) with the Microsoft C++ build tools, on 64-bit Windows 11.

```
cargo build --release
cargo test
```

The finished program is `target\release\taskbar-system-hud.exe`. The download is the same program under a friendlier name.

## We invite you to double-check our work

The places to begin are `src/speed.rs`, which holds the only code that uses the network, `src/helper.rs`, which holds the work done with administrator rights, `src/own.rs`, which it uses to make sure that the file it works with is the running program and that nobody else can change it, `src/setup.rs`, which installs and removes the program, and `src/place.rs`, which decides where the meters may sit. If you find a fault or a claim here that does not hold, please open an issue. An example helps.

## Licence

The code is under the [MIT licence](LICENSE). The names are covered in [TRADEMARKS.md](TRADEMARKS.md), and the work of others that the program includes is listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
