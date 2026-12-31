# Solve a problem

Find what you see in the first column. If the answer does not help, [tell us](#if-this-does-not-help).

## Installing

| What you see | What to do |
|---|---|
| Your browser asks whether to keep the file, or a blue notice says that Windows protected your PC | The download is not signed. [What the notice means](install-and-update.md#if-windows-shows-a-notice) helps you to decide. |
| Windows blocks the file and offers no way past | Smart App Control is on. [Use the Store copy](install-and-update.md#if-smart-app-control-blocks-the-download). |
| You installed the download and the Store copy, and only one shows its meters | That is as it should be. Only the one that was opened first shows them. Remove the one that you do not want. |
| You choose "Uninstall" in Windows Settings, and the meters open instead | Versions before 1.2.0 can do this.<br>1. [Install the latest version](install-and-update.md#install-the-download). You do not have to remove the old one first.<br>2. Choose "Uninstall" again. |

## The meters

| What you see | What to do |
|---|---|
| No meters on the taskbar | The taskbar may have no space. Click the small icon by the clock, or look for it under the ^ arrow. Narrow the meters: untick "Show graphs", or show fewer of them. |
| No meters on a second screen | The meters appear on the main taskbar only. |
| The meters do not start when you sign in | 1. Right-click the meters.<br>2. Tick "Start when I sign in".<br>The Store copy does not start by itself until you do. |
| The CPU reading differs from Task Manager | Task Manager also allows for changes in processor speed. |
| A dash in place of a GPU reading | There is no reading from the graphics chip. |
| No temperature beside CPU | [Show the processor temperature](processor-temperature.md#if-you-see-no-temperature). |
| "Some readings are missing now." | For another computer in your list, it can mean that [nobody is signed in there](while-nobody-is-signed-in.md). You do not have to do anything about that.<br>Otherwise a part of the computer, or its driver, has not answered for some time. Most other readings go on. If the message stays, restart the computer that it is about. |
| A red temperature | The chip is close to its limit. Red is a prompt to look and not proof of a fault. |
| A gold triangle | Something needs attention. Click the icon by the clock to open the panel. [Warnings](alerts.md) explains the red lines there. |
| An odd word in your language | You are reading a translation. [Choose English](meters-and-panel.md#choose-the-language), or tell us a better word. |

## Other computers

| What you see | What to do |
|---|---|
| "Settings" says that a computer answers but does not give its readings | Most often the port is that of another program. Check the port on that computer. |
| A Windows computer does not answer after a restart | Its meters start when somebody signs in. [While nobody is signed in](while-nobody-is-signed-in.md) describes a service for that time. |
| "Wake signal sent", and nothing happens | Check [what the other computer needs](other-computers.md#wake-a-computer-from-sleep). The signal reaches only your local network. |
| The menu says that a service shares more than you show now, or that it is older | 1. Choose that line to remove the service.<br>2. [Add it again](while-nobody-is-signed-in.md#add-the-service). |
| "This folder cannot be reached now", and the folder is in Documents | Windows may be keeping the program out of Documents. That protection is called "Controlled folder access". Finished days that have not moved there yet are safe. They wait in the program's own folder. Allow the program in Windows Security, under "Controlled folder access", or choose another folder in "Settings". |
| The log window says that some days could not be read | Their folder is out of reach or in use. [If the folder cannot be reached](log-and-diary.md#if-the-folder-cannot-be-reached). |

## Warnings and alerts

| What you see | What to do |
|---|---|
| The same alert twice on your phone | Two computers send it. [Let one computer send for all](phone-alerts.md#choose-what-is-sent). |
| No temperature warning | It needs the temperatures and the CPU or GPU meter. See [Temperature](alerts.md#temperature). |
| The router or a device is reported while a VPN is connected | [If you use a VPN](watch-more.md#if-you-use-a-vpn) explains when that happens. |
| A device is reported, but it works | It may answer no ping. [Give it a port](watch-more.md#devices). |

## Linux

| What you see | What to do |
|---|---|
| A setting that a guide names is not in your settings file | The file is from an earlier version. Add the line. |
| A computer in the list, or something that you watch, does not appear | The journal of the service says why: `sudo journalctl -u taskbar-system-hud`. |
| On Red Hat Enterprise Linux, a system based on it, Fedora or openSUSE: another device cannot open the web page, or a computer that lists this one gets no answer | The computer's own firewall may be blocking the port. The page has no password, so open the port only on a network where everyone may read the page. If your port is not 8770, use yours in these commands.<br>To open the port:<br>1. Run `sudo firewall-cmd --permanent --add-port=8770/tcp`.<br>2. Run `sudo firewall-cmd --reload`.<br>To close it again:<br>1. Run `sudo firewall-cmd --permanent --remove-port=8770/tcp`.<br>2. Run `sudo firewall-cmd --reload`. |
| Something that you watch is shown as not known | [Give a device a port](linux-watch.md#the-router-the-internet-and-your-devices), or check [the name of the service](linux-watch.md#services-and-programs). |

## If this does not help

Tell us in the [GeodeForge forum](https://github.com/GeodeForge/geodeforge/discussions), which all our products share. "Contact us" opens it at the posts about these meters. You find it at the top right of the settings window, the log window and the Linux web page.

1. Choose "Problems".
2. Fill in the short form: what you did, what you expected and what happened. An example helps.

**Everything in the forum is public,** so leave out anything private. A security problem should not go there. [SECURITY.md](../SECURITY.md) explains how to report one privately.
