# Taskbar System HUD

**Small live meters on the Windows 11 taskbar for your processor (CPU), memory (RAM), graphics chip (GPU) and network.**

If you use Taskbar System HUD in a language other than English, you are reading a translation.

![The meters of two computers side by side on a dark taskbar, each with its name, its reading and a small graph](assets/meters.png)

Taskbar System HUD works like the dashboard of a car. The readings stand where you already look, so you do not have to open anything to see how busy your computer is.

- **On the taskbar:** the use of the processor, the memory, the graphics chip and the network, with small moving graphs. Temperatures appear where your computer gives one that can be trusted.
- **In a panel, one click away:** your computer and up to sixteen others, Windows or Linux.
- **If you want it:** a log of the readings, alerts on your phone, and a check of services, programs and the network.

[Watch the animated tour](https://claude.ai/artifact/BRixzVouh7mbTPVRzq1RNJ) to see the meters move. It opens on claude.ai, and its computers and readings are made up.

There is also a [version for Linux](docs/linux.md), for a server, a desktop or a NAS (a storage computer on your network). It keeps a log and shows its meters on a web page.

Taskbar System HUD is a free [GeodeForge](https://geodeforge.com) tool. It is one small program, written in the programming language Rust, and it needs nothing else to be installed.

## Before you install

- You need 64-bit Windows 11.
- There are two copies of the program: one in the Microsoft Store, and a download from this page. Microsoft has tested the Store copy and signed it, so Windows opens it without a notice. The download is not signed, so Windows may show a notice when you open it.
- Some newer computers have a stricter protection called Smart App Control. Where it is on, Windows blocks the download. Use the Store copy there.
- Install one copy, not both. If both are there, only the one that was opened first shows its meters.
- The meters appear on the main taskbar only.
- If you use it on an ARM computer or with a backup battery (UPS), please tell us if you have any issues. [Tell us how it works for you](docs/not-tested.md) says what else we would like to hear about.

## Install

### From the Microsoft Store

This copy suits most people. Microsoft has tested and signed it, and the Store keeps it up to date.

1. Open [Taskbar System HUD in the Microsoft Store](https://apps.microsoft.com/detail/9N58RMBZDKN0). The publisher is shown there as Geode Dev.
2. Choose "Install".
3. Open the program.
4. If you want the meters each time you sign in:
   1. Right-click the meters.
   2. Tick "Start when I sign in".

### From this page

Choose the download if you want this computer to share its readings [while nobody is signed in](docs/while-nobody-is-signed-in.md). The Store copy cannot do that.

1. Download the setup from the [Releases page](https://github.com/GeodeForge/taskbar-system-hud/releases/latest):
   - `Taskbar-System-HUD-Setup.exe` for most computers
   - `Taskbar-System-HUD-Setup-ARM64.exe` for a computer with an ARM processor, such as a Snapdragon laptop
2. Double-click the file. If Windows shows a blue notice that it protected your PC, read [what the notice means](docs/install-and-update.md#if-windows-shows-a-notice) before you decide.
3. The setup asks whether to install the program. Choose "Yes". The meters appear on the taskbar, and they start each time you sign in.
4. On many Intel laptops, the setup then asks whether to show the processor temperature as well. Choose "Yes" if you want to see how warm the processor is. This adds a small Windows service. If you choose "No", nothing is added, and you can add it later.
5. If you chose "Yes", approve the Windows prompt.

[Install and update](docs/install-and-update.md) explains how the two copies differ, how to try the program without installing it, and how to move to a newer version.

## The first things to do

| If you want to | do this |
|---|---|
| see more readings | Point at a meter. |
| see everything at once | Click the meters. A panel opens above them. |
| choose which meters you see | 1. Right-click the meters.<br>2. Tick or untick CPU, RAM, GPU or Net. |
| have readings without graphs | 1. Right-click the meters.<br>2. Untick "Show graphs". |
| move the meters | 1. Right-click the meters.<br>2. Choose "Settings".<br>3. Choose a place beside "Where on the taskbar". |
| choose °C or °F, or no temperatures | 1. Right-click the meters.<br>2. Open "Temperature".<br>3. Choose °C, °F or "Off". |
| keep a log | 1. Right-click the meters.<br>2. Choose "Settings".<br>3. Turn on "Keep a log of the readings". |
| find the meters when the taskbar is full | Use the small icon by the clock. It has the same menu. If you do not see it, look under the ^ arrow. |

The colour of a temperature shows how close the chip is to its limit: blue is cool, green and bronze are ordinary, and red is close to the limit. Red is a prompt to look, not proof of a fault. [Read and arrange the meters](docs/meters-and-panel.md) explains every reading.

Warnings are on from the start. A Windows notice tells you, for example, when a drive is nearly full. [Warnings](docs/alerts.md) says what they cover and how to change them.

The menus and windows appear in Chinese (simplified), English, French, German, Japanese or Spanish, by the language of your Windows.

## Processor temperature

Windows has no simple way for a program to read the temperature of the processor. The meters therefore try four sources and use the first that answers. If you see no temperature:

1. Right-click the meters.
2. Open "Temperature".
3. Look at the last line there:
   - If it is "Get the CPU temperature (Windows asks for approval)", choose it. It adds a small Windows service, after you approve it.
   - If it is "Get the CPU temperature (opens a web page)", your copy cannot add that service itself. If you have the Store copy on an Intel laptop, [add the service with a small download](docs/processor-temperature.md#add-the-service-to-the-store-copy).
   - If it begins with "Remove the CPU temperature service", the service is already there. Leave it, and go on to step 4.
   - If it is "Off", choose °C or °F above it. CPU has to be ticked in the menu too.
4. If there is still no temperature, the separate program MSI Afterburner can often provide one.

[Show the processor temperature](docs/processor-temperature.md) has the steps for each kind of computer, and says how to remove the service.

## Other computers on your taskbar

Each computer that you want to see has to share its meters at an address. That is the number by which your other computers reach it. You then type that address in "Settings" on the computer where you want to see them. Two or three fit on a taskbar beside your own, and all of them are in the panel. [See your other computers](docs/other-computers.md) has the steps. It also says [how to find the address](docs/other-computers.md#find-the-address-of-a-computer).

**Before you share:** there is no password, and the traffic is not encrypted. Use an address that only your own devices can reach, such as one on Tailscale, a private network between your devices. Never use one that the internet can reach. [Check who can reach the address](docs/other-computers.md#check-who-can-reach-the-address) helps you to tell them apart.

### While nobody is signed in

The meters run only while somebody is signed in to Windows. After a restart, your other computers get no readings from this one until then. The download can add a small Windows service that gives readings in that time. This service is there only if you add it.

- [Add the service](docs/while-nobody-is-signed-in.md#add-the-service)
- [Remove the service](docs/while-nobody-is-signed-in.md#remove-the-service), from the menu or by hand

## Ask an AI assistant

An AI assistant on your computer, such as Claude Code, can answer questions about your computers:

- If you keep a log and connect the assistant, it can read a report of the log.
- If a computer shares its meters, an assistant that can run commands can read them as they are at this moment.

Nothing has to be open to the internet for this. [Let an assistant read the log](docs/assistant.md) has the steps. It also says what leaves your computer.

## What it sends and what it keeps

**As installed, the download makes no network connections.** The Store copy makes one kind: it asks Windows' own Store whether there is a newer version. To stop that, untick "Tell me when there is a new version" in its menu.

Everything else that uses the network is your choice:

- other computers in your list, and sharing your own meters
- alerts on your phone, through ntfy, a free app, and a server that you choose
- watching the router, the internet or your devices
- the top speed line, which downloads data from Cloudflare
- in the download, the notice of new versions, which asks GitHub once a day

There is no account.

The program keeps your choices on your computer. On Windows, it keeps a log only if you turn the log on. On Linux, the log is kept from the start. The program sends the log to no one by itself. The log is not encrypted. On Windows, finished days go to your Documents folder, and a service such as OneDrive may copy them from there. An assistant that you connect gets a report of the log, and usually sends what it reads to the company that runs it.

[What is sent and what is kept](docs/privacy.md) names every connection and every place where something is kept.

## Remove it

**If you added a Windows service, read [Remove the program](docs/remove.md) first.** A service can stay behind, and one that shares your readings goes on sharing them.

1. Open Windows Settings.
2. Choose "Apps".
3. Choose "Installed apps".
4. Find Taskbar System HUD.
5. Choose "Uninstall".

What happens to your log depends on your copy:

- **The download** asks whether to delete the log too.
- **The Store copy** does not ask. Your choices and today's part of the log go. The finished days stay in your Documents folder.

## All the guides

| You want to | Read |
|---|---|
| install, try or update the program, or go back to an earlier version | [Install and update](docs/install-and-update.md) |
| solve a problem | [Solve a problem](docs/problems.md) |
| understand and arrange the meters, and use the panel | [Read and arrange the meters](docs/meters-and-panel.md) |
| see the temperature of the processor | [Show the processor temperature](docs/processor-temperature.md) |
| choose what you are warned of | [Warnings](docs/alerts.md) |
| watch services, programs, the network and protection | [Watch more](docs/watch-more.md) |
| get alerts on your phone | [Alerts on your phone](docs/phone-alerts.md) |
| keep a log and look at it | [Keep a log and a diary](docs/log-and-diary.md) |
| know how much power your computer uses | [The power your computer uses](docs/power.md) |
| see the top speed of your connection | [Show the top speed](docs/top-speed.md) |
| ask an AI assistant about your computers, or make a report | [Let an assistant read the log](docs/assistant.md) |
| see other computers, or wake one from sleep | [See your other computers](docs/other-computers.md) |
| share readings before anybody signs in | [While nobody is signed in](docs/while-nobody-is-signed-in.md) |
| use the program on Linux | [Install and use it on Linux](docs/linux.md) |
| watch computers, services and devices from Linux | [Watch from Linux](docs/linux-watch.md) |
| read the meters with Home Assistant or another tool | [Read the meters with other tools](docs/read-with-other-tools.md) |
| know what leaves your computer | [What is sent and what is kept](docs/privacy.md) |
| tell us how the program works on your computer | [Tell us how it works for you](docs/not-tested.md) |
| remove the program or a service | [Remove the program](docs/remove.md) |
| build the program or check the code | [Build and check the code](docs/build-and-check.md) |

## Tell us what you think

Ideas, questions and problems are welcome in the [GeodeForge forum](https://github.com/GeodeForge/geodeforge/discussions). To report a problem:

1. Choose "Problems" there.
2. Fill in the short form: what you did, what you expected and what happened. An example helps.

Everything in the forum is public, so leave out anything private.

Do not post a security problem in the forum. [SECURITY.md](SECURITY.md) explains how to report one privately.

## Licence

The code is under the [MIT licence](LICENSE). [TRADEMARKS.md](TRADEMARKS.md) covers the names. [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) lists the work of others that the program includes.
