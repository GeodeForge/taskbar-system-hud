# Install and update Taskbar System HUD on Windows

This guide helps you to choose a copy, install it, try it without installing it, and move to a newer or an earlier version. For Linux, read [Install and use it on Linux](linux.md).

You need 64-bit Windows 11. The meters themselves need no administrator approval.

## Choose a copy

There are two copies of the same program, at the same version. Install one or the other. If both are installed, only the one that was opened first shows its meters.

| | Microsoft Store | Download |
|---|---|---|
| Suits | most people, and every computer where Smart App Control is on | people who want the service that shares the meters while nobody is signed in |
| Signed | yes, by Microsoft after testing | no, so Windows may show a notice |
| Updates | the Store installs them | you download the new version and open it |
| Starts when you sign in | only after you tick "Start when I sign in" in its menu | yes, unless you untick that line |
| Shows the temperature that comes from Intel's service | yes, after you open a [small download](processor-temperature.md#add-the-service-to-the-store-copy) once | yes, the setup offers it |
| Can answer [while nobody is signed in](while-nobody-is-signed-in.md) | no | yes, if you add the service |
| Where it keeps its choices and today's part of the log | in a place of its own, which Windows deletes when you uninstall it | in the Windows registry and in a folder of your account |

The Store does not take a program that asks for administrator rights. That is why the Store copy cannot add the two Windows services itself.

Each copy has its own settings. While both are installed, the Store copy may also show settings of the download, where it has none of its own. Those are gone when you remove the download.

Both copies keep the finished days of the log in the same folder in your Documents. Neither copy sees today's part of the other's log.

**If you remove the download,** you are asked whether to delete the log. "Yes" deletes the finished days of both copies. Choose "No" to keep them.

**If you remove the Store copy,** you are not asked. Today's part of its log is lost, and so are finished days that have not moved to your Documents yet. If you need them, [save them first](remove.md#remove-the-store-copy).

If you have both copies:

1. Remove the copy that you do not want.
2. Set up the copy that you keep.

The download may have added the service that shares your meters while nobody is signed in. The menu of the Store copy then says so, and shows you how to remove it.

## Install from the Microsoft Store

1. Open [Taskbar System HUD in the Microsoft Store](https://apps.microsoft.com/detail/9N58RMBZDKN0), or search for the name in the Store app. The publisher is shown there as Geode Dev.
2. Choose "Install".
3. Open the program.
4. If you want the meters each time you sign in:
   1. Right-click the meters.
   2. Tick "Start when I sign in".

Windows shows no notice about this copy, because Microsoft has tested and signed it.

## Install the download

1. If you are not sure which processor you have, look it up:
   1. Open Windows Settings.
   2. Choose System.
   3. Choose About.
   4. Look at "System type".
2. Download the setup from the [Releases page](https://github.com/GeodeForge/taskbar-system-hud/releases/latest):
   - `Taskbar-System-HUD-Setup.exe` for most computers
   - `Taskbar-System-HUD-Setup-ARM64.exe` for a computer with an ARM processor, such as a Snapdragon laptop
3. Double-click the file. If Windows shows a notice, read the next part first.
4. Choose "Yes". The meters appear on the taskbar, and they will be there each time you sign in. There is nothing else to set up.
5. On many Intel laptops you are then asked whether to show the processor temperature as well. Choose "Yes" if you want to see how warm the processor is. If you choose "No", nothing is added. You can add it later from the "Temperature" menu, which offers it while the meters show no processor temperature. You are not asked if MSI Afterburner is running and already gives the temperature.
6. If you chose "Yes", approve the Windows prompt.

The download is installed for your Windows account only, in `%LOCALAPPDATA%\Programs\Taskbar System HUD`. You also find it in the Start menu.

If you do not want the meters to start when you sign in:

1. Right-click the meters.
2. Untick "Start when I sign in".

### If Windows shows a notice

The download is not signed, and few people have downloaded it yet. Two notices are therefore possible:

- Your browser may ask whether you want to keep the file.
- Windows may show a blue notice that it protected your PC.

If you are comfortable going ahead:

1. Select "More info".
2. Select "Run anyway".

If you would rather not run a program that you did not build, use the Store copy, or [build it yourself](build-and-check.md) with one command.

### If Smart App Control blocks the download

Some newer Windows 11 computers use a stricter protection called Smart App Control. Where it is on, Windows blocks unsigned programs such as this one and offers no way past the notice. We do not suggest that you turn that protection off for the sake of some meters. Use the Store copy there, which is signed.

## Try it without installing it

1. Open the setup.
2. Choose "No". The meters open once, from wherever the file is, and nothing is installed.
3. If you like them:
   1. Right-click the meters.
   2. Choose "Install and start when I sign in".

You can also keep the program in a folder of your own instead of installing it. **Do not use a new folder at the top of a drive for that.** Windows usually lets every account on the computer change the files there, so another person could replace the program that you run.

## Move to a newer version

**Before you move to version 1.2.0:** this version writes the log in a new form, which an earlier version cannot read. If you have the download and may want to go back, [make a copy of your log first](#go-back-to-an-earlier-version). This version also moves the days of your log to your Documents folder. You can [choose another folder](#choose-another-folder-before-the-days-move) before that happens.

- **Store copy.** The Store updates it, and you do not have to do anything. If you turned automatic updates off there, a notice tells you after a few days that a newer version is waiting. If you do not want that notice, untick "Tell me when there is a new version" in the menu.
- **Download.** Your choices and your log are kept, and a notice says once what is new.
  1. Download the new version.
  2. Open it in the same way.

  If you want to hear of new versions:
  1. Right-click the meters.
  2. Tick "Tell me when there is a new version". The program then asks GitHub once a day.

Two things are not updated with the meters:

- The CPU temperature service stays as it was. To update it:
  1. Remove it.
  2. Add it again.
- If you added the service that shares your meters while nobody is signed in, you are asked whether to update it too.

An assistant that reads the log loses its connection when you update. Restart the assistant to bring it back.

## Go back to an earlier version

If you have the program from the Microsoft Store, you cannot go back to an earlier version.

**Before you update from a version earlier than 1.2.0**, make a copy of your log. Until then, all of its days are in the folder `Logs`, so a copy of that folder is enough. After the update, the days move and change, and a copy made then is not enough.

1. Right-click the meters.
2. Choose "Close the meters".
3. Press the Windows key and R together.
4. Type `%LOCALAPPDATA%\Taskbar System HUD`.
5. Press Enter. A folder opens. If Windows cannot find it, or if it has no folder `Logs` in it, you have no log, and there is nothing to copy.
6. Click the folder `Logs` once.
7. Press Ctrl and C together.
8. Click an empty place on your desktop, or open another folder for the copy.
9. Press Ctrl and V together. The copy appears there.

On Linux:

1. Stop the service with `sudo systemctl stop taskbar-system-hud`.
2. Copy the folder `/var/lib/taskbar-system-hud/Logs`. If you run the program without the service, the folder is `~/.local/share/taskbar-system-hud/Logs`.

**To go back:**

1. If you added the service that shares your meters while nobody is signed in, [remove it](while-nobody-is-signed-in.md#remove-the-service). A version before 1.2.0 does not know it. Its meters could not share at that address, and removing them would leave the service in place.
2. Right-click the meters.
3. Choose "Close the meters".
4. Open the folder `%LOCALAPPDATA%\Taskbar System HUD` again, as above.
5. If there is a folder `Logs`, give it another name, such as `Logs-new`.
6. Copy your own copy there. Its name has to be `Logs`.
7. Download the earlier version from the [Releases page](https://github.com/GeodeForge/taskbar-system-hud/releases), which has them all.
8. Install it.

On Linux, stop the service, put your copy in the place of the log folder, and install the earlier version.

The earlier version shows the days up to your update. It keeps them only as long as its own settings say. It does not read the diary, and it does not look in your Documents folder.

### What happens to the days of an earlier version

This version reads every day that an earlier version logged. Those days hold no power readings.

It writes its own days in the new form, which holds the power readings. Some older days are also written in that form:

- On Windows, your older days change when they move to your Documents folder, about ten minutes after this version first starts. If the log is off, they stay where they are until you turn it on or choose another folder.
- On Linux, only the days in the log's old folder, `Archive`, and the last day that the earlier version logged change.

No day is lost. But a day in the new form cannot be changed back for an earlier version.

### Choose another folder before the days move

On Windows, the finished days go to a folder named `Taskbar System HUD` in your Documents, with a folder in it for this computer. If a service such as OneDrive copies your Documents, it copies these days too. To send them somewhere else from the start, do this within the first ten minutes after the new version opens:

1. Right-click the meters.
2. Choose "Settings".
3. On the "Logs" card, choose "Change".
4. Choose a folder.

You can also do this later. The days already kept then move to the new folder, but a service such as OneDrive may have copied them by then.
