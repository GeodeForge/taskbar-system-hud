# Watch services, programs, the network and protection

This guide helps you to have the Windows meters watch three more things, and tell you when one of them fails. On Linux, read [Watch from Linux](linux-watch.md).

Nothing here is watched until you ask for it, and none of it needs administrator rights.

1. Right-click the meters.
2. Choose "Settings".
3. On the "Alerts" card, choose "Watch".
4. Fill in what you want, as the next parts describe.
5. Choose "Check now" to see at once whether the names and addresses are right. It works before you save.
6. If you typed something, choose "Save". The switches are saved at once.

If you type more than eight names or eight devices, or give two devices one name, you are told what would not be watched. Nothing that you typed is saved until you have changed it.

## Services and programs

Type up to eight names, with commas between them, such as `Spooler, backup.exe`:

- **a Windows service**, by its own name or by the one that Windows shows
- **a program**, by its file name

Type a name just as Windows gives it, with all its marks, as in `MSSQL$SQLEXPRESS`. If the name that Windows shows has a comma in it, use the service's own name.

You get a notice when one has not been running for a minute, or for as long as you set under "Warnings". A service that is paused counts as not running.

## The network

You can have the router, the internet and up to eight devices watched. Each is asked every ten seconds with a ping, a short question that most devices answer. The meters show how long the answers take, and how many were lost in the last five minutes. You get a notice when one has not answered for three minutes.

If you carry a laptop from place to place, watch your devices from a computer that stays at home.

### The router

When the router stops answering, you are told only that, even if you did not ask for the router. Everything else is reached through it. When this computer has no network, you are told nothing.

A router that never answers a ping is shown as not known, not as a router that does not answer.

### The internet

The program asks `1.1.1.1`. While that does not answer, it asks a second address, `9.9.9.9`. The internet counts as not answering only when neither answers.

If you type an address of your own, only that one is asked. You are then told that this address does not answer, not that the internet is gone.

### Devices

Type each device by name or address. You can put a name of your own in front, as in `Printer=192.168.1.50`. Two devices need two names, or you could not tell which of them a notice means.

Some devices answer no ping. A Windows computer is one of them, unless it was set up to answer. Give such a device a port that it does answer at, such as `nas.local:445`.

A printer that sleeps may be mentioned now and then, at most once an hour.

### If you use a VPN

Many VPNs shut off the network around you while they are connected. What stops answering as a VPN connects is shown as not known. It stays so while that VPN connects again, unless the router answers none of these pings anyway.

Some VPNs give no sign that the meters could go by. One that was connected all along can shut off that network only later, as an exit node of Tailscale can. The router or your devices may then be reported although nothing is wrong with them.

## Protection

This shows whether your antivirus, the firewall, and BitLocker on the Windows drive are on. The meters only look, and never change anything.

- You get a notice when the antivirus or the firewall is off.
- You also get one when Windows says that the antivirus needs attention, for example because its lists are old.
- BitLocker is only shown.

It works with Microsoft Defender, and with any other antivirus or firewall that reports to Windows Security. What cannot be read is called not known, never on. Windows Server has no Windows Security Center, so the antivirus and the firewall are not known there.

## Good to know

- For the first five minutes after a computer starts, nothing counts as stopped or off, since much is still starting. On Windows, that also holds for the first five minutes after the meters start. After an ordinary shutdown, Windows goes on counting the time from before it.
- A computer in your list shows what it watches for itself, and its warnings reach you as its others do.
