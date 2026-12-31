# See your other computers

This guide helps you to see up to sixteen other computers, Windows or Linux, beside your own. It also shows how to wake one of them from sleep.

Each other computer shares its meters at an address. You type that address on the computer where you want to see them. This guide goes through it in this order:

1. [Find the address of a computer](#find-the-address-of-a-computer).
2. [Check who can reach the address](#check-who-can-reach-the-address).
3. [Share the meters of the other computer](#step-1-share-the-meters-of-the-other-computer).
4. [List it on the computer where you want to see it](#step-2-list-it-on-the-computer-where-you-want-to-see-it).

**Before you share:** there is no password, and the traffic is not encrypted. Give an address that only your own devices can reach, such as one on Tailscale, a private network between your devices. Never give one that the internet can reach. [What a computer gives when you share it](privacy.md#what-others-can-read-when-you-share) lists what can be read there.

## Find the address of a computer

Do this on the computer that is to share its meters. The address has two parts with a colon between them, such as `100.64.0.5:8770`:

- **The number of the computer** in your network, here `100.64.0.5`.
- **A port**, here `8770`. A computer has many ports, like the doors of a building. Each program that answers has a port of its own.

**To find the number on Windows:**

1. Press the Windows key and R together.
2. Type `cmd`.
3. Press Enter. A window for commands opens.
4. Type `ipconfig`.
5. Press Enter. A list of the computer's networks appears.
6. Find the part for the network that you want to use:
   - **With Tailscale,** it is the part with Tailscale in its heading.
   - **On a home network,** it is the part for Wi-Fi or Ethernet that has a number beside "Default Gateway".
7. Write down the number beside "IPv4 Address" in that part.

**For the port,** use 8770, as in the examples of the program. If another program on that computer uses it at the same address, "Settings" says that the address could not be used. In that case, take another number up to 65535, such as 8771.

**On Linux,** the address is the one that you give the [web page](linux.md#see-the-meters-in-a-browser).

On a home network, the router can give a computer another number later. If the other computers stop getting an answer, look the number up again.

## Check who can reach the address

There is no password, so this decides who can read the meters. Look at how the number begins:

| The number | Who can reach it |
|---|---|
| begins with 100. and stands under Tailscale in the list | The devices in your Tailscale network, wherever they are. Tailscale encrypts what passes between them. If you let other people into that network, they can reach it too. |
| begins with 192.168., with 10., or with 172.16. to 172.31. | Every device in the same network, also those of your guests. The internet cannot reach it, unless somebody has set up the router to pass it on. The traffic is not encrypted. |
| begins in another way | The internet may be able to reach it. Do not use it. |

Use the second kind only at home, in a network where you know every device. Do not share your meters in the network of a hotel, a café or an office.

[Tailscale](https://tailscale.com) is a separate program by another maker. You install it on each of your computers.

## Step 1: share the meters of the other computer

**On a Windows computer:**

1. Right-click the meters.
2. Choose "Settings".
3. Under "Share these meters", type the address with its port, such as `100.64.0.5:8770`.
4. Choose "Save".
5. If Windows asks whether to allow the program on your network, allow it. Without that, your other computers may get no answer.

The menu of the meters then says "Sharing these meters at" and the address. If the address cannot be used, the window says why.

**On a Linux computer,** set [`WebAddress`](linux.md#see-the-meters-in-a-browser). The computer then shares its meters at the address of its web page.

## Step 2: list it on the computer where you want to see it

1. Right-click the meters.
2. Choose "Settings".
3. Under "Computers", type the address with its port. The list shows three at a time under this computer's own line. To reach the rest, turn the wheel over the list, or use the up and down arrow keys in an address box.
4. Beside each address, choose how the computer is shown.
5. Choose "Save".

| Choice | What you see |
|---|---|
| "taskbar graphs" | the meters on the taskbar with their graphs, as long as there is space |
| "taskbar, no graphs" | the meters on the taskbar without graphs |
| "mini bars" | a few small bars on the taskbar |
| "panel only" | nothing on the taskbar. You find the computer in the panel, one click away |

A taskbar has space for two or three computers beside your own. Choose "panel only" for the rest.

To remove a computer:

1. Empty its box.
2. Choose "Save".

If a computer in the list answers but does not give its readings, "Settings" names it and says what to do. Most often the port is that of another program.

## What you see on the taskbar

Each computer sits on a tile of its own, with its name on the left. Mini bars have no tile, and their name is under them. A computer that has not answered yet is called by its address until it does.

If there is not enough space, this happens in order:

1. The computers are shown without tiles.
2. Those marked "taskbar, no graphs" are left off.
3. The others are left off one at a time, from the last in the list.

A computer that is shut down or stops answering leaves the taskbar after half a minute. It comes back as soon as it answers. Any computer that is left off the taskbar is still in the panel.

If you keep a [log](log-and-diary.md), it records the readings of the other computers too. The [report, and the connector for an AI assistant,](assistant.md) include them as well.

## What the meters send to the other computers

The meters ask each computer for its readings once a second. They send nothing about your own computer. They go straight to each address, because it is meant to be one on your own network. If Windows is set to use a proxy, a computer that passes traffic on, they ignore it.

## After a restart

The meters start when somebody signs in to Windows. A Windows computer that was restarted therefore gives no readings until then, and the others show it as not answering. A small service can answer in that time. See [While nobody is signed in](while-nobody-is-signed-in.md).

## Wake a computer from sleep

When a computer in your list does not answer, the panel can offer a "Wake" button. It sends the usual wake signal, called Wake on LAN.

1. Allow it on the computer that you want to wake. Look for "Wake on LAN" in the settings of its network adapter and in its BIOS. The BIOS is the page of settings that a computer offers before Windows starts.
2. Make sure that your meters can learn its hardware address, the fixed number of its network adapter. The next part describes how. They learn it while that computer is awake.
3. When the computer is asleep, open the panel.
4. Choose "Wake".

The panel says that the signal was sent. Whether it worked shows when the computer answers.

**Limits:**

- The signal reaches only your local network. It does not wake a computer that you reach through Tailscale from somewhere else.
- Many computers can be woken over a cable and not over Wi-Fi.

### How the meters learn the hardware address

Where both computers are on the same local network, Windows finds the address. This does not work if the computer is listed by an IPv6 address, the longer kind with several colons.

Otherwise, let the other computer share it:

- **On Windows:** turn on "Let them wake this computer from sleep" under "Share these meters" there.
- **On Linux:** write `ShareWake = 1` in the settings.

The hardware address is not shared until you do this, because it tells one computer from every other.
