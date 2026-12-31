# Show the processor temperature

This guide helps you to get a temperature beside the CPU meter, and to remove the service that some computers need for it.

Windows has no simple way for a program to ask how warm the processor is. The meters look in four places and take the first that answers. You do not have to choose.

| Place | What you have to do |
|---|---|
| 1. Intel's own service, on many Intel laptops | Approve it once. See [Add the CPU temperature service](#add-the-cpu-temperature-service). |
| 2. AMD's graphics driver, on AMD processors with graphics built in | Nothing. |
| 3. MSI Afterburner | 1. Install it.<br>2. Run it.<br>See [Use MSI Afterburner](#use-msi-afterburner). |
| 4. The hottest temperature zone that Windows reports, which is usually the processor or close to it | Nothing. |

Some computers report a zone that never changes. The temperature from the fourth place therefore stays hidden until it has been seen to move by three degrees Celsius.

## If you see no temperature

1. Right-click the meters.
2. Open "Temperature". If "Off" is chosen there, choose °C or °F. The CPU meter has to be ticked too.
3. If the menu has the line "Get the CPU temperature (Windows asks for approval)", choose it. This adds the CPU temperature service.
4. If it has the line "Get the CPU temperature (opens a web page)" instead, your meters cannot add the service themselves. In the Store copy, follow [Add the service to the Store copy](#add-the-service-to-the-store-copy) if you have an Intel laptop.
5. Otherwise, use MSI Afterburner.

Where none of the four places answers, there is no temperature. That is most often a desktop computer without AMD graphics built in, and there Afterburner is the way to get one. To read such a chip directly, a program needs a driver with deep access to Windows. We would rather not ask you to install one for the sake of a number.

## Use MSI Afterburner

1. Start MSI Afterburner, and keep it running.
2. In its settings, under Monitoring, turn on "CPU temperature".

The meters only read what Afterburner shares. There is nothing to set up in them.

## Add the CPU temperature service

Many Intel laptops run a service from Intel called Dynamic Tuning, which already knows the temperature of the processor. Windows gives that reading to administrators only. A small service of ours therefore has to pass it on. Its advantage over Afterburner is that nothing else needs to be running.

### If you have the download

The setup offers the service to you, unless MSI Afterburner already gives the temperature. To add it later:

1. Right-click the meters.
2. Open "Temperature".
3. Choose "Get the CPU temperature (Windows asks for approval)".
4. Approve the Windows prompt. Windows asks once.

The program must be in a folder that only you can change, as the installed one is. If it is not, it says so and adds nothing.

### Add the service to the Store copy

1. Download `Taskbar-System-HUD-Temperature.exe` from the [Releases page](https://github.com/GeodeForge/taskbar-system-hud/releases/latest).
2. Open it. It is not signed, so [Windows may show a notice](install-and-update.md#if-windows-shows-a-notice). Smart App Control blocks it where that is on.
3. Choose "Yes".
4. Approve the Windows prompt. Windows asks once.

### What it adds to your computer

The Windows service is named "Taskbar System HUD temperature". It is a copy of this program, kept in `C:\Program Files\Taskbar System HUD`, and it starts with Windows.

While the meters show a temperature, it asks Intel's service for the reading every two seconds. It writes one number where the meters can see it. It has no network code in use, accepts no commands from other programs, and adds no driver. If your computer gives no reading, nothing is added.

A newer version of the meters leaves the service as it was. To update it:

1. Remove it.
2. Add it again.

## Remove the CPU temperature service

**Before you remove it:** everyone who uses the computer shares this service. Leave it in place if somebody else still wants the reading.

- **From the menu, in the download:**
  1. Right-click the meters.
  2. Open "Temperature".
  3. Choose "Remove the CPU temperature service (Windows asks for approval)".
- **With the small download:**
  1. Open `Taskbar-System-HUD-Temperature.exe` again.
  2. Choose "Yes".
  3. Approve the Windows prompt.
- **When you uninstall:** uninstalling the download offers to remove the service too. Uninstalling the Store copy does not.

### Remove it by hand

Use this only if you cannot remove the service from the menu.

1. Open PowerShell as an administrator.
2. Run these three commands one at a time. Wait a few seconds after the first, because Windows needs a moment to stop the service.

```
sc.exe stop TaskbarSystemHudTemperature
sc.exe delete TaskbarSystemHudTemperature
Remove-Item "$env:ProgramFiles\Taskbar System HUD\taskbar-system-hud-helper.exe"
```

The last command removes only this service's own file. Another file in the same folder belongs to the service that shares your meters [while nobody is signed in](while-nobody-is-signed-in.md).
