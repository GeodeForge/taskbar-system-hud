# Warnings

This guide helps you to understand the warnings, and to choose which ones you get and from when on. It is about the Windows meters. On Linux, read [Watch from Linux](linux-watch.md).

Warnings are on from the start. Each Windows computer has its own settings for them, and it watches all the computers in its own list.

## Where you see a warning

- **A Windows notice** from the icon by the clock. It makes no sound, and the notification settings of Windows apply to it.
- **A small gold triangle** that pulses on the icon by the clock. If you show the computer as [mini bars](meters-and-panel.md#mini-bars), a few small bars in place of the graphs, a triangle pulses over its name too. It stays until you have looked, and it comes back when something new needs attention.
- **A red line in the panel**, under the computer's row.
- **An alert on your phone**, if you [set that up](phone-alerts.md).

Click the notice or the icon to open the panel. The triangle goes for the computers in view there. Scroll to the others.

If "Animation effects" are off in the settings of Windows, nothing in the meters moves. The triangle stands still, beside the mini bars instead of over the name. The bars and graphs go straight to each new reading, and switches jump.

## Change the warnings

1. Right-click the meters.
2. Choose "Settings".
3. Find the "Alerts" card, the box with that heading. Choose there what you need:

| To | Do this |
|---|---|
| stop all Windows notices | Turn off "Show a Windows notice when something needs attention". The gold triangle goes too. The red lines in the panel and the alerts on your phone go on. |
| stop one kind of warning | 1. Choose "Warnings".<br>2. Turn that kind off. |
| change the limit of a warning | 1. Choose "Warnings".<br>2. Type another number beside that kind.<br>3. Choose "Save". |
| set the limits for drives | Choose "Drive limits". |
| choose which laptops tell you that they are unplugged | 1. Choose "Warnings".<br>2. Choose "Computers" beside "A laptop is unplugged". |
| have services, the network or protection watched | Choose "Watch". See [Watch more](watch-more.md). |

The switches are saved at once. A number that you type waits for "Save".

There are twelve kinds, and all of them are on until you change them. A kind that you turn off gives no notice, no triangle, no red text in the panel and no alert on your phone.

## What you are warned of

Seven kinds have a number of their own in this window, and you can change it. Drives have theirs under "Drive limits".

Three words in this table may be new to you. A RAID is a group of disks that work as one. A container is a program that runs in a closed package of its own on a Linux computer. A UPS is a battery that keeps a computer running when the power goes out.

| Kind, as the window names it | You are warned when | What you can change |
|---|---|---|
| "A computer does not answer" | a computer in your list has not answered for five minutes | the minutes |
| "A drive is low on space" | a drive has less than 15% of its space free, or less than 15 GB | under "Drive limits" |
| "A disk or RAID has a problem" | a disk reports a problem, or a RAID is missing a disk or has stopped. On Linux, also when a disk stops answering or is no longer there | |
| "A container failed" | a container on a Linux computer has failed, keeps restarting or calls itself unhealthy | |
| "A service or program stopped" | one that you [have watched](watch-more.md) has not been running for a minute | the minutes |
| "A chip is too hot, from" | a temperature stays at the top of its scale for a minute and a half | the temperature |
| "A laptop is unplugged" | a laptop is unplugged, each time and whatever its charge | which computers |
| "The power is out (UPS)" | a computer has run on its uninterruptible power supply (UPS) for half a minute | the seconds |
| "A battery is low, from" | a laptop's battery is at 20% or less and runs down, and again at half of that | the percent |
| "A battery is worn, below" | a laptop's battery holds less than 70% of what it did when new | the percent |
| "The network does not answer" | the router, the internet or a device that you have watched has not answered for three minutes | the minutes |
| "Antivirus or firewall needs attention" | the antivirus or the firewall is off, or Windows says that the antivirus needs attention, if you have them watched | |

The rest of this part has the details of each kind.

### A computer that does not answer

The notice, and each later one, gives the real time without an answer, such as "laptop has not answered for 3 hours 10 minutes". If it ran on its battery when it last answered, the notice also says how full that was.

The program cannot tell why it does not answer. Look whether that computer is running and has a network.

A computer that has not answered since the meters started gives no warning, because it may simply be shut down.

### Drives

You get one warning when less than 15% is free, and another when less than 15 GB is free. A large Windows update can need that much. A drive under 50 GB, such as a memory card, gives no warning about the 15 GB, unless you set an amount of your own.

"Drive limits" sets both limits for each computer. With "or", you get a warning when the free space is below one of them. With "and", it has to be below both, and you get one warning. Type 0 to leave a limit out.

### Disks

The health of a disk comes from the storage service of Windows. On Linux it takes an [optional helper](linux.md#disk-health-containers-and-power).

### Temperature

This warning needs the temperatures that the meters show:

- If "Temperature" is set to "Off", there is no temperature warning, for this computer or any other in the list.
- If the CPU meter is not shown, there is none for this computer's processor.
- If the GPU meter is not shown, there is none for this computer's graphics chip.

The window says under the box when one of these is so. Leave the box empty for the chip's own limit.

### A laptop that is unplugged

The notice comes some fifteen seconds after the laptop is unplugged, so that a loose plug does not cause one.

You get it for every computer in your list, and not for this computer, until you change that. Under "Computers", choose the ones that should give a notice. You may want to leave out one that is unplugged often, such as a tablet. A computer that you leave out still tells you everything else, its low battery too. If it has a UPS, it still tells you of a power cut.

If you turn off the kind itself, that warning is off for all of them.

You get no notice in two cases:

- The laptop was already unplugged when the meters started.
- The laptop is plugged in, but its charger is too weak, for example during a game. It then uses its battery as well. You are told of that one when the battery is low.

### A power cut

You are told when a computer has run on its UPS for half a minute. A UPS that tests itself runs on its battery for some seconds, and that gives no warning. You are told again when the UPS is down to the same 20% as a laptop's battery, and at half of that.

- **On Windows,** this works with a UPS that is connected by USB, whatever the shape of its plug, and that Windows itself shows as a battery. Software from the maker of the UPS can take it over. Windows and the meters then no longer see it.
- **On Linux,** it works with a UPS that one of the programs NUT and `apcupsd` looks after on that computer, by USB, by serial cable or over the network. That program has to answer without a password.

Some UPS models do not say how full they are. For those you see "?" in place of the number. You are still told of a power cut, but not that the UPS is nearly empty.

### A low battery or a worn one

You are told of a low battery once at 20% and once at half of that, until it has been charged. This counts with the charger in too, if the charger gives less than the laptop takes.

You are told of a worn battery once, and only where the battery reports its wear.

## How often you are told

| What | How often |
|---|---|
| a computer that does not answer, a hot chip | at most once an hour |
| a disk, a RAID, a container | once a day while the trouble lasts, or at once if it gets worse |
| a full drive | once, and again only if it had enough space in between |
| what you have watched | once. Again only if it was well for more than ten minutes in between, and at most once an hour |

Trouble that was over for an hour and comes back counts as new. When the program starts again, it still knows what it has told you. Two things are different:

- If a chip is still too hot, you are told again.
- If a computer still does not answer, you are told only after it has answered and then stopped again.

When several things happen at once, they share a notice. What does not fit follows in another one ten seconds later.

## Dismiss a warning

Choose "Dismiss" at the end of a red line in the panel to be done with that warning. The line goes. There are no more notices, no triangle and no alert on your phone while that trouble lasts, also after a restart.

You can still read what it is about, in grey. The same is true of a kind that you turned off:

- in the panel, beside the graphs, at its widest and where there is space
- in full, when you rest the pointer on the CPU meter of the computer

### When a dismissed warning comes back

It comes back at once if it gets worse. Worse means one of these:

- Half of what was left on the drive or in the battery is gone too.
- A drive falls below the second of its two limits.
- A worn battery holds 10 points less.
- A temperature is 5 °C higher.
- A disk, a RAID, a container or your protection has gone from a problem to a failure.

It also comes back if the trouble was over for some time and starts again:

| Trouble | How long it has to be over |
|---|---|
| a computer that does not answer, a power cut | one minute |
| a disk or a RAID | until a reading in between has said that it is well, or until it was missing for some twelve minutes |
| anything else | five minutes |

A shorter pause counts as the same trouble.

The red line and the triangle come back at once. The notice comes only as often as [How often you are told](#how-often-you-are-told) says, unless the trouble got worse. So a trouble that comes and goes is not told more often because you dismissed it.
