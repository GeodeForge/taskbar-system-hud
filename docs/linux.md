# Install and use it on Linux

The Linux version has no taskbar of its own. It is a small background program for a server, a NAS or a desktop. It keeps a log, gives a report, and can show its meters on a web page. If you give it a list, it does all of that for your other computers too.

This guide helps you to install it, open its web page, add what needs more rights, and remove it. [Watch from Linux](linux-watch.md) covers other computers, services, devices and alerts on your phone.

## What you need

- a 64-bit processor: Intel, AMD or ARM
- systemd, to run the program as a service. Most current distributions use it
- on a Raspberry Pi: a Pi 3 or newer, a Zero 2 W, or a Compute Module 3 or newer, with a 64-bit system on it

## Install it, or update it

1. Type `uname -m` if you are not sure which processor you have.
2. Download the file for it from the [Releases page](https://github.com/GeodeForge/taskbar-system-hud/releases/latest):
   - `taskbar-system-hud-linux-x64` if the answer was `x86_64`
   - `taskbar-system-hud-linux-arm64` if it was `aarch64`, as on a Raspberry Pi
3. **If you update from an earlier version** and may want to go back, [make a copy of your log](install-and-update.md#go-back-to-an-earlier-version) first.
4. Run these two commands in the folder where you saved the file, with the name of your file:

```
chmod +x taskbar-system-hud-linux-x64
sudo ./taskbar-system-hud-linux-x64 --install
```

This does three things:

- It copies the program to `/usr/local/bin/taskbar-system-hud`.
- It adds a system account of its own, with no rights beyond its folder.
- It starts the program as a service, which also starts with the computer.

To update it later, run the same two commands with a newer file.

## Change the settings

The settings are in `/var/lib/taskbar-system-hud/settings.conf`, a plain text file that explains each line. Change it with `sudo` and any text editor. The program reads it again within a minute.

If the program cannot read the file, or finds a mistake in a line, the service's journal says so. It does not notice every mistake. To read the journal, use `sudo journalctl -u taskbar-system-hud`.

If your settings file comes from an earlier version, a line that this guide names may be missing. Add it.

## What it reads

It reads CPU, RAM, network use and the temperature of the processor from the system itself. For the graphics chip:

- AMD cards and Intel built-in graphics are read from the system.
- NVIDIA cards are read through NVIDIA's own `nvidia-smi`, where that is installed. If it gives no answer, the readings of the card are missing, and sometimes the estimated power too. The other readings go on, and the page says: "Some readings are missing now."
- A computer with none of these shows no GPU meter.

## Keep the log, and make a report

**The log is on from the start.** Each day is kept for a year. `LogArchiveFor` and `LogArchiveForUnit` in the settings change that, up to ten years. Without the second, the number counts years. To keep no log, write `Logs = 0`.

`taskbar-system-hud --report --hours 24` gives the report, and `taskbar-system-hud --mcp` is the connector for an assistant. [Let an assistant read the log](assistant.md) describes both.

## See the meters in a browser

**Before you give an address:** the page has no password, and its traffic is not encrypted. Give an address that only your own devices can reach. A private network such as Tailscale is a good fit, because it reaches only your own devices and encrypts what passes between them. Do not give an address that the internet can reach.

1. In the settings, put an address and port of that computer after `WebAddress`, such as `100.64.0.5:8770`.
2. Open that address in a browser.

The page can change nothing. It shows:

- the live meters, and the log from the last ten minutes to the last year
- how long the computer has been running, the speed of its disks, the updates that are waiting, and whether it needs a restart
- the power used, with a graph and the energy, where it [can be told](power.md)
- on a laptop, how full its battery is and whether it is plugged in
- on a computer with a UPS, how full that is
- what you have [watched](linux-watch.md#watch-services-programs-and-the-network): which services and programs run and which do not, and how the router, the internet and your devices answer
- at the foot of the page, "Diary": [what changed and when](log-and-diary.md#read-the-diary), by the day or by the month, for this computer and those in its list. Whoever can open the page can read it

What needs attention is in red. A laptop's battery is red when the laptop is unplugged, or when the battery is low or worn, unless you have turned that warning off. A UPS is red when the power is out. A processor or graphics chip is red as soon as it is at 92 °C, or at what `AlertHotCelsius` says. Your phone is told of it only after a minute and a half.

The first time that you open a whole year after the program has started, it takes some seconds to appear, and longer on a small computer. After that it opens at once.

**The updates.** They are those that `apt`, `dnf` or `pacman` already knows of. The program looks every hour, so the count can be an hour behind your system's own last check. With another package manager, such as `zypper`, or a NAS maker's own system, there is no count. A restart counts as waiting when the system says so, or when a newer kernel was installed since the last start. The program never installs or fetches an update.

**RAID.** The state of a RAID made with Linux's own `md`, or of a ZFS pool, is read without any extra rights.

## Disk health, containers and power

The main program runs under an account that can do very little. It cannot ask a disk how healthy it is, or ask Docker which containers have failed. On most computers, it cannot read the power that the processor uses either. All three need administrator rights. If you want them, you can add the helper, a second small service.

**Before you add it:** the helper has administrator rights. Access to Docker's socket, the way to ask Docker, is as good as being the administrator.

```
sudo /usr/local/bin/taskbar-system-hud --helper disks,containers,power
```

Name only those of the three that you want. `none` takes the helper away. If you added the helper before, run the command again with `power` to have the power readings.

The helper is kept apart from the main program because of those rights. It has no network and takes no requests. It writes what it finds to one small file that the main program reads. The page says when the helper has stopped.

### Disks

Every half hour, the helper asks each disk through `smartctl`, which is in the package `smartmontools`. It leaves a sleeping disk asleep. It also writes down how many of the hard disks sleep, for the estimate of the power. The page names each disk whose health cannot be read.

You are warned when a disk that answered before is awake and does not answer, twice in a row. You are also warned of a built-in one that the system no longer has. After you take a disk out on purpose, run:

```
sudo systemctl restart taskbar-system-hud-helper
```

The page also shows how much of its rated life a solid-state disk says is used. An NVMe disk has a reading for just that. A SATA disk has it only under its maker's own name for it. It is therefore shown for the makers whose reading is certain, and left out for the rest.

### Containers

Every half minute, the helper asks Docker for the list of containers, or Podman where the administrator runs it. While Docker is stopped, the helper does not ask it, because asking could start Docker again. During that time the page says: "Docker or Podman does not answer".

| Container | What you see |
|---|---|
| runs as it should | nothing. It is not shown or shared |
| you stopped it, or it ended as it should | it is listed as stopped |
| failed, could not be started by Docker, keeps restarting, or calls itself unhealthy | it needs attention |

For Podman, start its socket with `sudo systemctl enable --now podman.socket`. Its list does not say which containers are unhealthy, and containers that an ordinary account runs are not seen.

### Power

Every half minute, the helper reads how much energy the processor and the memory have used, from the counters that Linux keeps for Intel and AMD processors.

Without `power`, there are power readings only where no such rights are needed:

- a laptop on its battery
- a server with its own power meter
- a computer with AMD graphics built into the processor
- a Raspberry Pi 3 B or 4 B

## Top speed on Linux

Write `ShowTopSpeed = 1` in the settings to have the program check the top download speed. It needs the program `curl`.

**Each check uses data.** It downloads from Cloudflare, stops as soon as the speed is level, and never uses more than 150 MB. The check is skipped on a connection that NetworkManager marks as metered. A system without NetworkManager, as many servers are, has no such mark. If your data is limited there, leave the check out.

`SpeedCheckMinutes` says how often it checks. That is every 60 minutes unless you change it.

The page then shows the top speed and a dotted line, and so does the taskbar of a Windows computer that lists this one. The program also learns from the computer's own downloads, [as on Windows](top-speed.md#what-it-learns-from-your-own-downloads).

## Remove the program

The log and the settings are kept. If you add `--delete-logs` to the command, the log, the settings and the program's account are deleted as well. You cannot undo this.

```
sudo /usr/local/bin/taskbar-system-hud --uninstall
```
