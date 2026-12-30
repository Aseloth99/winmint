<div align="center">

# WinMint

**Turns your computer, as it is right now, into a Windows ISO you can install: Office, your programs and your settings are already in it.**

![License: MIT](https://img.shields.io/badge/license-MIT-blue)
![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-B7410E?logo=rust&logoColor=white)
![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Svelte 5](https://img.shields.io/badge/Svelte-5-FF3E00?logo=svelte&logoColor=white)

English | [Türkçe](README.tr.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/winmint-dark.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/winmint-light.webp">
  <img src="docs/images/winmint-dark.webp" alt="Making your own ready-made Windows ISO: the four steps and the button" width="860">
</picture>

</div>

You wipe the computer and install Windows. Then come Office, WinRAR, the browser, the drivers, the settings: half a day is
gone. With WinMint you set the computer up **once**. It turns that Windows, exactly as it is at that moment, into a single
`.iso`, and wherever you install it, Windows opens the way you left it.

## Your own Windows ISO, in four steps

1. **Set your computer up** the way you like it: programs, updates, settings.
2. In WinMint choose **Make Your Own ISO** and press **Make the ISO**. You can go on working meanwhile.
3. **Copy the ISO onto your [Ventoy](https://www.ventoy.net) drive**, next to the others, or let WinMint write it to a USB
   drive or burn it to a disc.
4. **Start the computer from the drive and choose the disk** (what is on that disk is erased). No product key page, no account page, no programs to install.

The ISO holds your accounts, passwords and files as well: it is for your own computers, not for giving away. Everything
happens on your own computer; nothing is uploaded.

> The pictures on this page show a made-up computer; the interface is available in Turkish and English.

> **Tried for real.** A complete Windows 11 was turned into an ISO while it ran, with Defender on, put onto an empty disk from a
> USB drive written by WinMint, and started. Adding points and a power cut in the middle of a job were tested in virtual machines
> as well. Ventoy starts ISOs in its own way and has not been tried yet: if the ISO does not start from there, use **Write to
> USB**. Try your own ISO before you need it, and do not let it be the only copy of anything.

## Highlights

- **A backup while you work.** WinMint takes a snapshot of the disk, so nothing has to be closed and nothing restarts.
  The result is one ordinary `.wim` file. Later points in time go into the same file, and only what is new takes room.
- **An ISO that starts by itself.** Made out of the computer's own recovery environment, with a small installer in it. It
  starts an empty computer (UEFI or the old BIOS) and puts your Windows on its disk. No Microsoft ISO is needed.
- **Onto a new disk, or into another computer.** The partitions, the boot files, the recovery environment and the parts of
  the registry that belonged to the old hardware are taken care of. Drivers can be added.
- **Look inside.** Open a backup like a folder and copy single files out of it.
- **Your choice what stays out.** Passwords, browsers, chats, Wi-Fi networks, personal files and more can be left out of a
  backup, one by one.
- **A clean Windows, already answered.** Microsoft's own ISO plus your answers: language, time zone, account, privacy,
  the programs you want and without the apps you do not. Setup still asks which disk to use: WinMint never answers that. On
  a computer without a stored licence it also asks for a product key and the edition.
- **USB drives you can trust.** Every file is read back from the drive after writing; worn or counterfeit drives show at
  once.
- **Care in one place.** System files, disk check, boot repair, a stuck Windows Update, a pause for updates, programs,
  drivers, Defender, battery report.
- **Careful by design.** The window runs without administrator rights; what needs them is done by a helper that Windows
  asks you about. A disk is erased only after you have seen what is on it and ticked that you understand. A job that is
  stopped, or cut off by a power failure, is tidied up.
- **Two designs**, Neumorphic and Glass, each in light, dark or system theme, with ten accent colors.
- **A command line** for scripts and AI agents (`--cli`, JSON Lines). It never erases a disk.

## Installation

**Official binary.** Download `WinMint.exe` from [macik.com.tr](https://macik.com.tr). It is a single file and needs no
installer. Put it in a folder you can write to (for example the Desktop) so that updates can replace it. It needs the
Microsoft Edge WebView2 Runtime, which Windows 11 and current Windows 10 already have.

Each [GitHub release](https://github.com/Aseloth99/winmint/releases/latest) also carries an exe built from this repository's
source at that version's tag. It takes its updates from the same channel as the official build.

**Unattended install:** the same exe saved as `WinMint-Katılımsız.exe` (any file name containing "Katılımsız" or "Katilimsiz"
works) installs WinMint for the current user when opened, without questions or administrator rights: it goes to
`%LOCALAPPDATA%\Programs\WinMint`, gets Start menu and desktop shortcuts and an entry in Settings > Apps, where it can be
removed (or `WinMint.exe --kaldir`, with `--sessiz` for a silent removal). Under any other name the exe runs as a portable
app.

## Good to know

- A backup holds a whole Windows with its accounts. Keep it where nobody else can get at it. To give Windows to somebody
  else, use **Clean Install** instead of a backup: a copy of your own Windows carries your account even when the personal
  things are left out.
- Test a backup before you need it: make the ISO, start a spare computer or a virtual machine from it, and see it work.
- A Windows licence belongs to a computer. WinMint moves Windows, it does not activate it.
- Settings are in `%APPDATA%\WinMint`. The helper keeps its list of things to take back in `%ProgramData%\WinMint`.

### Keyboard shortcuts

| Keys | Action |
|---|---|
| `Ctrl+1` to `Ctrl+8` | The pages from top to bottom |
| `Ctrl+,` | Settings |
| `Ctrl+Q` | Quit (closing the window only hides it) |

## Updates and announcements

WinMint asks `https://macik.com.tr/api/updates/check` every four hours whether a newer version exists (turn it off in
Settings → Updates, or press **Check for Updates** there). The request carries the app's name and its version, nothing else.

- The download address must use `https` and belong to `macik.com.tr`; the file must be a Windows program for this CPU and
  match the SHA-256 checksum the server sends.
- The running exe is replaced in place and the app restarts. If the new version fails to start twice, the previous one comes
  back and that version is not offered again.
- An update never interrupts a job unless you say so.

The server can also send an announcement: one line at the top of the window, plain text, gone for good once dismissed.

## Command line (for scripts and AI)

`WinMint.exe --cli <command> [options]` works without opening a window. Every line on stdout is one JSON object: progress
lines `{"event":"progress",...}` and, last, exactly one result, `{"ok":true,...}` or
`{"ok":false,"error":{"code":"...","message":"..."}}`. Exit codes: `0` success, `1` the job failed, `2` wrong command, option
or value.

| Command | What it does |
| --- | --- |
| `info` | The computer: Windows, disks, what is switched off |
| `disks` | The disks and what is on them |
| `backups` | WinMint's backups on this computer |
| `backup --folder F --file N` | Makes a backup (`--add`, `--disc`, `--leave-out`, `--fast` ...) |
| `clean-iso --iso I --folder F --file N` | A clean install ISO out of Microsoft's |
| `care <job>` | One of the care jobs |
| `help [command]` | Every command, option and example, as JSON |

Commands that need administrator rights say so (`needs_admin`); start them from an administrator's console.

## Building from source

Requirements: Windows 10 or 11, [Rust](https://rustup.rs) (the toolchain is pinned in `rust-toolchain.toml`; like every Rust
program on Windows it needs the C++ build tools of Visual Studio) and [Node.js](https://nodejs.org) 22 or newer.

```powershell
git clone https://github.com/Aseloth99/winmint.git
cd winmint
npm ci
npm run build
cargo build --release -p wm-setup
cargo build --release -p winmint --features custom-protocol
```

The installer for the disc (`wm-setup`) comes first: it is packed into the app. The program is
`target\release\winmint.exe`. `npm run dev` alone serves the interface in a browser with sample data.

Tests:

```powershell
cargo test --workspace
npm run check
npm test
```

| Folder | What is in it |
|---|---|
| `crates/wm-core` | The work itself: snapshots, images, disks, boot files, registry, ISO, USB, clean install, care, the helper |
| `crates/wm-setup` | The installer screen on the disc; draws itself, needs nothing but Windows' small recovery system |
| `src-tauri` | The app: window, tray, notifications, jobs, updates, command line |
| `src` | The interface (Svelte 5) |

## License

[MIT](LICENSE)
