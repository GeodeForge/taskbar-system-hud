# Read and arrange the meters

This guide helps you to understand the readings on the taskbar, choose which ones you see and where, and use the panel that opens above them.

## What each meter shows

Each meter has its name over its reading, with a small graph beside it. The readings change once a second. The graphs show the last half minute or so, and they move at about thirty frames a second. The line in a graph is the average. The pale shade above it reaches the highest reading of each moment.

Point at a meter for a note with more readings.

| Meter | Its reading | In its note |
|---|---|---|
| CPU | the share of time that the processor was busy | the number of processes running, how long the computer has been running, how fast its disks read and write, and whether updates or a restart are waiting |
| RAM | the memory in use | the same in GB, out of the total |
| GPU | the load on the graphics chip | the graphics memory in use |
| Net | what arrives and leaves at this moment, in bytes per second | |

**CPU.** Task Manager also allows for changes in processor speed, so its reading can differ. The program only counts updates. It never installs one.

**GPU.** On an NVIDIA card, both readings come from the driver, for the first card only. On other chips they come from Windows. A chip with memory of its own is measured against that memory. A chip that borrows from RAM is measured against the share that Windows allows it. A dash means that there is no reading.

**Net.** The download is blue and the upload is orange. Net counts everything that passes through your network adapter, also a copy to another machine in your own home. Its graph uses a compressed scale, so that small traffic remains visible. A line at half height is therefore far less than half the speed. Net can also show [the top speed of your connection](top-speed.md).

### Temperatures

A temperature appears beside CPU and GPU where your computer gives one that can be trusted. The GPU temperature comes from the graphics driver, and some graphics chips do not report one. The CPU temperature can come from [several places](processor-temperature.md). Memory and network adapters have no temperature.

The colour shows how far the chip is from its limit:

| Colour | Meaning | If the program assumes a limit of 95 °C |
|---|---|---|
| Blue | cool | up to about 45 °C |
| Green | the lower half of the ordinary working range | from about 55 °C to 63 °C |
| Bronze | the upper half of the ordinary working range | from about 67 °C to 75 °C |
| Towards red | the last 20 degrees Celsius before the limit | red near 92 °C |

For the graphics chip, the limit is the one that its driver reports. Where there is none, and for the processor, the program assumes a cautious 95 °C. Red is a prompt to look and not proof of a fault. The number always stands beside the colour.

To choose °C, °F or neither:

1. Right-click the meters.
2. Open "Temperature".
3. Choose °C, °F or "Off".

Until you choose, the meters use the unit of your region.

## Choose which meters you see

1. Right-click the meters.
2. Tick or untick CPU, RAM, GPU or Net, one at a time.

At least one stays, so that there is always something to click. The program remembers your choices.

For readings without graphs, untick "Show graphs" in the same menu. The meters then take about half the space, and the temperatures move into the notes.

## Choose where they go

1. Right-click the meters.
2. Choose "Settings".

The first two lines under "Computers" are about this computer.

**"Where on the taskbar"** has three places:

| Choice | With the taskbar's icons in the centre | With the icons on the left |
|---|---|---|
| "taskbar left" | at the left edge | just after the icons |
| "taskbar center" | just before the Start button | in the middle of the taskbar, or as near it as the icons allow |
| "taskbar right" | just before the clock and the icons beside it | the same |

If the place you chose has no space, the meters move to where there is some.

**"This computer"** says how its meters look:

| Choice | What you see |
|---|---|
| "taskbar graphs" | the meters with their graphs |
| "taskbar, no graphs" | the meters without graphs |
| "mini bars" | a few small bars |
| "panel only" | nothing on the taskbar. The icon by the clock stays, and a click on it opens the panel |

### Mini bars

![Three computers as mini bars, one of them with the triangle that asks for attention](../assets/mini-bars.png)

"mini bars" shows a computer as small upright bars, with the first eight letters of its name under them. The bars are CPU, RAM, GPU, and then download and upload side by side.

- CPU and GPU take the colour of their temperature, from blue when cool to red near the limit. Without a temperature they are plain blue and orange.
- RAM is bronze. Download and upload are blue and orange, and they use the compressed scale of the Net graph. These are the colours of the log window too.
- A computer without a GPU reading has no GPU bar.
- Where two names begin alike, the last places go to the letters that tell them apart. For example, homeserver1 and homeserver2 read homeser1 and homeser2.

Point at the bars for the whole name and every reading. Mini bars show even when "Show graphs" is not ticked. Several computers fit as mini bars in the space that one takes with its graphs.

### When the taskbar is full

The meters look for free space and take only that. Until you choose a place, they go where most of their graphs fit:

- If your icons are in the centre, that is usually at the left, after the Windows widgets button if you use it.
- If your icons are on the left, that is beside the notification area, which holds the clock.

As space runs short, the graphs narrow, and after that only the numbers remain. If there is no space at all, the meters hide until there is some.

The meters appear on the main taskbar only.

### The icon by the clock

A small icon by the clock shows CPU, RAM and GPU as tiny bars. It stays there even when the taskbar has no space for the meters.

- Point at it for a note with the readings.
- Click it for the panel.
- Right-click it for the same menu as the meters.

Windows may first put a new icon under the ^ arrow by the clock. Drag it out onto the taskbar to keep it in view.

## Use the panel

Click the meters, or choose "Show all computers" from their menu. A panel opens above them with the latest readings of every computer in your list, also of those that you keep off the taskbar.

### What a row in the panel shows

- the meters of the computer
- under its name, the free space on its fullest drive
- at the right, up to three grey lines. They can give the speed of its disks, its battery and the estimated power it uses. They can also say how long it has been running, and whether updates or a restart are waiting. If you [have them watched](watch-more.md), they say too how long the router and the internet take to answer

Rest the pointer on the CPU meter for all of it. On a screen too narrow for the part at the right, that part is left out.

Whatever needs attention has a line of its own under the computer's row, in red after a gold triangle. There are up to six lines for each computer, at every width. A laptop that is unplugged has no such line and gives a notice only. [Warnings](alerts.md) says what these lines mean and how "Dismiss" works.

### Move it, size it and keep it open

| To | Do this |
|---|---|
| see more computers than the eight in view | Turn the wheel over the panel. |
| show more or fewer at a time | Drag the top edge. If your taskbar is at the top of the screen, drag the bottom edge. |
| make it wider or narrower | Drag either side, or a corner to change both. |
| move it | Drag it anywhere else. |
| keep it open | Turn on "Keep open" at its top. It then stays where you put it. |
| close it | Press Esc, or click somewhere else. |

As the panel narrows, each row shows less. First it shows everything, then the graphs without the readings at their right, then small bars beside the numbers, and at its narrowest the numbers alone.

The panel remembers its size. It always stays wholly on a screen, and it comes back onto one if a screen is unplugged.

### Use the panel from the keyboard

1. Press Windows and B.
2. Go to the program's icon with the arrow keys. If the icon is under the ^ arrow, open that first.
3. Press Enter. The panel opens with the keyboard in it. If it is open already, the same keys take you to it.

| Key | What it does |
|---|---|
| Tab, Shift and Tab | goes to the next button, or to the one before, and brings it into view |
| Enter or Space | presses it |
| Up, Down, Page Up, Page Down, Home, End | scrolls through the computers |
| Left, Right | makes the panel narrower or wider |
| Ctrl with Up or Down | shows fewer or more computers at a time |
| Esc | closes the panel |

A button can go away while you are on it, such as "Dismiss" on a warning that has just ended. Enter then does nothing until you press Tab again.

A panel that you open with the mouse takes the same keys. Only moving the panel to another place needs the mouse.

## Choose the language

The menus and windows appear in Chinese (simplified), English, French, German, Japanese or Spanish. The program takes whichever of them comes first in the languages that Windows uses for its own display. If none of them is there, you see English.

To read English instead:

1. Right-click the meters.
2. Choose "Settings".
3. Choose "English" beside "Language".

Every open window, the menu, the notes and the notices change at once. "Same as Windows" brings your language back. The names CPU, RAM, GPU and Net are the same in every language.

If you use the program in a language other than English, you are reading a translation. The English is shown as well in the places where a mistake could do harm:

- under the heading "Share these meters"
- under the switch that lets other computers wake this one
- under each button and question that deletes from the log

If a word reads oddly in your language, we would be glad of a better one. Post it in the [GeodeForge forum](https://github.com/GeodeForge/geodeforge/discussions), and quote the words as they appear.

The messages of the Linux program in a terminal are in English only. Its web page follows the language of your browser.

## How "Settings" saves your choices

In "Settings", and in the windows that open from it, a switch or a choice is saved the moment you change it.

"Save" is only for the addresses and numbers that you type, and for the choices that go with them, such as days, months or years beside "Keep each day for". It is grey until there is something to save, and it leaves the window open. If you close a window with something typed and not saved, you are asked first. "Cancel" leaves it unsaved without asking.

If Windows cannot save a switch or a choice, it goes back to what it was, and you are told.

Press Alt to see the underlined letters that reach each setting from the keyboard. The window says so at the bottom.

## What the meters cost to run

On the 16-thread laptop on which the program was developed, it used about 0.2% of the processor and 31 MB of memory of its own, with or without the log. The log window is a separate run of the program. It uses 70 MB or so, which are given back when you close it. The CPU temperature service, if you add it, takes about 13 MB more.

Windows does a little more work to draw the moving graphs, so the GPU meter may rest a few points above zero. Your own readings will depend on your computer.
