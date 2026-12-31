# Get alerts on your phone from Windows

This guide helps you to send the warnings of the Windows meters to your phone. For the Linux version, read [Alerts on your phone, from Linux](linux-watch.md#alerts-on-your-phone).

Nothing is sent until you set this up. It uses [ntfy](https://ntfy.sh), a free program with an app for the phone. The computer sends each alert to an ntfy server, and the app on your phone gets it from there. You can use its public server, whose address is `https://ntfy.sh`, or run one of your own.

On a server, each message goes to a channel. A channel is like a mailbox with a name: the computer puts the alerts in, and your app looks there.

## Before you begin: who can read the alerts

- Each alert holds the name of the computer and what needs attention.
- Anyone who knows the address and the channel of an open server can read what is sent there. Choose a channel name that is hard to guess, above all on the public server of ntfy.
- With an address that begins with `http://`, the alert and the access token are not encrypted. Use it only on your own network or over Tailscale.

## Set it up

1. Install the ntfy app on your phone.
2. Make up a channel name that is hard to guess.
3. Follow that channel in the app.
4. On the computer, right-click the meters.
5. Choose "Settings".
6. On the "Alerts" card, choose "Phone".
7. Type the address of the ntfy server with the channel name behind it, such as `http://100.64.0.5:8090/hud-x7k2m9` for a server of your own, or `https://ntfy.sh/hud-x7k2m9` for the public one.
8. If the server asks for an access token, which works like a password, type it in the same window.
9. Choose "Send a test". It sends one test alert at once, before you save.
10. Choose "Save".

To stop the alerts:

1. Empty the address.
2. Choose "Save".

"Show a Windows notice when something needs attention", on the "Alerts" card, is for the notices of Windows and the gold triangle. It does not stop the alerts on your phone. You can have the notices without the phone, or the phone without the notices.

## Choose what is sent

Your phone is told about this computer, and about any other in the list that stops answering, since that computer cannot say so itself. To have the rest sent as well, turn on "Also send what the other computers in the list report".

You may get some things twice if a Linux computer in the list already sends its own alerts, or if two computers watch the same list. The simplest cure is to let one computer that always runs send for all of them, and to leave the phone's address empty on the others. A [Linux computer](linux-watch.md) can do that.

[Warnings](alerts.md) says what can be sent, and how to stop one kind.

## If the server cannot be reached

The program tries again every minute for six hours. After that, it sends the news afresh if the trouble still stands. What is over by then is not sent.

## Where the access token is kept

The token is in the Windows registry with your other choices, locked to your Windows account on this computer. It cannot be opened on another computer, or from another ordinary account. Programs that run under your account can still read it, and so can an administrator of the computer who sets out to.

If your Windows profile was moved to another computer, the token cannot be opened there. The program says so once, sends nothing, and asks for the token again in the same window.
