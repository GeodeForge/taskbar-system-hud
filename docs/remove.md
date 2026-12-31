# Remove Taskbar System HUD

This guide helps you to remove the meters from Windows, and to decide what happens to your log and to the services that you may have added. For Linux, read [Remove the program from Linux](linux.md#remove-the-program).

## Before you begin: is there a service?

You may have added one or both of these Windows services. They can stay when the meters are gone.

- **"Taskbar System HUD temperature"** passes on the temperature from Intel's service. Everyone who uses the computer shares it, so leave it in place if somebody else still wants the reading.
- **"Taskbar System HUD before sign-in"** shares this computer's readings while nobody is signed in. If it stays, it goes on giving the readings at its address.

What happens to them depends on your copy. Each part below says it.

**The archive** is the folder with the finished days of your log. Unless you chose another place, it is in your Documents, in the folder `Taskbar System HUD`. In there, each computer has a folder with its own name. Today's part of the log is kept apart from it, in the program's own folder.

## Remove the download

1. Open Windows Settings.
2. Choose "Apps".
3. Choose "Installed apps".
4. Find Taskbar System HUD.
5. Choose "Uninstall".
6. If one of the two services is there, Windows asks for your approval to remove it as well. It asks only once if both are there.
7. If you have a log, you are asked whether to delete it as well, the archive included. Choose "No" to keep it.

**If the meters open instead,** your version is older than 1.2.0. Windows Settings cannot always remove such a version. To remove it:

1. [Install the latest version](install-and-update.md#install-the-download) over it.
2. Follow the steps above again.

The program, its shortcut, its entry in the list of programs that start with Windows, and your saved choices are removed.

**If you keep the log,** today's part joins the archive. If the archive cannot be reached, that part stays in the program's own folder, and you are told so. A later install can show it all again. If you had chosen another folder for the archive, choose it again there.

**If you do not approve the removal of a service,** you can choose to remove the meters alone. The service that shares your readings then goes on sharing them. [Remove the service by hand](while-nobody-is-signed-in.md#remove-the-service-by-hand) says how to stop it.

**If another person on this computer added the service that shares the readings,** it stays, and you are told so.

## Remove the Store copy

**Before you uninstall it:** Windows asks nothing about the log, and today's part of it is lost. To keep today's readings:

1. Right-click the meters.
2. Choose "Show logs".
3. Choose "Save as CSV". It writes a file for a spreadsheet.

**If you do not want the finished days to stay,** clear the archive before you uninstall. This cannot be undone:

1. Right-click the meters.
2. Choose "Settings".
3. On the "Logs" card, choose "Clear the archive".

You can also delete the folder with this computer's name in the archive. Leave the folders beside it. Other computers may keep their days there, for example if OneDrive copies your Documents. If two of your computers have the same name, choose "Clear the archive" instead, because it deletes only the days of this one.

**To uninstall it:**

1. Open Windows Settings.
2. Choose "Apps".
3. Choose "Installed apps".
4. Find Taskbar System HUD.
5. Choose "Uninstall".

This is what happens to your log:

- Your choices and today's part of the log go with the program.
- The finished days stay in the archive.
- Days that were still waiting to go to the archive go with the program. That can be a day that had only just ended, or days that waited because the folder could not be reached.

Uninstalling the Store copy does not remove a service. To remove the CPU temperature service, open its [small download](processor-temperature.md#remove-the-cpu-temperature-service) again. To remove the service that shares your readings, [remove it by hand](while-nobody-is-signed-in.md#remove-the-service-by-hand).

## Remove a copy that you did not install

If you chose "No" in the setup and opened the program from its file:

1. If you added the CPU temperature service, remove it from the "Temperature" menu.
2. If you added the service that shares your meters while nobody is signed in, choose its line in the menu to remove it.
3. If you ticked "Start when I sign in", untick it.
4. Right-click the meters.
5. Choose "Close the meters".
6. Delete the file.

Two things are left:

- Your saved choices are in the Windows registry, under `HKEY_CURRENT_USER\Software\Taskbar System HUD`.
- If you kept a log, today's part is in `%LOCALAPPDATA%\Taskbar System HUD\Logs`. The finished days are in the archive, in the folder with this computer's name, unless you chose another place.
