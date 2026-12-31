# Watch from Linux

A server or a NAS that always runs is a good place to watch the rest from. This guide helps you to watch your other computers, services, programs and devices from Linux. It can also send an alert to your phone when something needs attention.

You need the [Linux version](linux.md) installed. Everything here is set in its settings file, `/var/lib/taskbar-system-hud/settings.conf`. If your file is from an earlier version, add the lines that are missing. Nothing here happens until you fill in a line.

## Watch your other computers

1. On each other computer, share its meters. A Windows computer does that in "Settings", a Linux one with `WebAddress`. [See your other computers](other-computers.md#step-1-share-the-meters-of-the-other-computer) has the steps.
2. On the watching computer, give the list of their addresses, up to sixteen:

```
Computers = 100.64.0.7:8770, 100.64.0.8:8770, 100.64.0.9:8770
ComputersMayBeOff = 100.64.0.9:8770
ComputersUnpluggedOff = 100.64.0.9:8770
AlertOthers = 0
AlertSilentMinutes = 5
```

| Setting | What it does |
|---|---|
| `Computers` | the computers to watch, each with its port |
| `ComputersMayBeOff` | those that often sleep or are shut down, such as a laptop. Nothing is sent when they stop answering |
| `ComputersUnpluggedOff` | those that are often unplugged, such as a tablet. Nothing is sent when they are, and the page does not mark them in red for it. It still gives their battery among the plain readings. A low battery is sent and marked as before |
| `AlertOthers` | 1 also sends to your phone what the other computers report |
| `AlertSilentMinutes` | how long a computer has not answered before you are told |

An address needs its port. A name works if the name server that this computer asks knows it, or its `/etc/hosts` does. The program looks up its address and asks the other computer by that.

### What you see

The program reads each computer once a second, or every five seconds once one has given no readings for a minute. Their readings go into this computer's log beside its own. `--report` and the connector give each its part, and `--report --computer desk` gives one alone.

The web page shows a list of all of them at the top, with what needs attention in red. Choose one there to see its readings and graphs below. One that is shut down keeps its name and its past there, also after this program or this computer has started again. In a graph over more than two days, a percentage is rounded to a half.

The other computers do not learn of one another. This computer gives its own readings alone to one that lists it.

Something in the list may not be usable, or a computer there may answer with something other than its readings. The service's journal says so once, and the rest of the list still works. To read the journal, run `sudo journalctl -u taskbar-system-hud`.

### When you are told that one does not answer

With [alerts on your phone](#alerts-on-your-phone) set up, you are told of a computer that has not answered for five minutes, or for as long as `AlertSilentMinutes` says.

- You are told once, and again only after it has answered in between, an hour later at the soonest.
- Computers that stop within a minute of each other share one alert.
- If that is all of them, the alert says that this computer's own network may be the reason. One that still does not answer when the others are back is told by itself, after its own five minutes.
- You are not told of a computer that has not answered since the program started. The page shows it with "No answer yet", so look there after a power cut.

**Nothing tells you that the watching computer itself is down,** unless the Windows meters or the Linux version on another computer list it. If it loses only the private network between your computers, you get the one alert about all of them.

### When you are told what the others report

With `AlertOthers = 1`, your phone is also told what the others report. That can be a drive that is low on space, a failing disk, a low battery, an antivirus that is off, or the rest that [Warnings](alerts.md#what-you-are-warned-of) describes. The limits and `AlertsOff` in this computer's settings file count for all of them. Leave `AlertOthers` at 0 if they send alerts of their own, or you get those twice.

Two computers that watch the same list do not know of each other, and each tells you when one stops answering. Let one computer send for all, and leave the phone's address empty on the others.

### What it costs to run

On the laptop on which it was developed, the program used less than 2% of one processor thread to read sixteen others. With made-up, restless readings:

| | 3 other computers | 16 other computers |
|---|---|---|
| a year of the log | about 55 MB | 235 MB |
| memory, once the page had shown all of it | 10 MB | 30 MB |
| the first graph of such a year, while the laptop was busy | 14 seconds | about a minute |

The first graph takes longer on a smaller computer. With a list and the web page, the program therefore reads the past days of its log ahead after each start. It does so a day at a time and with pauses. Once it is through, after some minutes, a graph of a year opens at once the first time too.

## Watch services, programs and the network

The Linux version can watch the same as [the Windows one](watch-more.md), except the protection. Fill in what you want:

```
WatchNames = nginx, backup.timer, backup.py
WatchRouter = 1
WatchInternet = 1
WatchInternetAddress = 1.1.1.1
WatchDevices = Printer=192.168.1.50, NAS=192.168.1.60:445
```

The results are on the web page, on the Windows computers that list this one, and on your phone if you set that up. All of it works without administrator rights.

The state of a firewall or of disk encryption cannot be read without them on Linux. The program leaves both out instead of guessing.

### Services and programs

A name is taken for a systemd unit if there is one, and otherwise for a program by its file name. You can name up to eight.

- **A script** counts by its own name, as `backup.py` above, also when it was started with options.
- **A program that runs scripts,** such as `python3`, `node`, `java` or a shell, counts by every word with which it was started. Any other program counts by the first one or two words.
- **A program that only works on a file of that name,** such as an editor, can therefore count too while it is open. So does one that starts your script and stays when it has ended, as `nodemon server.js` does.
- **A service that falls over and is started again and again** counts as not running, until it has stayed up for 45 seconds.

If systemd does not answer, or the system has none, a name that is not among the programs is shown as not known. The program of a service can be called something else. The name counts as stopped if it was seen running before.

Some systems hide the programs of other accounts, with the option `hidepid`. On such a system, a program that is not found is shown as not known. If it was seen running before, it counts as stopped.

### The router, the internet and your devices

If `1.1.1.1` does not answer, `9.9.9.9` is asked too, as on Windows. Another address in its place is asked alone and called by its own name.

An address is the surest way to give a device. A name works only if the name server that this computer asks knows it, or its `/etc/hosts` does. Many routers know the devices to which they gave an address. Names that end in `.local` are found in another way, which this program does not use.

What you list past the eighth is not watched, and neither is a second device of the same name. The service's journal says which.

On a system that does not let ordinary accounts send a ping, what needs one is shown as not known. Give a device a port instead.

The rest is as [on Windows](watch-more.md#the-network).

## Alerts on your phone

The Linux version can send an alert to your phone when something on that computer, or one in its list, needs attention. Nothing is sent until you give an address. It uses [ntfy](https://ntfy.sh), a free program with an app for the phone. You can use its public server, `https://ntfy.sh`, or run one of your own. A channel is like a mailbox on that server: the computer puts the alerts in, and your app looks there.

### Before you begin: who can read the alerts

- Anyone who knows the address and the channel of an open server can read what is sent there. Choose a name that is hard to guess, above all on the public server of ntfy.
- With an address that begins with `http://`, the alert and the access token are not encrypted. Keep to your own network or Tailscale. An address that begins with `https://` goes through `curl`.

### Set it up

1. Make up a channel name.
2. Follow that channel in the ntfy app on your phone.
3. Put the address of your ntfy server and the channel name in the settings:

```
AlertAddress = http://100.64.0.5:8090/hud-x7k2m9
```

4. If your server asks for an access token, which works like a password:
   1. Run `sudo /usr/local/bin/taskbar-system-hud --alert-token`.
   2. Type the token there.
5. Send yourself a test:

```
sudo /usr/local/bin/taskbar-system-hud --test-alert
```

If you run the program yourself, without the service, its settings are in `~/.local/share/taskbar-system-hud/settings.conf`. Use your own copy of the program in both commands and leave out `sudo`, as in `./taskbar-system-hud-linux-x64 --test-alert`. With `sudo`, the program looks in the administrator's folder and not in yours.

### Choose what you are told

| You are told of | Unless you change it | Setting |
|---|---|---|
| a computer in the list that does not answer | after 5 minutes | `AlertSilentMinutes` |
| a drive that is low on space | below 15% or 15 GB | `DriveAlertPercent`, `DriveAlertGB`, `DriveAlertBoth` |
| a disk or a RAID with a problem | | |
| a container that failed | | |
| a hot processor or graphics chip | at 92 °C or more for a minute and a half | `AlertHotCelsius` |
| a laptop that is unplugged | | |
| a power cut on a computer with a UPS | after 30 seconds on the UPS | `AlertPowerOutSeconds` |
| a laptop's battery that runs down | at 20% or less | `BatteryAlertPercent` |
| a worn battery | below 70% of the charge it held when new | `BatteryWornPercent` |
| a service or program that stopped | after 1 minute | `AlertStoppedMinutes` |
| the router, the internet or a device that does not answer | after 3 minutes | `AlertOutMinutes` |

The [helper](linux.md#disk-health-containers-and-power) reads the health of the disks, and the containers. If the helper stops, you get no alerts about disk health or containers. If Docker or Podman does not answer, you get no alerts about containers. The page tells you when one of these happens, but your phone does not.

The settings file explains each.

To stop some kinds, name them after `AlertsOff` with commas between, such as `AlertsOff = unplugged, hot`. They are then not sent, and the web page does not mark them in red. That counts for this computer and for all in its list. `silent` is the word for a computer in the list that does not answer. To leave out single computers when they are unplugged, use `ComputersUnpluggedOff`.

The page has no "Dismiss" as the panel on Windows has, since it changes nothing on the computer and asks for no sign-in.

### Where the access token is kept

`--alert-token` keeps the token in a file of its own that only the administrator and the program's own account can read. It is not encrypted. A token after `AlertToken` in the settings file works too, but everyone with an account on that computer can read that file. While the token cannot be read or used, nothing is sent, and the journal says why.

The token belongs to the server that you gave it for, and it is sent to no other server. If you put another server after `AlertAddress`, no alerts are sent until you do this:

1. Run `sudo /usr/local/bin/taskbar-system-hud --alert-token`.
2. Type the token of the new server. If that server needs no token, press only Enter.

A change of the port, or from `http` to `https`, counts as another server too.

A token after `AlertToken` in the settings file is not tied to a server. It is used only if you gave none with `--alert-token`, and it is sent to whatever address is in that file.

### If the server cannot be reached

The program tries again every minute for six hours. After that, it sends the news afresh if the trouble still stands.

A computer that is down cannot say so itself. Another computer that lists it will, after five minutes. The Windows meters do so by a notice and, if you set it up there, on your phone. The Linux version does so on your phone.
