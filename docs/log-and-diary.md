# Keep a log and a diary

The meters show the last half minute and then forget it. This guide helps you to keep the readings, look back at them, and find out what changed and when. The parts about the windows are for Windows. The Linux version keeps the same log and diary, and shows them on [its web page](linux.md#see-the-meters-in-a-browser).

## Start the log

**Before you start:** the log is not encrypted, and anyone who can open your files can read it. It records the name of the network that you use, and a list of network names can show where a laptop has been. You can leave the names out.

1. Right-click the meters.
2. Choose "Settings".
3. Turn on "Keep a log of the readings".
4. If you do not want the names of your networks in it, turn off "Record the name of the network, such as your Wi-Fi". The rest is kept without them.

There is no log until you do this. The program sends the log nowhere by itself.

## What the log keeps

Every ten seconds the log takes one line of readings from the meters that you show:

- the average and the highest value of CPU, GPU and Net in those ten seconds, so that a short peak is not lost
- the use of RAM and of the graphics memory
- the number of processes
- the temperatures, if you show them
- the top speed
- an [estimate of the power](power.md) that the computer uses

It also records the names of your processor and graphics chip, and the connection that Net was reading: Wi-Fi, Ethernet or mobile, the network adapter, and the name of the network. For Wi-Fi, that is normally the name you chose it by, as Windows lists it.

How long the computer has been running and the speed of its disks are shown, but not logged. The program's own checks of the top speed are left out of the traffic.

Updates, containers, warnings and the space on the drives go into the [diary](#read-the-diary).

If other computers are in your list, their readings go into this log too, under the names they give. If two computers give the same name, they are told apart by their place in the list, as in "raspberrypi (2)". On a day when they never answered at the same time, the name has no number, and you cannot see which computer it was. If you can, give each computer a different name.

## Look at the log

1. Right-click the meters.
2. Choose "Show logs".

A window opens with one graph for each meter, one for the temperatures and one for the power, all on the same clock. It follows the light or dark setting of Windows and its accent colour.

![The graphs of the log window, drawn from made-up readings](../assets/logs.png)

| To | With the mouse | From the keyboard |
|---|---|---|
| move through time | drag | Left, Right |
| zoom in and out | turn the wheel over the point you want | Up, Down |
| go to the oldest or the newest reading | drag, or choose "Latest" for the newest | Home, End |
| read the values of a moment | point at a graph | |
| get the totals for a period | hold Shift and drag across the graphs | 1. Go to the graphs with Tab.<br>2. Bring the period into view with the arrow keys.<br>3. Press Space. |
| add another period, such as the same hour on another day | hold Ctrl and Shift, and drag | Ctrl and Space |
| clear the periods | | Esc |

The buttons above the graphs also zoom and move, and they choose which meters to show.

**The lines.** The line is the average, and the pale shade above it is the highest value. The CPU graph also shows the number of processes, on a scale of its own. In the Net graph, a thin upright line marks the moment when another connection took over.

**The totals.** A strip under the dates gives the average and highest reading of each meter over the period. It also gives how much was downloaded and uploaded, and for how much of the period there are readings. For several periods, it gives the totals for all of them together.

**Missing days.** If some days could not be read, because their folder is out of reach or in use, a line under the dates says so. They are not drawn as if nothing had been logged.

### Compare computers

If your log holds other computers, the list at the top has a tick box for each. Tick as many as you like. The graphs change as you tick.

- Each computer has its own colour. The colours repeat after ten computers.
- The second line of a computer is dashed: the upload in the Net graph, the GPU's memory, the GPU's temperature, and the number of processes in the CPU graph.
- All computers' numbers of processes are on one scale, with the number above the graph.
- The readings above a graph give each computer's value at the pointer, under its name.
- The shades of highest values and the top speed are left out while more than one computer is ticked, so that the lines can be told apart.
- Where the readings of two computers are alike, their lines overlap. The window says so above the graphs.
- Periods that you selected give the totals of each computer in turn.

A computer gives its number of processes from version 0.3.0 on. One with an older version has none, and neither have readings that were logged before.

### Save the readings for a spreadsheet

Choose "Save as CSV". This writes a plain file that any spreadsheet can open. Its columns are separated by commas. It holds the computers that are ticked, in the order of the list, for the periods that you selected. If you selected none, it holds everything in view.

If your spreadsheet shows everything in one column:

1. Import the file instead of opening it.
2. Choose the comma as the separator.

Every column of version 1.1.0 is where it was. After them comes the power that each computer used, and last what the diary notes of them at that time, in English.

Your log is yours, and you should not need our program to use it.

## Read the diary

Beside the readings, the log keeps a diary: one line, with its date and time, each time something changes. If you already keep a log, the diary starts with this version. It has no setting of its own.

In the log window, "Diary" opens it at the day you are looking at. "Earlier" and "Later" turn the page, and you can type a date.

The diary notes these things for your computer and for each one in your list, on Windows and on Linux:

- a warning begins or ends
- a computer stops or starts answering, or was started again
- updates or a restart begin to wait, or are done
- a service, the router, the internet or a device stops answering, or answers again
- protection goes off or on
- a disk or a RAID changes its health, or a disk has used another percent of its rated life
- the temperature of the processor or the graphics chip has stopped coming for ten minutes, for instance because the program that reads it was closed
- the free space of each drive, once a day
- another computer gets a new name. What is added up goes on under the new name

The times when this computer was asleep or shut down, or the program was closed, are noted as well.

### See a whole month

Choose "Month" in the diary. It adds up these things:

| Part | What it tells you |
|---|---|
| "Waiting now" | how long updates or a restart have been waiting, from when they were first seen |
| "Free space on the drives" | the free space, and in about how many days a drive is full if it keeps filling at this rate |
| "How much of a disk's rated life is used" | for some solid-state disks in Linux computers |
| "What did not answer" | how often and for how long each computer, the router, the internet and each watched device did not answer |
| "Top speed of the connection, as measured" | the lowest and highest measured, if you have that check |
| "How busy each computer was" | how many hours the processor and the memory were at 90% or more, and how much of the time the computer was nearly idle |
| "Quietest hours of the last four weeks" | up to three periods of the week in which processor and graphics had the least to do, for a restart or an update |
| "Temperature at the same load" | whether the processor or the graphics chip runs hotter than before |

The last two look back from today, so they stand only in the present month.

"Copy the text" copies it all, for instance for an email to your internet provider.

[How the month is worked out](#how-the-month-is-worked-out) says how far you can trust each number.

### How this computer had stopped

When this computer was started, the diary says how it had stopped: shut down normally, or without warning, as in a crash or a power cut.

- On Windows, it reads that from the System log of Windows.
- On Linux, the program leaves itself a small note when the system ends it. After a crash, that note is missing.

The note holds however long the computer was shut down. If you stopped the program yourself and the computer crashed later, that counts as a normal shutdown too, since the program was not there to see it. Where neither tells, the diary says that it is not known. Of the other computers it notes only that they were started.

An ordinary shutdown of Windows does not count as a new start, because Windows goes on counting the time from before it. "Restart" does.

## Decide how long the days are kept, and where

Today's part of the log is in the program's own folder. When a day is over, it is packed small and moved to the archive: a folder named `Taskbar System HUD` in your Documents, with a folder in it for this computer. It stays there when you remove the program, and both the Store copy and the download look for it there.

**If a service such as OneDrive or Syncthing copies your Documents folder, it copies these days too,** with the names of your networks if you record them. Choose another folder if you would rather it did not.

These are on the "Logs" card in "Settings":

| To | Use |
|---|---|
| choose how long each day is kept | "Keep each day for": days, months or years. It is one year unless you change it, and ten years at most. After that the day is deleted |
| choose another folder | "Change". The days already kept move with it |
| delete all the finished days at once | "Clear the archive". You are asked first, since this cannot be undone |

The diary is in the same folders. It is kept for as long as the log, and it is deleted with it.

### How much space the log needs

On our laptop the readings came to about 40 KB for a full day, so a year is about 15 MB. We worked that out from one hour of use, and yours may differ. Each other computer in your list adds up to about 40 KB a day. The settings window shows the estimate.

The diary came to about half a megabyte a year for each computer. That was a test with made-up changes, more than most computers have.

### If the folder cannot be reached

The folder may be, for example, on a drive that is not plugged in. Finished days then stay on this computer, and move there once it can be reached. Another drive with the same letter gets none.

### If two computers share a Documents folder

If they have the same name, each keeps a folder of its own there. The second has (2) after its name.

A small file in each folder, `computer.id`, says whose it is. It holds a number worked out from the one that Windows was given when it was installed, and nothing else.

A new installation of Windows gives a new number. If you keep a log, and a folder with this computer's name bears another number, you are asked once whether its days are yours. If you choose "Yes", they are shown again and new days join them.

### If you used an earlier version

- The times that you chose there still count until you choose anew. The time for the archive is added to the time for the log.
- Days that were to be kept for longer than ten years are kept for ten, and a notice says so once.
- The archive that the earlier version made is moved to the new place. Each day is compared with its copy before the old one is deleted.

This version writes the log in a new form. Read [Go back to an earlier version](install-and-update.md#go-back-to-an-earlier-version) before you update, if you may want to return.

## What is in the diary's files

Each day is a plain text file, such as `2026-12-24.diary.txt`, that any editor can open. It is not encrypted. It holds:

- the names of your computers, drives and disks
- the names of the services, containers and devices, as they were typed or found
- the address of a device, or an internet address, to which you gave no name
- for each computer in your list, a number worked out from its address, by which the diary knows it again when its name changes

The program does not send the diary to anyone by itself. The web page of the Linux version shows it to whoever can open that page. An assistant gets a part of it if you [connect one](assistant.md).

## How the diary counts

"No answer" is all that the program can know. It cannot tell whether a computer was shut down, asleep or behind a broken cable.

What is noted goes by the limits of your warnings, so the limits that you set count here too. A kind of warning that you turned off or dismissed is noted all the same. Turning a warning off means that you do not want to be told, not that it did not happen.

If something comes and goes all the time, it gets twelve lines a day. After that, one line an hour says how often and for how long.

### How the month is worked out

**"Free space on the drives".** The number of days is given only after two weeks of notes, and only when the drive fills evenly. It never looks further ahead than 60 days, or a third of the time that the drive was watched. If you clear a drive out, the count begins again.

**"How much of a disk's rated life is used".** This is only for solid-state disks in Linux computers with the [helper](linux.md#disk-health-containers-and-power), and only where the disk's own reading is certain. Those are disks with NVMe, and disks with SATA by Crucial, Micron, Samsung and Intel. Of the others nothing is said. Disks are told apart by their serial number. Where that is missing, several disks with one name are left out. 100% is the life that the maker promises. Many disks work long after it, so this is no warning.

**"What did not answer".** The longest time and a list are given too. The time that this computer slept or was shut down is not counted, and neither is a time of less than a minute without an answer. The diary says that something always answered only where it could be checked all the time that this computer was checking. Otherwise it says for how long it could not be checked. That happens to the internet and your devices while the router or this computer's own network does not answer. It happens to what another computer watches while no result comes from there. That computer may not answer, or its meters may not be running. It also happens to a computer that has not answered yet since the meters were started.

**"How busy each computer was".** Nearly idle means processor and graphics at 5% or less. Where the log has power readings, the diary also says about how much energy that idle time used. These are readings, not advice. You know best what a computer is for.

**"Quietest hours of the last four weeks".** An hour counts once it was logged in three of the four weeks. A quiet hour may still be in use, for example by a backup.

**"Temperature at the same load".** The last four weeks are compared with four weeks of a year ago or, without a log that old, of three months ago. Of the older weeks, every second day is used. Only hours at equal load are compared, at least twenty on both sides. A difference of less than 3 °C is called none. If this computer has another processor or graphics card than back then, the two are not compared. The log does not know that of other computers. Dust or a worn fan makes a chip hotter, but so does a warmer room. So this is no warning either.
