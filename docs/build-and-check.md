# Build and check the code

This guide is for people who want to build the program themselves, or read the code to check what we say about it.

## Build it on Windows

You will need 64-bit Windows 11 and [Rust](https://rustup.rs) with the Microsoft C++ build tools.

```
cargo build --release
cargo test
```

The finished program is `target\release\taskbar-system-hud.exe`. The download is the same program under a friendlier name.

### For a computer with an ARM processor

1. Add the ARM64 build tools in the Visual Studio Installer.
2. Run `rustup target add aarch64-pc-windows-msvc`.
3. Build with `--target aarch64-pc-windows-msvc`.

## Build it for Linux

The Linux program builds from the same source:

| For | Command |
|---|---|
| Intel and AMD | `cargo build --release --target x86_64-unknown-linux-musl` |
| ARM | the same, with `--target aarch64-unknown-linux-musl` |

To build the ARM one on Windows, first set the environment variable `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER` to `rust-lld`.

## Where to begin reading

We invite you to double-check our work.

### What reaches the network

| File | What it does |
|---|---|
| `src/speed.rs` | holds the code in the Windows program that reaches the internet or your phone's server, except for the pings and connections of what you have watched |
| `src/watched.rs`, `src/ask.rs` | the pings and connections of what you have watched |
| `src/phone.rs` | sends alerts. On Windows it uses `src/speed.rs` |
| `src/news.rs` | asks GitHub about new versions, through `src/speed.rs`, and asks the Store through Windows |
| `src/now.rs` | asks another computer for its readings, on both systems |
| `src/remote.rs` | does so for the computers in the list, on Windows |
| `src/share.rs`, `src/serve.rs` | share your readings |
| `src/early.rs` | does so while nobody is signed in |
| `src/turn.rs` | settles whether the meters or that service answers |
| `src/wake.rs` | sends the wake signal |

On Linux, these reach out: `src/linux/fleet.rs`, which asks the computers in your list, `src/linux/speed.rs`, `src/phone.rs`, `src/watched.rs` and `src/linux/watched.rs`. `src/linux/web.rs` answers the web page.

### What works with administrator rights

| File | What it does |
|---|---|
| `src/helper.rs` | holds the work done with administrator rights on Windows |
| `src/own.rs` | makes sure that the file it works with is the running program, and that nobody else can change it |
| `src/linux/helper.rs` | is the helper with administrator rights on Linux |

### What is kept, and what an assistant gets

| File | What it does |
|---|---|
| `src/log.rs`, `src/pack.rs`, `src/archive.rs` | write the log, pack it and put it away |
| `src/diary.rs`, `src/book.rs` | write the diary |
| `src/stopped.rs` | finds out how the computer had stopped |
| `src/diary_sums.rs`, `src/patterns.rs`, `src/diary_text.rs` | add up the diary and put it into words |
| `src/connector.rs`, `src/report.rs` | answer an assistant |

### The rest

| File | What it does |
|---|---|
| `src/setup.rs` | installs and removes the download |
| `src/store.rs` | holds what is different in the Store copy |
| `src/place.rs` | decides where the meters may sit |
| `src/linux/setup.rs` | installs the services on Linux |

## If you find a fault

If you find a fault, or a claim in our guides that does not hold, please tell us in the [GeodeForge forum](https://github.com/GeodeForge/geodeforge/discussions). An example helps. If it puts anyone at risk, tell us privately, as [SECURITY.md](../SECURITY.md) describes.
