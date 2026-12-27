# Social Hub

WhatsApp, Instagram, LinkedIn and X as tabs in one Linux window. Written in Rust with GTK 4 and WebKitGTK 6.

It opens those four sites and nothing else. There is no address bar.

## Install

On Linux Mint 22, Ubuntu 24.04 or newer:

```sh
sudo apt install libwebkitgtk-6.0-dev libgtk-4-dev
scripts/install.sh
```

Then open **Social Hub** from the app launcher. `scripts/install.sh --uninstall` removes it and keeps your logins.

## How it behaves

- **Loading:** the last used tab and WhatsApp load at start. Other tabs load on first click, then stay loaded.
- **Links:** links to other websites open in your default browser. A link to one of the other three sites opens in its tab. Login pages (Google, Apple, Facebook, Microsoft) open inside the app, because the login needs to report back.
- **Notifications:** asked once per site, after you log in. Right-click a tab to change it. WhatsApp's own notifications (sender and message) start the next time you open the app, or at once if you turn them on inside WhatsApp too. Until then, and for the other sites, you get a short "3 unread" when the count goes up: they rely on browser push, which WebKitGTK does not have.
- **Microphone and camera:** the app asks first. Location and screen sharing are always refused.
- **Downloads:** saved to your Downloads folder. Existing files are never overwritten.
- **Closing the window quits the app.** No messages arrive while it is closed.
- **No voice or video calls.** WebKitGTK does not support them well enough.

| Keys | Action |
|---|---|
| Ctrl+1 to Ctrl+4 | Go to a tab |
| Ctrl+Tab, Ctrl+Shift+Tab | Next, previous tab |
| Alt+Left | Back |
| Ctrl+R or F5 | Reload |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | Zoom, remembered per site |
| Ctrl+W | Close a login popup |
| Ctrl+Q | Quit |

`social-hub linkedin` opens the app on a given tab, or switches the running one.

## Files

| Path | Contents |
|---|---|
| `~/.config/social-hub/settings.ini` | Last tab, window size, zoom, notification choices |
| `~/.config/social-hub/style.css` | Optional colours; copy names from `data/dark.css` |
| `~/.local/share/social-hub/` | Logins and site data. Delete it to log out everywhere |

The app follows the desktop's light or dark setting, and so do sites that support it.

## Code

| File | Contents |
|---|---|
| `src/sites.rs` | The site list and the rules for where links open. Add a site here |
| `src/hub.rs` | Window, tabs, notifications, permissions, downloads |
| `src/theme.rs` | Colours and light/dark |
| `src/store.rs` | Settings file |

Run the tests with `cargo test`.
