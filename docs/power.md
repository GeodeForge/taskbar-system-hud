# The power your computer uses

This guide helps you to understand the power readings in the log, which are in watts, and to know how far you can trust them.

**The reading is an estimate. It is not measured at the socket.** It can easily be 25% too high or too low, and more on small or unusual computers. For a true reading, use a meter at the socket.

## Where you see it

The log also holds how much power the computer uses, in watts. The log window works out the energy used over the time you look at, in Wh or kWh.

Hardly any computer can measure all of the power it uses. Each place therefore says how the reading was made, or that it is an estimate:

- In the log window, a line under the graph's name says how it was made.
- The report and the Linux web page say that too.
- In the panel, a grey line at the right of a computer's graphs gives its power, where the panel is wide enough, and the panel says "about". The note over the CPU meter gives it too.
- In the CSV file, the heading says that it is an estimate.

Each other computer in your list works out its own power and shares it with its other readings. One with an earlier version sends none and leaves a gap.

## How it is made

There are three ways. Which one is used depends on what your computer can report.

| Way | Used for |
|---|---|
| Measured for the whole computer | a laptop on its battery, and a Linux server whose board has a power meter of its own |
| The chips report the power they use, and a typical amount is added for the rest | other computers whose chips report it |
| Rough, from the load alone | Raspberry Pi 3 B and 4 B |

### Measured for the whole computer

A laptop on its battery reports what the battery gives. That is all it uses, so nothing is added.

Some batteries report this wrongly, so the program compares it with how fast the charge falls. Where the two are near each other, it takes the battery's reading for the moment and corrects its size by that fall. Otherwise it goes by the fall alone. This takes some minutes on the battery. Until then, the next way is used.

### The chips and a typical amount

The processor and the memory report the power they use, where the computer lets Windows or Linux read it. So do most separate graphics cards from NVIDIA and AMD. On Windows, most computers need Windows 11 for this. On Linux, most computers need the [helper](linux.md#disk-health-containers-and-power) for the processor's reading.

The rest is the board, the fans, the disks and a laptop's screen. The program adds a typical amount for it:

| Computer | Added |
|---|---|
| with a separate graphics card | 25 W |
| without one | 15 W |
| a mini PC | 8 W |
| an All-in-One PC, for its screen | 20 W more |
| each hard disk | 5 W |
| each hard disk that sleeps, on Linux with the helper for disks | half a watt |
| a laptop | 8 W, until it has run on its battery for some minutes. By then it has learned its own amount, and the line under the graph's name says so |

At the end, 15% is added for what the power supply loses, but not on the battery.

### Rough, from the load alone

A Raspberry Pi 3 B or 4 B measures nothing, but its maker says what it uses when idle and when busy. The program takes a value in between, by how busy the processor is. It adds a fifth for the plug's own loss.

## Computers without a power reading

These have no power reading, because none is better than a wrong one:

- a server, unless its board has a power meter of its own. That means a computer built for a rack, a tower whose maker calls it a server, and any computer with more than one processor. Its fans and its board can use far more than any typical amount
- a virtual machine, whose readings can be those of the computer it runs on
- most small boards
- Windows on ARM while it is plugged in
- a computer whose processor does not report its power
- a computer with a separate graphics card that does not report its power

The power reading of a graphics card comes with the GPU meter. If you have such a card, show the GPU meter.

## What is not counted

- a screen with a plug of its own, speakers, and whatever else is connected to the computer
- what goes into a battery while it charges, as it is not what the computer uses

A desktop with many disks, fans or lights uses more than its allowance.

Energy is counted only for the time that was logged. Sometimes only part of that time has power readings, such as on a laptop that has them on its battery alone. The window then says for how long there was a power reading.
