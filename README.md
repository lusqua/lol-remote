<p align="center"><img src="assets/icon.png" width="96" alt=""></p>
<h1 align="center">LoL Remote</h1>
<p align="center">Control the League of Legends client from your phone.<br>
Accept the match, ban, pick your champion, summoner spells and runes without sitting at your PC.</p>

---

Queue popped while you were away from the computer? LoL Remote is a tiny server that runs on your PC and opens a page in your phone's browser with everything champion select asks for.

> **Project status:** early release (0.3). Works on Windows; some flows have seen little testing in real matches. If something breaks, please open an issue.

## Features

- **Queue:** create a lobby (Solo/Duo, Flex, Normal Draft, Swiftplay, ARAM), set your roles, start and cancel matchmaking.
- **Accept match:** a big accept/decline button, with vibration and a beep. **Auto accept** runs on the PC, so it works even with your phone locked.
- **Bans and picks:** searchable champion grid. Tap to declare intent; the sticky button locks it in. Shows the timer, both teams and the bans.
- **Swaps:** request, accept and decline position, pick order and champion swaps.
- **Summoner spells:** change both spells.
- **Runes:** switch pages, edit rune by rune, or apply the client's recommended runes for your champion in one tap.
- **QR code:** click the tray icon and scan the code with your phone: it opens already signed in. The same window has the auto accept switch.
- **Auto update:** new versions install themselves from the GitHub releases.
- **Tray icon:** green when running, red when stopped. Menu to copy the address and PIN, restart, and start with Windows.

## How it works

```
phone (browser) ──HTTP over your LAN──> LoLRemote.exe (on your PC) ──local HTTPS──> League client
```

The League client exposes a local API (the LCU), the same one its own UI uses. LoL Remote reads the client's `lockfile` to authenticate, serves the page and forwards only the commands it needs. Nothing leaves your network and nothing touches the game itself, only the client.

It is a single Rust program: one .exe under 1 MB that uses about 4 MB of RAM, with nothing else to install.

Champion, spell and rune names come from your client, so they show up in your client's language.

## Install

Requirements: **Windows** and League of Legends installed.

### The easy way

1. Download the zip from the [Releases](../../releases) page and extract it.
2. Run `LoLRemote.exe`. A window with a QR code opens, and an icon shows up next to the clock.
3. Scan the QR code with your phone (on the same Wi-Fi network). Click the icon to see the window again.
   Or right-click the icon to copy the address and the PIN, and type them on the phone.

The first time, Windows may ask whether LoL Remote can access the network: allow it.

### From source

```bat
git clone https://github.com/lusqua/lol-remote
cd lol-remote
cargo run --release
```

You need [Rust](https://rustup.rs). `build.bat` builds and copies `LoLRemote.exe` to the project folder.

## Configuration

A `config.json` is created next to `LoLRemote.exe` on first run:

| Key | Default | What it is |
|---|---|---|
| `port` | `8765` | Server port |
| `pin` | random | 6-digit PIN asked on the phone |
| `autoAccept` | `false` | Accept matches automatically |
| `leaguePath` | empty | League folder, if it is not at `X:\Riot Games\League of Legends` |
| `autoUpdate` | `true` | Install new versions automatically |

After editing it, choose **Restart server** in the tray menu.

## Updates

LoL Remote checks the [latest release](../../releases/latest) a few seconds after it starts and every 6 hours. When there is a newer one it downloads the new `LoLRemote.exe`, puts it in place of the current one and restarts, waiting if you are in queue or in champion select. Your settings, PIN and phone sessions are kept.

The tray menu shows the version you are running and has **Check for updates**. Set `autoUpdate` to `false` to only update when you ask.

## Security

- Access requires the PIN; after 5 wrong attempts an IP has to wait 1 minute.
- The server only forwards a fixed set of LCU routes (queue, champion select, runes and images).
- **Do not expose the port to the internet.** Traffic is plain HTTP, meant for your home network. To use it from outside, use a VPN such as [Tailscale](https://tailscale.com).

## Known limitations

- Windows only.
- ARAM and modes without pick/ban: no bench champion swapping, only spells and runes.
- Saving runes overwrites the selected page (the button names the page it will overwrite).
- No skin selection.

## Development

```
src/
  main.rs          entry point
  config.rs        config.json
  logger.rs        server.log
  lcu/             finding and talking to the League client
  state.rs         the aggregated state the phone polls
  automation.rs    what runs on its own on the PC (auto accept)
  server/          web server: UI files, login, settings, LCU proxy
  tray/            tray icon, menu and QR code window (plain Win32)
  update.rs        auto update from the GitHub releases
ui/                the phone UI: plain HTML, CSS and JS, no build step
```

```bat
cargo run                      :: tray app, debug build
cargo run -- --headless        :: server only, no tray icon
build.bat                      :: release build
node scripts\make-icon.js      :: regenerates the icon (needs Node.js)
```

The UI is built into the .exe, but while a `ui` folder sits next to it (as it does with `cargo run`) those files are served instead: edit and reload the page. Writes to the client are logged to `server.log`. Pull requests are welcome.

## License

[MIT](LICENSE).

## Legal

LoL Remote isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

The client's local API (LCU) is not officially supported by Riot for third-party use. Use at your own risk.
