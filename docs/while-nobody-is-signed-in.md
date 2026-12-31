# Share readings while nobody is signed in

The meters on Windows run only while somebody is signed in. After a restart, such as one for an update in the night, your other computers get no readings from this one until somebody signs in.

This guide helps you to add a small Windows service that answers in that time, and to remove it again. It works like the night porter of a hotel. It answers while nobody else is at the desk, and it steps aside when the meters are there.

The service is there only if you add it. It comes only with the download. The copy from the Microsoft Store cannot add it.

- [Think first: who can reach the address?](#think-first-who-can-reach-the-address)
- [Add the service](#add-the-service)
- [What the service gives](#what-the-service-gives)
- [When you change something](#when-you-change-something)
- [Remove the service](#remove-the-service), also by hand

## Think first: who can reach the address?

**There is no password, and the traffic is not encrypted.** That is the same as with the meters themselves. But the service answers around the clock, also when nobody is near the computer. Add it only if your own devices alone can reach that address, such as one on Tailscale. [Check who can reach the address](other-computers.md#check-who-can-reach-the-address) helps you to tell.

The firewall of Windows gets one rule. It lets others reach this service at this address and port, and nothing else. The rule is for networks that Windows calls private, and for a company's own. In two cases it is for public networks too:

- This computer is on a public network when you add, move or update the service.
- This computer does not have the address at that moment, for example because a VPN is off.

An update at the same address never takes public networks away. To have the rule made anew, remove the service and add it again.

## Add the service

**Before you begin:** the firewall service of Windows has to be running. While it is not, Windows can neither make nor remove the rule, and the service is not added.

1. [Share your meters](other-computers.md#step-1-share-the-meters-of-the-other-computer), if you have not done so yet.
2. If you use Tailscale, choose "Run unattended" in its preferences. Only then does it connect before anybody signs in. Without it, the service waits for the address and answers once it is there.
3. In the menu of the meters, show the meters and the temperatures that the service should share, and hide the others. The service shares what you show at the moment when you add it.
4. Right-click the meters.
5. Choose the line that begins with "Share at" and names your address.
6. Read the question.
7. Choose "Yes".
8. Approve the Windows prompt.

The service is called "Taskbar System HUD before sign-in". It is a copy of this program, kept in `C:\Program Files\Taskbar System HUD`, and it starts with Windows.

It runs under "Local Service", an account of Windows with very few rights. It reads none of your files, saves nothing, and accepts no commands from other computers. While your meters share, the service waits and reads nothing. When you close them or sign out, it answers again within a few seconds.

**If your other computers get no answer,** check these things:

- Is the computer on, and does it still have the same address?
- If you use Tailscale: did you choose "Run unattended" there?
- Does Windows call the network public now, though it was private when you added the service? If it is your home network, mark it as private in Windows.
- Does a company manage your computer? It can have set a policy, a rule of its own, that blocks the one in the firewall.

## What the service gives

The service gives the main readings:

- the use of the processor, the memory and the graphics chip
- how many processes run
- the speed of the network and the disks
- the space on the drives
- the temperatures that Windows, the graphics driver or the CPU temperature service gives
- the computer's name and the program's version
- how long the computer has been running
- whether a restart is waiting
- how full a battery is and whether it is plugged in

It says too that it answers in place of the meters. Your other computers then know that a reading is only missing. They do not take it as a sign that a problem is solved. They say: "Some readings are missing now."

**What is missing.** The power used, the waiting updates, the health of the disks, the wear of the battery, the top speed and what you have watched are missing until you sign in. The hardware address for the "Wake" button is not given either. Your other computers keep the one that they know.

If one of these had a problem before, your other computers wait until they can see it again. They do not repeat a warning that they have already given you, and a warning that you dismissed there stays dismissed. Only after a month without a sign-in may they give a warning once more.

A computer with an earlier version of this program does not know the service. It may give you the same warning a second time after you sign in.

**What you do not show.** The service goes by the meters and the temperatures that you show when you add it. What you do not show then is not given. That stays so when the service is moved or updated, also if you show it again in the meters. If you hide one of them later, the service still gives it until it is moved or updated. The menu says so, if you added the service yourself and your meters share at its address. To choose anew what it gives:

1. Remove the service.
2. Add it again.

**Limits.** The service does not know the limits that you set for warnings. It calls a drive low below 15% or 15 GB, and a battery at 20%. Those are the limits that this program starts with. The warnings on your other computers go by the limits that you set there.

## When you change something

| If you | this happens |
|---|---|
| save another address in "Settings" | You are asked once whether the service moves there too. The question says so if this computer does not have that address at the moment. |
| empty the address box | You are asked once whether to remove the service. |
| say No to either question | The service stays at the old address, and answers there at any hour. That is more than before: it steps aside only for meters that share at the same address. The menu names the old address. |
| install a newer version of the meters | You are asked whether to update the service as well. If you say No, the older one goes on working, and the menu says that it is older. |

There is one such service for the whole computer. It steps aside only for the meters of the person who added it.

## Remove the service

**Before you go back to a version earlier than 1.2.0,** remove the service. Such a version does not know it. Its meters cannot share at that address, and removing them leaves the service in place.

1. Right-click the meters.
2. Choose the line about the service. It has a tick. It begins with "Share at", as when you added it. If your meters do not share at that address now, it begins with "A service still shares" or "An older service still shares". If only parts of the service are left, it begins with "Remove what is left of the service".
3. Read the question.
4. Choose "Yes".
5. Approve the Windows prompt.

If the firewall service of Windows is not running, the service is removed and shares nothing. Its rule and its file stay until you choose the line in the menu again with the firewall service running.

If you use the Store copy, or if the line in the menu does not help, remove the service by hand.

### Remove the service by hand

You need to be an administrator of the computer. This also removes a service that another person on this computer added.

1. Open PowerShell as an administrator.
2. Run these four commands one at a time. Wait a few seconds after the first.

```
sc.exe stop TaskbarSystemHudBeforeSignIn
sc.exe delete TaskbarSystemHudBeforeSignIn
Remove-NetFirewallRule -DisplayName "Taskbar System HUD before sign-in"
Remove-Item "$env:ProgramFiles\Taskbar System HUD\taskbar-system-hud-before-sign-in.exe"
```

They do not touch the CPU temperature service or its file.
