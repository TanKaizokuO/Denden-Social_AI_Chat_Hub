# Working on Denden

Read `README.md` first: it describes what the app does and which file holds what. Update it when behaviour changes.

## Commands

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo build
scripts/install.sh      # release build into ~/.local
scripts/package.sh all  # .deb, .rpm, Arch and Flatpak packages into dist/
```

All three cargo commands must pass before a commit. After a change to `src/mac`, `sites`, `accounts`, `store` or `keyfile`, also check the
Mac app. That works on Linux once `rustup target add aarch64-apple-darwin` has run:

```sh
cargo clippy --target aarch64-apple-darwin -- -D warnings
```

Building and running it needs a Mac. `.github/workflows/packages.yml` builds it on GitHub, and the ARM Linux packages too. It publishes nothing.

## Decisions to keep

- Only the listed sites, and no address bar. The owner added Claude, Gemini and the Token Ledger on 2026-12-27; Reddit may come later. Do not suggest more.
- The Token Ledger is a local page (`Site::local`): no accounts, no name, no notifications. It is built only while its tab is in use, never on a timer, and only its own tab may load its address.
- A site missing from the saved list came with a newer version and gets a tab. One the user switched off is in the list with `open=false`.
- Links to other websites open in the default browser. Only login pages may open inside.
- Closing the window quits. No tray icon, no autostart.
- No voice or video calls.
- Tabs out of view for 15 minutes are unloaded, chosen by the owner on 2027-01-02: hidden pages kept over 1 GB each. `is_idle` and `src/draft.js` decide what stays. Tabs that may notify always stay.
- Dark glass: the window carries one see-through tint, everything on it is clear or a thin veil, and each website is a solid rounded pane. Websites are never made transparent. How see-through the tint is belongs in the user's `style.css`; the built-in one is nearly solid, because not every desktop blurs what is behind a window.
- Colours are neutral. No accent-coloured fills. Every colour is a `hub_*` name defined in both `data/dark.css` and `data/light.css`.

## Accounts and saved logins

- An account's id never changes and is never reused. Its name is only a label.
- The first account of every site has the site's id and uses the shared profile in `~/.local/share/denden`. Do not move that profile: existing logins are in it.
- Extra accounts (`whatsapp-2`) have their own profile under `accounts/<id>`.
- Only ids in the `removed` setting may have their folder deleted. Never delete a folder because its id is missing from the list.
- Keep reading old `settings.ini` files. One without an `[accounts]` section means the start screen has to be shown.

## WebKitGTK limits

- It has no browser push. WhatsApp sends page notifications; for the other sites the app watches the unread count in the page title.
- Every site is allowed to notify when WebKit starts. `Hub::notify` applies the user's choice.
- A paste event carries no image and no copied files. `src/paste.js` asks the app for them and pastes again. It runs in its own script world: never let the page's own scripts reach that message, or a site could read the clipboard. Copied files are only handed over when another app copied them.
- Before 2.55 a page freezes for good, at full processor load, when the desktop's camera portal does not answer. `src/camera.rs` keeps WebKit from asking it. Its call has to stay the first thing in `main`. Remove the file once every supported system has 2.55. The Flatpak still asks the portal, because it has no other way to a camera.
- A web view's signal handlers hold its `Page`. `Page::drop_view` has to drop the view, or neither is freed. It also has to end the web process: WebKit keeps a closed page's process, with its memory, for the next page of that site.
- Do not lower WebKit's memory limit for pages (`MemoryPressureSettings`, 3 GB by default). Tried at 1.5 GB on 2027-01-02: test pages used more memory on average, not less.

## Mac

- A separate window (`src/mac`) on Apple's own web view, chosen by the owner. Do not merge it with the GTK one or move both to a framework.
- Behaviour follows `hub.rs`. Change both when a rule changes.
- `accounts::uuid` names an extra account's saved login. Changing it signs people out.
- The bundle id decides where macOS keeps logins. Never change it.
- Blocks that macOS may free on another thread must not hold the hub or a page. Go through `HUB` instead.
- Not signed with an Apple developer account, so the first start needs "Open Anyway".

## Flatpak

- It may only see the Downloads folder. Do not ask for more: other files come in through the system's file window, so `Picker::run` steps aside there.
- Its runtime version is in `packaging/flatpak`. Move it on before GNOME ends that version.

## Testing by hand

Unit tests cover links, names and unread counts, not the window. For window changes, run `target/debug/denden` with its own `HOME`, `XDG_*` folders and D-Bus session. Otherwise it uses the real logins, or hands over to the app that is already running.
