# What is sent and what is kept

This guide helps you to see what leaves your computer and who receives it. It also lists what others can read when you share your meters, and what stays on your computer.

**In short:**

- The download, as installed, makes no network connections. The Store copy makes one kind: it asks Windows' own Store whether there is a newer version.
- Everything else that uses the network is something that you ask for.
- There is no account.
- The program does not send the log or the diary to anyone by itself.

Contents:

- [What the Windows program sends](#what-the-windows-program-sends)
- [What others can read when you share](#what-others-can-read-when-you-share)
- [What the Windows program keeps on your computer](#what-the-windows-program-keeps-on-your-computer)
- [The Linux program](#the-linux-program)

## What the Windows program sends

The program makes no network connections if all of these are so:

- The top speed line is not ticked.
- No other computer is listed, and nothing is shared.
- No phone address is given.
- No router, internet or device is watched.
- "Tell me when there is a new version", in the meters' menu, is not ticked.

This table shows what each choice sends:

| If you | the program contacts | how often | and sends |
|---|---|---|---|
| tick "Tell me when there is a new version" in the download | GitHub, for the number of the latest release | once a day | nothing about you or your computer beyond what any visit to a page does |
| leave that line ticked in the Store copy, where it begins ticked | Windows' own Store, for a newer version | once a day | the question, which Windows asks |
| list other computers | each at its address | once a second | nothing about this computer |
| choose "Wake" | your local network | when you choose it | the wake signal |
| have the internet watched | `1.1.1.1`, a public address run by Cloudflare, or the address that you typed | every ten seconds | a ping |
| have the router or devices watched | the router and each device | every ten seconds | a ping, or a connection at the port that you gave |
| set up alerts on your phone | the address that you gave | when something needs attention | the computer's name and what needs attention, and the access token if you gave one. If a listed computer that ran on its battery stops answering, also how full the battery was |
| tick the top speed line | speed.cloudflare.com | when the program starts and every hour, unless you change it | a [download](top-speed.md), by which Cloudflare sees your internet address |
| connect an assistant | no one. The assistant reads a [report](assistant.md) of the log, and usually sends what it reads to the company that runs it | when you ask it | |

Watching services, programs and protection sends nothing. Updates are counted from what Windows already knows, without going online.

### Names and hardware addresses

Some addresses that you type are names. The program looks them up through your usual name server:

- A name in the list of computers is looked up once a minute, or every half minute while that computer does not answer.
- A device that you typed as a name is looked up in the same place, and so is an address outside.

For a listed computer on your own local network, the program also has Windows look up the hardware address. The wake signal goes out only when you choose "Wake".

### What a ping holds, and what happens without an answer

A ping holds 32 dots and nothing about you or your computer. Cloudflare sees the internet address you come from, as any site does.

If there is no answer from the internet:

1. The program opens a connection to port 443 at the same address, and closes it without sending anything.
2. If that brings no answer either, and `1.1.1.1` is the address, it asks `9.9.9.9` in the same two ways. That is a public address run by Quad9. The program does this so that one address that does not answer is not taken for the whole internet.

`9.9.9.9` is asked only then, and Quad9 sees the internet address you come from. An address that you typed is asked alone, with no second one beside it. If you typed it with a port, it gets a connection at that port instead of a ping.

A device with a port gets a connection at that port instead of a ping. It is closed without sending anything. The router is also asked while only the internet or a device is watched.

## What others can read when you share

If you share your meters, the program answers at the address that you gave, and only there. **Whoever can reach that address can read this, without a password:**

- this second's readings, and the temperatures that you show. If you show no temperatures, that is said too, so that another computer's diary does not miss them
- the space on its fixed drives and their names, such as C:, and whether a drive is below the limits that you set
- what each disk says of its health, its model name, and a short number that tells two disks of one model apart. The number is made from the serial number, which cannot be found from it
- the speed of its disks
- how long the computer has been running, how many updates are waiting, and whether it needs a restart
- how full its battery is, whether it is plugged in, and how worn the battery is
- its estimated power and how that was made
- the top speed, if you show it
- what you have watched, as described below
- whether a part of the computer, such as the graphics chip, has not answered for a while, but not which part
- the computer's name and the program's version
- its hardware address, only if you turn on "Let them wake this computer from sleep"

It gives nothing else. It has no web page and shares no log.

**What you have watched** means:

- the names of the services and programs, and whether each runs
- the names that you gave your devices, and how they, the router and the internet answer
- whether the antivirus, the firewall and BitLocker are on

The address of a device is not given, unless you typed it without a name of your own in front. The same is true of an address of your own for the internet.

**Share only at an address that your own devices alone can reach.** A stranger could make use of a line that says a protection is off.

### The service that shares your meters while nobody is signed in

If you added this service, it answers at the address that your meters had when you added it. If you change that address later, you are asked whether the service moves there too. If you empty the address box, you are asked whether to remove the service. It gives the part of these readings that [While nobody is signed in](while-nobody-is-signed-in.md#what-the-service-gives) names, and adds nothing to them. It saves nothing.

What the service needs to know stands in its entry in Windows' list of services. **Everyone with an account on the computer can read that entry.** It holds:

- the address
- which meters the service does not give
- whether it gives temperatures
- the number of your Windows account
- the version of the program

## What the Windows program keeps on your computer

### Your choices

The program keeps them in the Windows registry under `HKEY_CURRENT_USER\Software\Taskbar System HUD`. They include:

- what it has already told you about, and where its windows were, as numbers without names
- the folder of the archive
- the addresses of the computers that you list, and the hardware addresses that the "Wake" button needs
- the names and addresses that you typed to have watched
- the address and the token for your phone, if you gave them. The token is [locked to your account](phone-alerts.md#where-the-access-token-is-kept)

### The log and the diary

If you keep a log, today's part is in `%LOCALAPPDATA%\Taskbar System HUD\Logs`. The days before are in the archive folder, which is in your Documents unless you choose another.

The diary lies beside the log, one text file for each day. It holds the names of your computers, drives, disks, services, containers and devices, and what changed when. [Keep a log and a diary](log-and-diary.md) says what the log holds. Neither is encrypted.

After a start of this computer, the program looks in the System log of Windows for how the computer had stopped. It reads only the events of starts and stops.

### What installing adds

- a shortcut in the Start menu
- an entry in the list of installed apps
- with "Start when I sign in", one entry named "Taskbar System HUD" in the usual startup list

### The Store copy

It keeps today's part of the log and its choices in its own folder under `%LOCALAPPDATA%\Packages`. Windows, not the program, looks after its updates, its Start menu entry and its place in the startup list.

### The CPU temperature service

If you add it, it keeps its latest reading under `HKEY_LOCAL_MACHINE\SOFTWARE\Taskbar System HUD`. Windows clears that at each restart.

## The Linux program

The Linux program keeps its settings and its log in `/var/lib/taskbar-system-hud`. Others with an account on this computer can read the settings file, and with it the list of your computers. They can also read the log and the diary. If you added the helper, they can also read what it found last:

- each disk's model and health, how much of its rated life is used where the disk says so, and a short number that tells two disks of one name apart. The number is made from the serial number, which cannot be found from it
- how many disks are asleep
- the names of the containers that have stopped or are not running as they should
- the power that the processor and the memory use
- what the helper could not read

### What it sends

It reaches out only for what you ask for:

| If you | the program contacts | how often | and sends |
|---|---|---|---|
| list computers | each at the address that you give | once a second, or every five seconds once it has given no readings for a minute | nothing about this computer |
| have the top speed checked | Cloudflare | every 60 minutes, unless you change it | a download |
| set up phone alerts | the address that you give | when something needs attention | the computer's name and what needs attention, and the access token if you gave one. If a listed computer that ran on its battery stops answering, also how full the battery was |
| watch the router, the internet and your devices | the same as [on Windows](#what-a-ping-holds-and-what-happens-without-an-answer), also `9.9.9.9` while `1.1.1.1` is asked and does not answer | every ten seconds | the same pings and connections |

If an address in the list is a name, the program looks it up through your usual name server. It does so every five minutes, or every half minute while that computer does not answer.

### What others can read on its page

It answers on the network only for its web page, and only at the address that you give. Whoever can open that address can read what follows, without a password.

**The page, and `/now` beside it, give:**

- the readings
- the name of the processor, and the amount of memory
- the space on each of its file systems, where each is mounted, and whether it is below the limits that you set. A ZFS pool counts as one, with the files of all its mounted datasets. A `/home` on a partition of its own is hidden from the service and is not among them
- the state of its RAID, and the speed of its disks
- how long the computer has been running, how many updates are waiting, and whether it needs a restart
- how full its battery or UPS is, whether it is plugged in, and how worn the battery is
- its estimated power and how that was made
- the top speed, if you show it
- whether a part of the computer, such as the graphics chip, has not answered for a while, but not which part
- the kinds of warning that you turned off, and the limits from which the page marks a high temperature and wear
- the computer's name, and the program's version
- the kind of connection, the name of each network adapter in use, and the name of its driver

**The page alone also gives** the readings and the diary that are in this computer's log.

**Some settings add more:**

| With | they also give |
|---|---|
| the helper | each disk's model and health, how much of its rated life is used where the disk says so, and a short number that tells two disks of one name apart. The number is made from the serial number, which cannot be found from it. They also give what the helper cannot see, and the names of the containers that have stopped or are not running as they should |
| `ShareWake` | the hardware address |
| the `Watch` lines | the names of the services, programs and devices that you gave, whether each runs or answers, and how the router and the internet answer. The address of a device is not given, unless you typed it without a name of your own in front. The same is true of an address of your own for the internet |

They give nothing else, except what the next part says.

**If you list other computers,** their names and readings go into this computer's log. The page gives what each of them shares, as far as this program knows it, to whoever can open it. The hardware address of a listed computer is not given. If a listed computer has never given its name, the page gives its address from your list. `/now` stays this computer's own.

**Give an address that only your own devices can reach.** Waiting updates and the names of containers tell a stranger more than the reading of a processor does.
