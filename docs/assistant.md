# Let an assistant read the log

You may like to ask an AI assistant on your computer how busy it was last night, or whether its memory was full. This guide helps you to connect one to your log, and to make the same report for your own scripts. You need a [log](log-and-diary.md) for the report. To ask about this moment, you need no log.

## Before you connect one: what leaves your computer

An assistant usually sends what it reads to the company that runs it. The readings and names in the report would leave your computer that way.

**The report gives:**

- the average and highest use of CPU, RAM and GPU, and the time that RAM was nearly full
- the number of processes, and the temperatures
- the estimated power and the energy used
- the gaps when nothing was logged
- a part of the diary: what changed, what did not answer and for how long, what is waiting, the free space on the drives, and how busy each computer was
- in a report of more than two days, also the quietest hours and the comparison of temperatures
- the names of your computers, drives, disks, services, containers and devices. If you gave a device or an internet address no name, its address is there instead

**It leaves out** the name of the network, because that can show where a computer is, and the network speeds. It also does not say which program kept the computer busy.

The connector can read the log and a part of the diary, and nothing else. It cannot change your settings, and it opens no network connection. It works by the Model Context Protocol, a common way for assistants to read from other programs. Nothing is connected until you connect it yourself.

## Connect Claude Code

1. Open PowerShell from the Start menu.
2. Run the command below that fits your copy. It adds the connector for your account.

If you have the download:

```
claude mcp add --scope user taskbar-system-hud '--' "$env:LOCALAPPDATA\Programs\Taskbar System HUD\taskbar-system-hud.exe" --mcp
```

If you have the copy from the Microsoft Store:

```
claude mcp add --scope user taskbar-system-hud '--' "$env:LOCALAPPDATA\Microsoft\WindowsApps\taskbar-system-hud.exe" --mcp
```

## Connect another assistant

Other assistants ask for a command and its arguments:

- The command is the program's file, in the folder that the command above for your copy names. On Linux, it is `taskbar-system-hud`.
- The argument is `--mcp`.

## Ask your question

Ask in plain words, for example "what did my computer do between nine and noon?"

The assistant can ask for one computer alone, by the name that the report gives it, such as "nas" or "raspberrypi (2)", or "this computer".

The report that the connector gives is in English whatever your language, because assistants read it best that way.

**If the assistant no longer reaches the log:** the connector closes when you update or remove the meters. After an update, restart your assistant to bring it back.

## Ask about this moment

The report is about the time that was logged. An assistant can also get the readings of this second. For this, it has to be able to run commands on your computer, as Claude Code can. It asks a computer that [shares its meters](other-computers.md#step-1-share-the-meters-of-the-other-computer). Sharing has no password, so first [check who can reach the address](other-computers.md#check-who-can-reach-the-address).

**The assistant reads more this way than the report gives,** and usually sends it to the company that runs it:

- the speed of the network, and the top speed if you show it
- the model and health of every disk, with a short number that tells two disks of one model apart. On Linux, this needs [the helper](linux.md#disk-health-containers-and-power), a second small service
- every service and program that you watch, and whether it runs
- whether the antivirus, the firewall and BitLocker are on, if you watch them on Windows. The report mentions them only when that changes, or if one of them was already off at the first check
- the hardware address, which is the fixed number of the network adapter, if you turned on "Let them wake this computer from sleep", or `ShareWake` on Linux
- on Linux, the name of the processor, the network adapters with their drivers, and which warnings you turned off

"What is sent and what is kept" has the whole list, for [Windows](privacy.md#what-others-can-read-when-you-share) and for [Linux](privacy.md#what-others-can-read-on-its-page). To send less, ask about the log only.

The computer that the assistant runs on has to be able to reach the address. Give the address in your question, with `/now` at its end, for example: "Get http://100.64.0.5:8770/now with curl and tell me how busy that computer is." The program curl fetches what is at an address.

[Read the meters with other tools](read-with-other-tools.md) explains the main names in the answer.

## Ask while you are away

An assistant that runs in the cloud cannot reach an address that only your own devices can reach. Let the assistant on your computer answer instead. For Claude Code, [Remote Control](https://code.claude.com/docs/en/remote-control) does this: you write on your phone or in a browser, and Claude Code answers from your computer. Turn on Remote Control first. Its own guide says how, and which Claude plans have it.

That computer has to stay on and awake, and Claude Code has to stay open on it. Never share your meters at an address that the internet can reach.

## Make the report yourself

The same report is there for your own scripts. It does not show by itself in a console window, so pass it on with a pipe:

```
& "$env:LOCALAPPDATA\Programs\Taskbar System HUD\taskbar-system-hud.exe" --report --hours 24 | Out-String
```

| To | Do this |
|---|---|
| save it in a file | Write `\| Out-File report.txt` in place of `\| Out-String`. A plain `>` leaves an empty file in PowerShell. |
| choose the time | Write `--from "2026-12-17 09:00" --to "2026-12-17 18:00"` in place of `--hours 24`, in your local time. |
| report one computer alone | Add its name, as in `--report --computer nas`. |

This report is in your language where the console can show its letters, and in English where it cannot. If you chose "English" beside "Language" in "Settings", it is in English too.

On Linux, the command is `taskbar-system-hud --report --hours 24`.
