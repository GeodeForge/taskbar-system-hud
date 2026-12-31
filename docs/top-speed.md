# Show the top speed of your connection

This guide helps you to see how fast your connection can download, as a dotted line in the Net meter, and to control how much data that uses.

**The only way to measure a connection is to use it.** Each check downloads from Cloudflare's speed test service at speed.cloudflare.com. If your data is limited, read [How much data it uses](#how-much-data-it-uses) first. As with any download, Cloudflare sees your internet address.

No check is made until you ask for it.

## Start it

1. Right-click the meters.
2. Tick the line that begins with "Show top speed on the Net meter".

In "Settings", the same choice is "Show the top speed on the Net meter".

The program then checks when it starts, and at the top of every hour. A start within the same hour uses the last result. If a check breaks off part way, the program waits for its next turn before it tries again.

On Linux, read [Top speed on Linux](linux.md#top-speed-on-linux).

## How much data it uses

A check stops as soon as the speed is level, so a slower line uses less:

| Your line | One check uses |
|---|---|
| 100 Mbit/s | some 30 MB |
| 400 Mbit/s | about 40 to 75 MB |
| any | never more than 150 MB |

In a full day, the regular checks can use at most 3.6 GB if there is one every hour, and 21.6 GB if there is one every ten minutes. Checks that you start yourself come on top.

To choose how often it checks:

1. Right-click the meters.
2. Choose "Settings".
3. Type a number of minutes or hours.
4. Choose "Save".

Once an hour is enough for most people. The window shows how much the last check used and what that comes to in a full day. Before there has been a check, it shows the most it can be.

### Limited data and phone hotspots

The regular check is skipped when Windows marks the connection as metered. Windows does not always recognise a phone hotspot. If the data of that network is limited, mark it as metered yourself.

**A check that you start yourself runs on any connection, and uses data in the same way.** You start one when you:

- choose "Check the top speed now (uses up to 150 MB of data)"
- turn on the top speed line
- bring Net back while that line is ticked

## What it learns from your own downloads

Between checks, the program also learns from your own downloads. This uses no data of its own. If one runs faster than the known top speed for some seconds, the line moves up to it. It stays there for a day at most, and only on the same connection.

Net cannot tell a download from a copy that comes from another computer on your own network, such as a NAS. The program therefore learns nothing while your computer is connected to one. Where such a connection is always open, only the checks count.

A copy that comes in another way, such as into a virtual machine, can still be taken for a download. "Check the top speed now (uses up to 150 MB of data)" sets the top speed right.
