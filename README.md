<p align="center"><img src="assets/icon.png" width="96" alt=""></p>
<h1 align="center">LoL Remote</h1>
<p align="center">Control the League of Legends client from your phone.<br>
Accept the match, ban, pick your champion, summoner spells and runes without sitting at your PC.</p>

---

Queue popped while you were away from the computer? LoL Remote is a tiny server that runs on your PC and opens a page in your phone's browser with everything champion select asks for.

> **Project status:** early release (0.1). Works on Windows; some flows have seen little testing in real matches. If something breaks, please open an issue.

## Features

- **Queue:** create a lobby (Solo/Duo, Flex, Normal Draft, Swiftplay, ARAM), set your roles, start and cancel matchmaking.
- **Accept match:** a big accept/decline button, with vibration and a beep. **Auto accept** runs on the PC, so it works even with your phone locked.
- **Bans and picks:** searchable champion grid. Tap to declare intent; the sticky button locks it in. Shows the timer, both teams and the bans.
- **Swaps:** request, accept and decline position, pick order and champion swaps.
- **Summoner spells:** change both spells.
- **Runes:** switch pages, edit rune by rune, or apply the client's recommended runes for your champion in one tap.
- **Tray icon:** green when running, red when stopped. Menu to copy the address and PIN, restart, and start with Windows.

## How it works

```
phone (browser) ──HTTP over your LAN──> server.js (on your PC) ──local HTTPS──> League client
```

The League client exposes a local API (the LCU), the same one its own UI uses. `server.js` reads the client's `lockfile` to authenticate, serves the page and forwards only the commands it needs. Nothing leaves your network and nothing touches the game itself, only the client.

- `server.js`: Node.js server, **zero dependencies**.
- `public/index.html`: the UI, plain HTML/CSS/JS in a single file.
- `tray/`: the tray icon, Rust with plain Win32 (~250 KB exe, ~2 MB of RAM).

Champion, spell and rune names come from your client, so they show up in your client's language.

## Install

Requirements: **Windows**, **[Node.js](https://nodejs.org) 18 or newer**, and League of Legends installed.

### The easy way

1. Download the zip from the [Releases](../../releases) page and extract it.
2. Run `LoLRemote.exe`. The icon shows up next to the clock.
3. Click the icon to see the address and the PIN.
4. Open the address in your phone's browser (on the same Wi-Fi network) and enter the PIN.

The first time, Windows may ask whether Node.js can access the network: allow it.

### From source

```bat
git clone https://github.com/lusqua/lol-remote
cd lol-remote
node server.js
```

The address and PIN are printed in the terminal. For the tray icon, install [Rust](https://rustup.rs) and run `build.bat`.

## Configuration

A `config.json` is created in the project folder on first run:

| Key | Default | What it is |
|---|---|---|
| `port` | `8765` | Server port |
| `pin` | random | 6-digit PIN asked on the phone |
| `autoAccept` | `false` | Accept matches automatically |
| `leaguePath` | empty | League folder, if it is not at `X:\Riot Games\League of Legends` |

Restart the server after editing it.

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

```bat
node server.js              :: server
build.bat                   :: builds the tray app
node scripts\make-icon.js   :: regenerates the icon
```

There is no build step for the UI: edit `public/index.html` and reload the page. Pull requests are welcome.

## License

[MIT](LICENSE).

## Legal

LoL Remote isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

The client's local API (LCU) is not officially supported by Riot for third-party use. Use at your own risk.
