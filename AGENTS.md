# Working on Social Hub

Read `README.md` first: it describes what the app does and which file holds what. Update it when behaviour changes.

## Commands

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo build
scripts/install.sh      # release build into ~/.local
```

All three cargo commands must pass before a commit.

## Decisions to keep

- Only the listed sites, and no address bar. Reddit may be added later, nothing else.
- Links to other websites open in the default browser. Only login pages may open inside.
- Closing the window quits. No tray icon, no autostart.
- No voice or video calls.
- Colours are neutral. No accent-coloured fills. Every colour is a `hub_*` name defined in both `data/dark.css` and `data/light.css`.

## Accounts and saved logins

- An account's id never changes and is never reused. Its name is only a label.
- The first account of every site has the site's id and uses the shared profile in `~/.local/share/social-hub`. Do not move that profile: existing logins are in it.
- Extra accounts (`whatsapp-2`) have their own profile under `accounts/<id>`.
- Only ids in the `removed` setting may have their folder deleted. Never delete a folder because its id is missing from the list.
- Keep reading old `settings.ini` files. One without an `[accounts]` section means the start screen has to be shown.

## WebKitGTK limits

- It has no browser push. WhatsApp sends page notifications; for the other sites the app watches the unread count in the page title.
- Every site is allowed to notify when WebKit starts. `Hub::notify` applies the user's choice.
- A web view's signal handlers hold its `Page`. `Hub::close_page` has to drop the view, or neither is freed.

## Testing by hand

Unit tests cover links, names and unread counts, not the window. For window changes, run `target/debug/social-hub` with its own `HOME`, `XDG_*` folders and D-Bus session. Otherwise it uses the real logins, or hands over to the app that is already running.
