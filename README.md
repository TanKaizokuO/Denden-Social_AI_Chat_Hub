<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/home-dark.webp">
  <img src="docs/home-light.webp" alt="Denden with seven tabs along the top and the signed-out Gemini page open" width="100%">
</picture>

# Denden

**Your chats, your feeds and your AI assistants as tabs in one quiet window.**

6 websites · 1 optional usage page · any number of accounts · for Linux and Mac · free for noncommercial use

[Install with your agent](#install-with-your-agent) · [What is inside](#what-is-inside) · [Look around](#look-around) · [Install it yourself](#install-it-yourself) · [Good to know](#good-to-know) · [License](#license)

![Rust 2024](https://img.shields.io/badge/Rust-2024_edition-b7410e?logo=rust&logoColor=white&style=flat-square)
![GTK 4](https://img.shields.io/badge/GTK-4-4a86cf?logo=gtk&logoColor=white&style=flat-square)
![WebKitGTK 6](https://img.shields.io/badge/WebKitGTK-6.0-3b5998?style=flat-square)
![Linux](https://img.shields.io/badge/Linux-Wayland_and_X11-333333?logo=linux&logoColor=white&style=flat-square)
![macOS](https://img.shields.io/badge/macOS-14_or_newer-333333?logo=apple&logoColor=white&style=flat-square)
[![Latest release](https://img.shields.io/github/v/release/TanKaizokuO/Denden-Social_AI_Chat_Hub?label=Download&color=2ea44f&style=flat-square)](https://github.com/TanKaizokuO/Denden-Social_AI_Chat_Hub/releases/latest)

</div>

## Install with your agent

Copy this into Claude Code, or any other AI agent that can run commands on your computer:

```text
Install the Denden desktop app on this computer for me.

Denden keeps WhatsApp, Instagram, LinkedIn, X, Claude and Gemini as tabs in one window.
Repository: https://github.com/TanKaizokuO/Denden-Social_AI_Chat_Hub
Its license allows noncommercial use only. If this is a work computer, tell me that
before you install.

1. Check the computer with `uname -sm`. It must be a Mac with macOS 14 or newer ("Darwin"), or
   run Linux with a desktop on a 64-bit Intel, AMD or ARM processor ("Linux x86_64" or
   "Linux aarch64"). If it is neither, stop and tell me why.
2. Pick one file from the latest release:
   https://github.com/TanKaizokuO/Denden-Social_AI_Chat_Hub/releases/latest
   On a Mac that is the .dmg file. On Linux read /etc/os-release, and take the file for the
   processor: amd64 or x86_64, or for ARM arm64 or aarch64.
   - Debian 13, Ubuntu 24.04, Linux Mint 22, or newer, and systems based on them: the .deb file
   - Fedora 45 or newer: the .rpm file
   - Arch and systems based on it: the .pkg.tar.zst file. There is none for ARM
   - Any other system, or an older version of these: the .flatpak file, if `flatpak` is
     installed. If it is not, ask me before you install it.
3. Download that file and SHA256SUMS into a new temporary folder, and run
   `sha256sum -c SHA256SUMS --ignore-missing` there (on a Mac `shasum -a 256` instead of
   `sha256sum`). Stop if the check fails.
4. On a Mac: open the file with `hdiutil attach`, copy Denden.app to /Applications, and eject it.
   If macOS then refuses to open the app, do not work around that: tell me to allow it in
   System Settings, under Privacy & Security.
   On Linux: install the file with the system's package manager, so the libraries it needs come with it:
   `sudo apt install ./<file>`, `sudo dnf install ./<file>` or `sudo pacman -U ./<file>`.
   The Flatpak needs no sudo: `flatpak install --user ./<file>`.
   Show me the command first. Never ask me for my password: if you cannot run sudo, give me the
   command to run in a terminal myself.
5. On Linux, check that `command -v denden` finds the program, or for the Flatpak that
   `flatpak info io.github.TanKaizokuO.Denden` does.
6. Tell me how to open it ("Denden" in the app launcher or in Applications) and how to remove it. I will sign in
   to my accounts myself: do not open ~/.local/share/denden,
   ~/.var/app/io.github.TanKaizokuO.Denden or ~/Library/WebKit, which hold my logins.
```

Prefer to do it by hand? See [Install it yourself](#install-it-yourself).

## What is inside

Denden opens these and nothing else. There is no address bar, and links to other websites open in your normal browser.
The name comes from the Den Den Mushi, the snail phones in One Piece.

<div align="center">

<a href="https://web.whatsapp.com/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/cards/whatsapp-dark.svg"><img src="docs/cards/whatsapp-light.svg" width="264" alt="WhatsApp: notifications show who wrote and what they said. Unread count on the tab."></picture></a>
<a href="https://www.instagram.com/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/cards/instagram-dark.svg"><img src="docs/cards/instagram-light.svg" width="264" alt="Instagram: feed, reels and messages in their own tab. Unread count on the tab."></picture></a>
<a href="https://www.linkedin.com/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/cards/linkedin-dark.svg"><img src="docs/cards/linkedin-light.svg" width="264" alt="LinkedIn: links you get in a chat open here, not in a new browser tab."></picture></a>
<a href="https://x.com/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/cards/x-dark.svg"><img src="docs/cards/x-light.svg" width="264" alt="X: notes and posts, with the login kept between restarts."></picture></a>
<a href="https://claude.ai/new"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/cards/claude-dark.svg"><img src="docs/cards/claude-light.svg" width="264" alt="Claude: opens straight on a new chat at claude.ai."></picture></a>
<a href="https://gemini.google.com/app"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/cards/gemini-dark.svg"><img src="docs/cards/gemini-light.svg" width="264" alt="Gemini: the Gemini web app, one key away from your messages."></picture></a>
<a href="#token-ledger"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/cards/token-ledger-dark.svg"><img src="docs/cards/token-ledger-light.svg" width="264" alt="Token Ledger: what Claude Code and omp used, built on your own computer. Optional, no login."></picture></a>
<a href="#several-accounts"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/cards/accounts-dark.svg"><img src="docs/cards/accounts-light.svg" width="264" alt="Several accounts: each has its own tab, name and login."></picture></a>
<a href="#make-it-yours"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/cards/glass-dark.svg"><img src="docs/cards/glass-light.svg" width="264" alt="Dark or light glass: follows your desktop, and so do the sites that support it."></picture></a>

</div>

## Look around

### Pick your apps

The first start asks which apps to open and which of them may notify you. The <kbd>+</kbd> button brings this screen back.
An app you switch off keeps its login.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/start-dark.webp"><img src="docs/start-light.webp" alt="The start screen: a list of apps with a name field and switches for opening and notifications" width="100%"></picture>

<table>
<tr>
<td width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/ledger-dark.webp"><img src="docs/ledger-light.webp" alt="The Token Ledger tab with an overview of cost, requests and tokens"></picture><br><b>Token Ledger.</b> What your AI coding tools used, by model, project and day. The numbers here are invented.</td>
<td width="50%"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/menu-dark.webp"><img src="docs/menu-light.webp" alt="The right-click menu of the Instagram tab: Notifications, Reload, Home page, Rename and accounts"></picture><br><b>Right-click a tab</b> to switch its notifications, reload it, go to its home page or rename it.</td>
</tr>
</table>

### Several accounts

Add as many accounts of an app as you like. Each has its own tab, name ("WhatsApp Personal", "WhatsApp Business"), login,
unread count and notification choice. Removing one deletes its saved login from the computer.

### Make it yours

Denden follows the desktop's dark or light setting. The window is glass where the desktop blurs what is behind it, and each
website is a solid pane in it. Every colour can be changed: copy the names you want from [`data/dark.css`](data/dark.css) into
`~/.config/denden/style.css`. The pictures here use a clearer window than the default:

```css
@define-color hub_bar rgba(12, 14, 25, 0.62);
```

| Keys | Action |
|---|---|
| <kbd>Ctrl</kbd> <kbd>1</kbd> to <kbd>9</kbd> | Go to a tab |
| <kbd>Ctrl</kbd> <kbd>Tab</kbd>, <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>Tab</kbd> | Next, previous tab |
| <kbd>Alt</kbd> <kbd>←</kbd> | Back |
| <kbd>Ctrl</kbd> <kbd>R</kbd> or <kbd>F5</kbd> | Reload |
| <kbd>Ctrl</kbd> <kbd>+</kbd>, <kbd>Ctrl</kbd> <kbd>-</kbd>, <kbd>Ctrl</kbd> <kbd>0</kbd> | Zoom, remembered per account |
| <kbd>Ctrl</kbd> <kbd>W</kbd> | Close a login popup |
| <kbd>Ctrl</kbd> <kbd>Q</kbd> | Quit |

On a Mac use <kbd>⌘</kbd> instead of <kbd>Ctrl</kbd>, except for <kbd>Ctrl</kbd> <kbd>Tab</kbd>. Back is <kbd>⌘</kbd> <kbd>[</kbd>,
and <kbd>⌘</kbd> <kbd>,</kbd> opens the list of apps and accounts.

On Linux, `denden linkedin` opens the app on a given tab, or switches the running one, so you can put it on a keyboard shortcut.

## Install it yourself

Download the file for your system from the [latest release](https://github.com/TanKaizokuO/Denden-Social_AI_Chat_Hub/releases/latest), then install it from the folder it is in:

| System | Command |
|---|---|
| Debian 13, Ubuntu 24.04, Linux Mint 22, or newer | `sudo apt install ./denden_*.deb` |
| Fedora 45 or newer | `sudo dnf install ./denden-*.rpm` |
| Arch | `sudo pacman -U ./denden-*-x86_64.pkg.tar.zst` |
| Any other Linux with [Flatpak](https://flatpak.org/setup/) | `flatpak install --user ./denden-*.flatpak` |
| macOS 14 or newer | Open the `.dmg` and drag Denden to Applications |

For Linux, take the file for your processor: `amd64` or `x86_64` for Intel and AMD, `arm64` or `aarch64` for ARM. On Arch for ARM, use the Flatpak.
The Mac app runs on both Apple Silicon and Intel. Then open **Denden** from the app launcher. Your logins stay when you remove it.

**The first start on a Mac.** Denden is not registered with Apple, so macOS says it cannot check the app. Open it once, close that message, go to
System Settings → Privacy & Security, scroll down and choose **Open Anyway**. This is needed once per version.

At the first start macOS also asks, in the top right corner, whether Denden may send notifications. If you miss it, switch them on in
System Settings → Notifications → Denden.

The Mac app is a window of its own around Safari's web engine, with the same sites, accounts and rules. It has a standard Mac look instead
of the glass, and no Token Ledger tab.

The Flatpak brings its own libraries, so it also runs on older systems. The first install downloads them from Flathub. It is
walled off from the rest of your files, which changes a few things:

- It keeps its own logins and settings, apart from those of the other packages.
- The attach button opens your system's own file window.
- Files copied in a file manager may only paste from the Downloads folder. Copied images paste from anywhere.
- There is no Token Ledger tab.

<details>
<summary><b>Build it from source</b></summary>

<br>

You need Rust 1.88 or newer and the GTK 4 and WebKitGTK 6 development files. On Debian, Ubuntu and Linux Mint those are
`sudo apt install dpkg-dev libwebkitgtk-6.0-dev libgtk-4-dev`.

```bash
git clone https://github.com/TanKaizokuO/Denden-Social_AI_Chat_Hub.git
cd Denden-Social_AI_Chat_Hub
scripts/install.sh           # for your user only, no root; --uninstall removes it
```

| Command | What it does |
|---|---|
| `scripts/package.sh deb` | Builds the Debian package into `dist/`, on a Debian-based system |
| `scripts/package.sh rpm` | Builds the Fedora package in a Docker container |
| `scripts/package.sh arch` | Builds the Arch package in a Docker container |
| `scripts/package.sh flatpak` | Builds the Flatpak. Needs `org.flatpak.Builder`, `org.gnome.Sdk//51` and `org.freedesktop.Sdk.Extension.rust-stable//26.08` from Flathub |
| `scripts/package.sh mac` | Builds the Mac app, on a Mac with Rust and Xcode's command line tools |
| `cargo test` | Runs the tests |

The Mac app and the ARM packages are built on GitHub's computers, by [`packages.yml`](.github/workflows/packages.yml).

On Arch, `makepkg -si` in `packaging/arch` works too. Use a package or `scripts/install.sh`, not both.

</details>

## Good to know

- **Loading:** the last used tab loads first, then the accounts that may notify you, one at a time. Other tabs load when you first point at or open them.
- **Memory:** a tab you have not looked at for 15 minutes is unloaded, and comes back on the same page when you open it. It stays loaded while it may notify you, plays sound, uses the microphone or camera, has a login window open or a download runs, or holds text you typed and did not send.
- **Links:** a link to another of these sites opens in its tab, if you have that app open here. Sign-in pages (Google, Apple, Facebook, Microsoft) open inside the app, because the login needs to report back.
- **Notifications:** right-click a tab to switch them on or off. WhatsApp sends its own, with sender and message. The other sites rely on browser push, which the web engines Denden uses do not have, so for them you get a short "3 unread" when the count goes up.
- **Microphone and camera:** the app asks once per account and remembers when you allow it. To take it back, right-click the tab and switch it off. Location and screen sharing are always refused.
- **Gemini with several Google accounts:** the tab opens with the account you used last.
- **Sending files:** Ctrl+V pastes images, and files copied in a file manager, up to 100 MB. The attach button opens in Pictures or Downloads, then in the folder you used last.
- **Downloads:** saved to your Downloads folder. Existing files are never overwritten.
- **Closing the window quits the app.** No messages arrive while it is closed.
- **No voice or video calls** on Linux: WebKitGTK does not support them well enough. On a Mac they are untested.

### Token Ledger

This tab is built on your computer from the usage logs of Claude Code and omp, without a login. Opening it shows the last page
at once and rebuilds it in the background when it is over an hour old; Reload rebuilds it now. It needs the build script of the
author's `update-token-ledger-classic` skill in `~/.claude/skills`. Without that script, there is no such tab. The page itself comes from
[Token-Tracker](https://github.com/TanKaizokuO/Token-Tracker-Agent_Spend_Dashboard).

### Where your data is

Denden has no server of its own. What it saves is in your home folder:

| Path | Contents |
|---|---|
| `~/.local/share/denden/` | Logins and site data; extra accounts are under `accounts/`. Delete it to log out everywhere |
| `~/.config/denden/settings.ini` | Accounts and their names and choices, microphone and camera permissions, Google account used in Gemini, last tab, window size, zoom |
| `~/.config/denden/style.css` | Your own colours, if you make any |
| `~/.cache/token-ledger/` | The last Token Ledger page and its build folder |

On a Mac the settings are in `~/Library/Application Support/Denden/`, and the logins in `~/Library/WebKit/io.github.TanKaizokuO.Denden/`.
The Flatpak keeps the first three in `~/.var/app/io.github.TanKaizokuO.Denden/`, under `data/denden/` and `config/denden/`.

<details>
<summary><b>Project layout</b></summary>

```text
src/sites.rs      the site list and the rules for where links open; add a site here
src/accounts.rs   accounts and their names
src/setup.rs      the start screen
src/hub.rs        window, tabs, notifications, permissions, downloads
src/files.rs      pasting images and files, the window for picking files
src/draft.js      tells whether a page holds text that was not sent
src/camera.rs     keeps pages from freezing when they look for microphones
src/ledger.rs     builds the Token Ledger page
src/theme.rs      colours, dark and light
src/store.rs      settings file
src/mac/          the Mac app; it shares sites, accounts and store with Linux
src/keyfile.rs    reads and writes the settings file on a Mac
data/             styles, icons and the launcher entry
packaging/        Fedora, Arch, Flatpak and Mac package recipes
scripts/          install and package scripts
```

</details>

## Credits

Built with [gtk-rs](https://gtk-rs.org/) and [WebKitGTK](https://webkitgtk.org/), and on a Mac with [objc2](https://github.com/madsmtm/objc2) and WebKit. Denden is an independent project: it shows the
official websites and is not made or endorsed by WhatsApp, Instagram, LinkedIn, X, Anthropic or Google. Their names belong to them.

## License

[PolyForm Noncommercial 1.0.0](LICENSE). You may use, change and share Denden for any noncommercial purpose, such as personal
use, study or hobby projects. Schools, charities, public research and government bodies may use it too. **Commercial use is not
allowed.** To ask for a commercial license, use the address below.

Denden 0.1.1 and earlier were published under the MIT license, and those copies keep it.

## Contact

Found a mistake? [Open an issue](https://github.com/TanKaizokuO/Denden-Social_AI_Chat_Hub/issues) or write to
[tanishqbhattacharjee22@gmail.com](mailto:tanishqbhattacharjee22@gmail.com).
