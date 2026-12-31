# Read the meters with other tools

This guide is for people who want Home Assistant, Prometheus or a program of their own to read the meters. You need a computer that [shares its meters](other-computers.md#step-1-share-the-meters-of-the-other-computer), on Windows or on Linux.

## Ask for the readings

The computer answers at `/now` with this second's readings as plain JSON, for instance at `http://100.64.0.5:8770/now`.

- Use the address that you gave in the settings, or the computer's own name. To any other name, such as one that your router made up, the program answers with a refusal. That keeps other sites out.
- Ask as often as once a second if you like. Every ten seconds is plenty for most uses.
- There is no password, and `/now` can change nothing.

Home Assistant can read it with its RESTful sensor. Prometheus can read it through an exporter that reads JSON.

A Home Assistant sensor for the processor looks like this:

```
sensor:
  - platform: rest
    name: Server CPU
    resource: http://100.64.0.5:8770/now
    value_template: "{{ value_json.cpu }}"
    unit_of_measurement: "%"
```

## The names in the answer

| Name | What it is |
|---|---|
| `version`, `host` | the program's version and the computer's name. On Windows, only the letters a to z, the digits and the hyphens of that name are given |
| `at` | when the readings were taken, in whole seconds since 1970 (UTC) |
| `cpu`, `ram`, `gpu` | use, in percent from 0 to 100: the processor with all its cores together, the memory, and the graphics chip |
| `ramUsed`, `ramTotal`, `gpuUsed`, `gpuTotal` | memory in use and in all, in bytes, for the computer and for the graphics chip |
| `cpuHeat`, `gpuHeat` | temperature, always in degrees Celsius |
| `down`, `up` | bytes a second received from and sent to the network, over the last second |
| `diskRead`, `diskWrite` | bytes a second read from and written to all disks together, over the last second |
| `processes`, `updates` | how many processes run, and how many updates are waiting |
| `restart` | `true` when a restart is known to be waiting, otherwise `false` |
| `uptime` | seconds since the last full start. Windows' fast startup does not count as one |
| `drives` | a list, each with `name`, `total` and `free` in bytes, and `low`: whether it is below the limits set on that computer, or, while nobody is signed in, below 15% or 15 GB |

## What we promise

From version 1.2.0 on, in every 1.x version:

- The address `/now` stays.
- The names in this table keep their names, their units and their meaning.

How a reading is measured may get better. New names may be added at any time, so skip those that you do not know. Anything in the answer that is not in this table, such as the estimated power, is there for our own meters and may change.

## When a reading is missing

A reading is `null` when it is not known, or when its meter or the temperatures are turned off on that computer. Allow for that. Only `restart` and `drives` are never `null`. They are then `false` and an empty list.

While nobody is signed in, a reading is also missing if it was turned off when [the service for that time](while-nobody-is-signed-in.md) was added, or when it was moved or updated later. It stays missing until the service is removed and added again.

## Good to know

- Where a computer has several graphics chips, only one is given.
- Find a drive by its name, not by its place in the list.
- The network and disk speeds are those of one second, so they do not add up to a day's traffic.
- In the lists of the Windows meters and the Linux program, any name will do. They look up the names in their lists and ask by the address. If the answer is a refusal, they ask by the name too, for a computer that is reached through another one.
