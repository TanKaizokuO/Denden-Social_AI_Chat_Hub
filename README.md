# Denden

WhatsApp, Instagram, LinkedIn, X, Claude and Gemini as tabs in one Linux window, plus a Token Ledger tab with your own Claude Code and omp usage. Written in Rust with GTK 4 and WebKitGTK 6.

It opens those and nothing else. There is no address bar.

The name comes from the Den Den Mushi, the snail phones in One Piece.

## Install

Build a package for your system, then install it:

| System | Build | Install |
|---|---|---|
| Debian 13, Ubuntu 24.04, Linux Mint 22 or newer | `scripts/package.sh deb` | `sudo apt install ./dist/denden_*.deb` |
| Fedora | `scripts/package.sh rpm` | `sudo dnf install ./dist/denden-*.rpm` |
| Arch | `scripts/package.sh arch` | `sudo pacman -U dist/denden-*.pkg.tar.zst` |

The Fedora and Arch packages are built in Docker containers, so any Linux system can build them. The Debian package needs a Debian-based system with Rust 1.88 or newer and `sudo apt install dpkg-dev libwebkitgtk-6.0-dev libgtk-4-dev`. On Arch, `makepkg -si` in `packaging/arch` works too, once a version is tagged on GitHub.

To install for your own user only, without root, run `scripts/install.sh`. `scripts/install.sh --uninstall` removes that copy. Use one way or the other, not both. Your logins stay when Denden is removed.

Then open **Denden** from the app launcher.

## How it behaves

- **First start:** you choose which apps to open and which may notify you. The **+** button brings that screen back. An app you switch off keeps its login.
- **Several accounts:** add as many accounts of an app as you like. Each has its own tab, name ("WhatsApp Personal", "WhatsApp Business"), login, unread count and notification choice. Removing one deletes its saved login from the computer.
- **Loading:** the last used tab loads first, then every account that may notify you. Other tabs load on first click, then stay loaded.
- **Links:** links to other websites open in your default browser. A link to another of these sites opens in its tab, if you have that app open here. Login pages (Google, Apple, Facebook, Microsoft) open inside the app, because the login needs to report back.
- **Notifications:** right-click a tab to switch them on or off. WhatsApp sends its own, with sender and message. The other sites rely on browser push, which WebKitGTK does not have, so for them you get a short "3 unread" when the count goes up.
- **Token Ledger:** built on this computer, without a login. Opening the tab shows the last page at once and rebuilds it in the background when it is over an hour old. Reload rebuilds it now. Nothing runs while you are not looking at it. It needs the build script of the `update-token-ledger-classic` skill in `~/.claude/skills`; without it, there is no such tab.
- **Look:** dark or light glass. The window is see-through where the desktop blurs what is behind it, and each website is a solid pane in it.
- **Microphone and camera:** the app asks first. Location and screen sharing are always refused.
- **Downloads:** saved to your Downloads folder. Existing files are never overwritten.
- **Closing the window quits the app.** No messages arrive while it is closed.
- **No voice or video calls.** WebKitGTK does not support them well enough.

| Keys | Action |
|---|---|
| Ctrl+1 to Ctrl+9 | Go to a tab |
| Ctrl+Tab, Ctrl+Shift+Tab | Next, previous tab |
| Alt+Left | Back |
| Ctrl+R or F5 | Reload |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | Zoom, remembered per account |
| Ctrl+W | Close a login popup |
| Ctrl+Q | Quit |

`denden linkedin` opens the app on a given tab, or switches the running one.

## Files

| Path | Contents |
|---|---|
| `~/.config/denden/settings.ini` | Accounts and their names and choices, last tab, window size, zoom |
| `~/.config/denden/style.css` | Optional colours; copy names from `data/dark.css` |
| `~/.cache/token-ledger/` | The last Token Ledger page and its build folder |
| `~/.local/share/denden/` | Logins and site data; extra accounts are under `accounts/`. Delete it to log out everywhere |

The app follows the desktop's light or dark setting, and so do sites that support it.

## Code

| File | Contents |
|---|---|
| `src/sites.rs` | The site list and the rules for where links open. Add a site here |
| `src/accounts.rs` | Accounts and their names |
| `src/setup.rs` | The start screen |
| `src/hub.rs` | Window, tabs, notifications, permissions, downloads |
| `src/ledger.rs` | Builds the Token Ledger page |
| `src/theme.rs` | Colours and light/dark |
| `src/store.rs` | Settings file |

Run the tests with `cargo test`.

## License

[MIT](LICENSE)
