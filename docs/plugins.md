# Plugins

Plugins add features to Webox: a message logger, auto-reply, video effects, themes and more.
They are native libraries (`.dll` on Windows, `.so` on Linux) that Webox loads at runtime.

> [!WARNING]
> Plugins are native code. They run with the same rights as Webox and have full access to your account and signed-in
> session: messages, spaces, contacts and credentials. Only install plugins from repositories you trust.

## Install a plugin

1. Open **Settings > Plugins**.
2. Switch to the **Available** tab.
3. Click **Install** next to a plugin and confirm. It runs at once, no restart.
4. Back on **Installed**, use the switch to turn it on or off. **Settings** (or **Details**) opens its page.
5. To remove it, click **Uninstall**.

Updates show as **Update to vX**; **Update all** installs every waiting update. Webox checks once a day ("Automatically
check for updates"). It installs updates unasked only for plugins with **Update automatically** turned on (off by
default, set per plugin), and only when the update needs no warning: an update from another repository still asks.

### Add a plugin repository

1. Open **Settings > Plugins > Available** and scroll to **Repositories**.
2. Paste the index URL (`https://…/index.min.json`) and click **Add**.
3. Confirm the warning. The repository's plugins appear under **Available plugins**.

The official repository is always there. Other repositories have **Remove**.

Each repository's status line says whether its list is **signed**. Webox checks the minisign signature next to the index
(`index.min.json.minisig`) against the official repository's key built into Webox. The list carries every binary's SHA-256,
so the signature covers the downloads too. Plugins from a list that is **not signed** or whose **signature is invalid**
show a warning and can only be installed with **Allow unsigned repositories** (under **Signatures**) turned on. While a
Webox build has no key yet, signatures read "not checked" and nothing is blocked.

> [!TIP]
> A loose `.dll` / `.so` also works: **Open plugin folder**, copy the file in, click **Reload**.

---

## Write a plugin

Plugins are Rust `cdylib` crates built against [`collabhost-plugin-api`](../plugin-api) (in this repository).
Published plugins live in [PianoNic/WeboxPlugins](https://github.com/PianoNic/WeboxPlugins).

### 1. The smallest plugin

`Cargo.toml`:

```toml
[package]
name = "collabhost_hello"          # keep the collabhost_ prefix: the file becomes collabhost_hello.dll
version = "0.1.0"
description = "Says hello."
edition = "2021"

[package.metadata.webox]           # read by the WeboxPlugins index generator
name = "Hello"
pkg = "dev.webox.plugins.hello"    # reverse-DNS id, never changes once published

[lib]
crate-type = ["cdylib"]

[dependencies]
collabhost-plugin-api = { git = "https://github.com/PianoNic/Webox" }  # inside WeboxPlugins: .workspace = true
```

`src/lib.rs`:

```rust
use collabhost_plugin_api::{export_plugin, Host, Plugin};

#[derive(Default)]
struct Hello;

impl Plugin for Hello {
    const NAME: &'static str = "Hello";
    const AUTHOR: &'static str = "you";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const DESCRIPTION: &'static str = env!("CARGO_PKG_DESCRIPTION");
    const COMMANDS: &'static str = "hello";                 // answers /hello

    fn start(&mut self, host: Host) {
        if host.has("ui.toast") { host.call("ui.toast", r#"{"text":"Hallo"}"#); }
    }
    fn command(&mut self, _name: &str, args: &str) -> Option<String> {
        Some(format!("Hallo {args}"))                       // the text to send
    }
}

export_plugin!(Hello);
```

Every hook has a default that does nothing. The full example is
[slash-commands](https://github.com/PianoNic/WeboxPlugins/tree/main/plugins/slash-commands); for a theme see
[pride-theme](https://github.com/PianoNic/WeboxPlugins/tree/main/plugins/pride-theme).

<details>
<summary>All <code>Plugin</code> hooks</summary>

| Hook | Called when |
|---|---|
| `start(host)` / `stop()` | switched on / off (also on install, update, uninstall) |
| `on_send(text)` | before sending: `None` = unchanged, `Some("")` = do not send, `Some(t)` = send `t` |
| `on_message(author, text)` | a row is drawn (display only, see [Events and methods](#reference)) |
| `command(name, args)` | `/name args` for a name in `COMMANDS`: the text to send, or `None` |
| `palette()` / `accents(theme)` / `decor(theme)` | design plugins |
| `settings()` / `settings_changed(values)` / `settings_action(id)` | plugin settings |
| `EVENTS` / `on_event(name, payload)` | named events (1.6) |

`Host` offers `toast`, `send`, `log`, `get` / `set` (small strings kept between runs), `settings()`, and since 1.6
`call`, `has`, `version` and `camera_filter`.

</details>

### 2. Build and try it

```sh
cargo build --release -p collabhost_hello
```

Copy `target/release/collabhost_hello.dll` (Linux: `libcollabhost_hello.so`) into the plugin folder
(**Settings > Plugins > Open plugin folder**) and click **Reload**.

> [!NOTE]
> To build WeboxPlugins against a local Webox checkout instead of the git dependency, run
> `pwsh scripts/use-local-api.ps1 ../Webox` (or `scripts/use-local-api.sh`) in WeboxPlugins. `-Off` switches back.
> During Webox development, `COLLABHOST_PLUGIN_PATH` adds extra plugin folders.

### 3. Publish it

1. Fork [WeboxPlugins](https://github.com/PianoNic/WeboxPlugins) and put the crate in `plugins/<name>/`.
2. Run `cargo run -p xtask -- check` (unique `pkg`, valid version).
3. Open a pull request. CI builds it for every platform and publishes it to the `repo` branch.
4. For an update, **bump `version`**. Without a bump, installed copies never update.

Details are in WeboxPlugins' [`CONTRIBUTING.md`](https://github.com/PianoNic/WeboxPlugins/blob/main/CONTRIBUTING.md).
To run your own repository, publish an index file (see [Repository index](#reference)).

---

## Themes

A theme changes how Webox looks: the layout of the window, colours, sizes and fonts. Unlike a plugin, a theme is **data
only**. Nothing in it runs, it has no network or file access, and it installs without the native-code warning. Themes
live on their own page, **Settings > Themes**.

### Use a theme

1. Open **Settings > Themes**. **Available themes** lists the themes of the repositories you added under
   **Settings > Plugins > Available**. Click **Install**.
2. Click **Use** on an installed theme. **Webex (default)** goes back to the built-in look.
3. **Update to vX** and **Uninstall** work like they do for plugins.

A theme with an error is never applied. Webox keeps the built-in look (or, after an update or an edit, the last version
that worked), shows one toast, and lists every finding on the theme's card with its file and JSON path.

Under Windows high contrast, a theme's colours are ignored; its layout, sizes and fonts still apply.

### Write a theme

A theme is a folder with a manifest, `webox-ui.json`, and the files it names. Examples are
[`themes/nord`](../themes/nord) (colours and a few values over a layout with the rail on the right), the built-in WebCord,
[`themes/night-chat`](../themes/night-chat) (a whole layout with views, its palette as `roles`; "Night Chat" is its code
name), and the built-in Discord theme, [`themes/discord`](../themes/discord) (WebCord's layout by name, and its font, icons
and sounds as user assets, see [User assets](#user-assets)). They are checked in CI:
the behaviour suite loads every folder in `themes/` and fails on any finding.

```json
{
  "schema": "webox-ui/1",
  "id": "dev.example.nord",
  "name": "Nord",
  "version": "1.0.0",
  "description": "Cool arctic colors, rounder cards and the rail on the right.",
  "authors": ["Webox examples"],
  "layout": "layout.json",
  "values": { "card.radius": 14, "chat_header.call_button.background": "#5E81AC" },
  "dark":  { "tokens": { "theme-gradient-secondary-0-background": "#3B4252", "text-primary": "#ECEFF4" } },
  "light": { "tokens": { "text-primary": "#2E3440" } },
  "fonts": { "body": "fonts/Inter-Regular.ttf", "semibold": "fonts/Inter-SemiBold.ttf", "bold": "fonts/Inter-Bold.ttf" },
  "icons": { "chat-filled": "icons/chat.svg", "settings-regular": "icons/settings.svg" },
  "images": { "preview": "images/preview.png" }
}
```

| Key | |
| --- | --- |
| `schema` (**required**) | `"webox-ui/1"` |
| `id` (**required**) | reverse-DNS id, the same as the repository's `pkg` |
| `name`, `version` (**required**) | display name and semver version |
| `minWebox`, `description`, `authors`, `homepage` | as in the repository index |
| `layout` | a layout file (`webox-ui-layout/1`, see **UI components** under [Reference](#reference) and docs/theming-engine.md). Without one, the built-in layout stays. `"webox:night-chat"` names the layout of the built-in Night Chat package instead of a file, so the theme follows it when Webox changes it (its colours, density and presence style are not included: copy what you want from `themes/night-chat/webox-ui.json`). |
| `tokens` | core Momentum tokens (`"text-primary"`, `"listItem-primary:checked"`, names as in `src/ui/theme/tokens.rs`) → `#RRGGBB`, `#RRGGBBAA` or `#RRGGBB @ N%` (that colour at N % opacity, blended like the built-in themes). An unknown token is a warning and is ignored. |
| `values` | Webox values by name (`src/ui/theme/values.rs`): font sizes (`font.body`, ...), lengths (`card.radius`) and motion (`motion.rail.expand`, seconds) take a number; component colours (`chat_header.call_button.background`, ...) take a colour. An unknown name or a value of the wrong kind is an error. |
| `roles` | the theme's colour roles by name (`win`, `card`, `conv`, `composer`, `text1`, `text2`, `accent`, `selected`, `hover`, `sep`, ... — the colour names of views, the fields of `Th` in `src/ui/theme/mod.rs`) → a colour. Applied after `tokens`, so a role wins over the token it is bound to. An unknown role is an error. |
| `dark`, `light` | `tokens`, `values` and `roles` for dark or light themes only, over the top-level ones. The Momentum theme chosen under Appearance decides which applies. |
| `extends` | a Momentum theme (`MomentumDark`, `MomentumDefault`, ... as stored under Appearance) the theme is always drawn on; the Appearance choice is then ignored. Windows high contrast still wins. |
| `density` | `standard` or `compact`: the theme's density, over the person's choice. |
| `kind` | `theme` (default) or `patch` (see **Theme patches** below). |
| `presence` | `badges` (default) or `dots`: presence as coloured dots with a cut-out ring, in Discord's shapes: available a plain dot (`presence.online`); away, quiet hours and out of office a crescent (`presence.idle`); do not disturb a dot with a bar (`presence.dnd`); inactive and offline / unknown a ring (`presence.offline`). In a call, in a meeting, presenting, busy and the other states keep Webex's badge. |
| `dialog` | `webex` (default) or `footer`: every dialog (confirmations, text input, plugin dialogs, ...) with a strong backdrop (a click on it closes the dialog), a borderless card, a large left-aligned title, a plain close X, and a footer strip with text-style secondary buttons and square filled primary buttons. Colours and sizes are the `dialog.*` values and `font.dialog_*` (`src/ui/theme/values.rs`). |
| `popups` | `webex` (default) or `flat`: every menu (context menus, the "…" menus, the composer's menus, submenus) on a `menu.background` surface with `menu.radius` corners, `menu.padding` and a soft shadow, no caret; rows `menu.item.height` high with `menu.item.radius` corners, `menu.item.text`, hovered in `menu.item.background:hovered` (the accent) with `menu.item.text:hovered`, destructive rows in `menu.danger.text` and hovered `menu.danger.background:hovered`, icons at the right, `menu.separator` lines. Combo boxes are filled fields (`select.*`: no outline, `select.radius`, `select.height`, a chevron that turns up while open) whose list sits right under the field on `select.list.background` with a `select.list.border`, `select.row.height` rows, a lighter hovered row and a round accent check on the current one. Tooltips take `tooltip.background` with `tooltip.radius` corners and a small arrow pointing at their control. Popovers (the shortcut search, the pickers' frame, the share dialog, the pinned messages, the reactions list) take the same surface. A person's card opens as a small popout beside what was clicked instead of a centred card (`user_popout.width`, `popout.background`): banner, picture with presence, name, e-mail, presence, the directory details, call / video / "…" buttons and a "Message @name" field. |
| `scrollbars` | `webex` (default) or `thin`: scroll bars without track or arrows; the message list's thumb is `scroll.thumb` (8 pt, always shown while it scrolls), other areas take a muted thumb of the text colour. Side lists with the thin bar (`scroll.thin.handle`) keep it. |
| `avatarFallback` | a list of 1 to 32 pictures (bundled or `user:` PNG, JPEG or WebP files, 1024 px a side at most) for people without a profile picture: each person gets one of them, picked by a stable hash of their Webex person id (FNV-1a of the id, modulo the number of pictures), so it stays the same across starts, renames and computers. Drawn round at every avatar size like a profile picture; a real profile picture always wins, and spaces keep their letter. The set is used only when every picture is there (a missing `user:` file is no finding, a bad one a warning); until then people show their initials. |
| `fonts` | `body`, `semibold` and `bold`: bundled TrueType or OpenType files (8 MB each at most), drawn before the system fonts. `body` is the UI font, `semibold` the weight of titles, names and selected labels, `bold` the weight of bold markup and headings in messages (without it, the semibold font). Remote fonts are refused. WOFF and WOFF2 files are not read: convert them to TTF first. |
| `images` | name → a bundled PNG, JPEG, GIF or WebP file (4 MB each at most), or a fixed `https://` URL. Webox fetches a URL once, without cookies and without adding anything to it, and caches it; the theme's card lists the hosts. `preview` is shown on the theme's card. |
| `userAssets` | `true`: `fonts`, `icons`, `sounds` and `avatarFallback` may also name files the person has on their own computer, as `"user:<path>"` (see [User assets](#user-assets)). |
| `sounds` | Webox sound id (see [Theme sounds](#theme-sounds)) → a bundled `.wav`, `.mp3`, `.ogg` or `.flac` file, 2 MB and 30 seconds at most, played instead of Webox's sound for that event. A file that fails, an unknown id or a missing file is a warning: Webox's own sound stays. |
| `icons` | Webox icon name (`chat-filled`, `settings-regular`, ..., as in `assets/icons` and the names layouts use) → a bundled `.svg` file drawn in place of that icon. It is drawn like the icon it replaces: as a shape in the colour Webox gives that icon (text and icon colours, hover and selected states), so its own colours do not matter; use `currentColor` or black. An icon file must be 256 KB at most, must not contain scripts, `<image>`, `<foreignObject>`, `<!DOCTYPE>` / entities or `@import`, may only link to `#id`s inside itself, and must draw something. A file that fails any check, an unknown icon name or a missing file is a warning: the built-in icon stays and the rest of the theme applies. |

### Theme patches

A package with `"kind": "patch"` is a **theme patch**: only `tokens`, `roles` and `values` (top level, `dark`, `light`)
and a `preview` image; no layout, fonts, icons, `extends`, `density` or `presence`. It is not used as the theme but **added**
on its card (Settings > Themes) and then applies over whatever theme is in use. Every added patch and every enabled
design plugin is listed under **Theme patches** in the person's order (**Move up** / **Move down**); a later patch wins
per colour and value. Design plugins take part through the legacy adapter: their palette (1.0) becomes roles, their accents
(1.3) the accent roles and token overrides, computed for the theme as patched so far, and their decorations (1.4) the
decorations (the last patch with any wins). The order is stored as `ui_theme_patches` (package ids, `"plugin:<key>"`).

Unknown keys are errors, so a misspelt key never silently does nothing. Paths are relative to the folder and must stay
inside it.

### User assets

Some fonts and icons may not be shipped in a theme, for example because their licence allows using them but not passing
them on. A theme with `"userAssets": true` can name such files as `"user:<path>"`, and Webox reads them from the theme's
**user-assets folder** on this computer:

| | |
| --- | --- |
| Windows | `%APPDATA%\WebOx\themes-user\<theme id>\` |
| Linux | `$XDG_CONFIG_HOME/webox/themes-user/<theme id>/` (default `~/.config/webox/...`) |
| macOS | `~/Library/Application Support/WebOx/themes-user/<theme id>/` |

```json
{
  "userAssets": true,
  "fonts": { "body": "user:fonts/regular.ttf", "bold": "user:fonts/bold.ttf" },
  "icons": { "microphone-regular": "user:icons/microphone.svg" }
}
```

- The folder belongs to the person, not to the package: updating, uninstalling and installing the theme again leave it
  alone. The person, a plugin they installed for this, or (for the built-in Discord theme) Webox itself fills it.
- A file that is not there is skipped without a finding: Webox's own font or icon stays, and the rest of the theme
  applies. So the theme works before anything was imported.
- A file that is there gets the same checks as a bundled one (fonts: TrueType or OpenType, 8 MB at most; icons: the
  checks above, 256 KB at most). One that fails is a warning, never an error, and Webox's own font or icon stays.
- Sounds: the sound checks (2 MB, 30 s, decodable). A failure is a warning as well.
- `user:` paths must stay inside the folder. Without `"userAssets": true` a `user:` path is an error.
- The theme's card on **Settings > Themes** says how many of the named files were found, and where the folder is.
  **Reload** reads them again; a plugin asks for that with `themes.reload`.
- A plugin gets the folder from `themes.user_assets_dir` (see **Host methods** under [Reference](#reference)) and may
  write only there.
- `webox --lint-ui` checks the manifest without reading the folder (as if nothing had been imported).

**The Discord theme** is built in and fills its own folder: its font (gg sans), icons, sounds and default avatars are
Discord's, which Webox does not contain. While it is the active theme, on every start and whenever it is chosen, Webox looks at the folder on a
background thread (`src/extras/themes/import_discord.rs`): missing or incomplete files are fetched from Discord's public
web client right away (a plain GET of `https://discord.com/app` and the files it names: no cookies, no account, no
redirects, https to discord.com only, timeouts and size caps). Otherwise, at most once a day, it compares the client's
bundle names with those of the last import (`import.json`) and imports again only when Discord changed them. The theme
draws with what is there meanwhile (on the very first start Webox's own font and icons) and takes the new files without a
restart. A failure is one log line; the next start tries again. Icons are found by their component's export name or by a
signature of their shapes, sounds by their name in the client's module map, never by hashed file names. The six default
avatars come from Discord's documented CDN endpoint `https://cdn.discordapp.com/embed/avatars/{0..5}.png` ("Default User
Avatar" under CDN Endpoints in Discord's [API reference](https://docs.discord.com/developers/reference)); those six URLs are
the only ones off discord.com the importer may fetch, and each must be a square PNG (32 to 1024 px, 256 KB at most). Discord
picks one as `(user_id >> 22) % 6` (legacy accounts: `discriminator % 5`); Webex ids are no Discord snowflakes, so the theme's
`avatarFallback` picks by a hash of the Webex person id instead. The theme's card offers **Re-import** and **Remove imported
files**. Sample and screenshot runs never fetch anything.

### Theme sounds

A theme can replace these sounds (`"sounds"` in its manifest). The ones Webox plays itself are replaced only while the
person keeps Webox's default: a ringtone or message sound chosen under **Settings** always wins, and so does "No sound".
The ones marked *theme only* are silent unless a theme gives them a sound. **Theme sounds** on **Settings > Themes** turns
them all off. Call sounds follow **Call sounds** under **Settings > Calling**.

| Id | When | Webox's sound |
| --- | --- | --- |
| `message` | a message arrives in a chat that is not open | Open (or the chosen message sound) |
| `call.ringtone` | an incoming call rings | Delight (or the chosen ringtone) |
| `call.ringback` | my outgoing call rings at the other end | Ringback |
| `call.declined` | the other side declined | BusyTone |
| `call.failed` | the call was not answered or failed | FastBusy |
| `call.ended` | a connected call ended | FastBusy |
| `call.joined` | I am connected to a call | theme only |
| `call.participant_joined` | someone joined my call (not those already there) | theme only |
| `call.participant_left` | someone left my call | theme only |
| `call.muted`, `call.unmuted` | I muted or unmuted my microphone | theme only |
| `call.reconnecting` | the call's media dropped and is reconnecting | theme only |

### Try it and check it

- **Lint:** `webox --lint-ui <folder | webox-ui.json | theme.zip | layout.json>` prints every finding as
  `error|warning: <file>: <JSON path>: <message>` and exits with 1 when there is an error (2 when the path cannot be
  read), so it can run in a theme's CI.
- **Hot reload:** **Settings > Themes > Open a theme folder** (or start Webox with `WEBOX_UI_DEV=<folder>`) loads the
  folder and applies it. Webox checks the folder's files once a second and reloads it on a change; a version with an
  error keeps the last good one and lists the findings. Repository installs are never watched.
- **Screenshots:** `WEBOX_UI_DEV=<folder> webox --sample --screenshot out.png` renders the theme with sample data.

### Publish a theme

Zip the folder (the manifest at the top level of the zip; stored or deflated entries, no zip64) and add an entry with
`"kind": "theme"` and one `"any"` file to a repository index (see **Repository index** under [Reference](#reference)).
Webox installs it under `themes/<id>/<version>/` next to the plugin folder, pins its SHA-256 like a plugin's, checks the
package before it replaces the installed version, and refuses a zip whose manifest `id` is not the entry's `pkg`.

---

## Reference

The authoritative description of the plugin API. Code comments link to the section names below.

<details>
<summary><b>Where plugins load from</b></summary>

| Source | Folder | Shown as |
|---|---|---|
| Repository install | `%APPDATA%\WebOx\plugins\<pkg>\<version>\<file>` (Linux: `$XDG_DATA_HOME/webox/plugins/...`, default `~/.local/share/webox/plugins`) | "Aus Repository: ...", can be updated and uninstalled |
| Plugin folder | `%APPDATA%\WebOx\plugins\*.dll` (Linux: `~/.config/webox/plugins/*.so`), `COLLABHOST_PLUGIN_PATH` | "Manuell installiert" |
| Program folder | `plugins/` next to `webox.exe`, `../lib/collabhost/plugins` (Linux and Nix only) | "Mitgeliefert" |

- With the side-loading policy on (`enableDllSideLoadingProtection`, see `docs/architecture.md`) only the program folder
  loads, and installing from repositories is off.
- `plugins/slash-commands` and `plugins/pride-theme` in this repository stay workspace members: Webox's own tests load
  them and must build them against the plugin API of the same commit. The copies users install live in `WeboxPlugins`,
  built in CI against a pinned plugin-api.

</details>

<details>
<summary><b>Plugin API contract</b> (currently 1.7)</summary>

`plugin-api` has a contract version `CONTRACT_MAJOR.CONTRACT_MINOR` (`CONTRACT` as a string, crate version 1.7.0).

History:
- 1.0 — the first interface.
- 1.1 — the contract symbol, nullable function pointers, panic-safe shims.
- 1.2 — plugin settings.
- 1.3 — accent themes.
- 1.4 — decorations (washes, host-drawn decorations, effects).
- 1.6 — named events and methods. After 1.6, new capabilities are names, not table entries. (There is no 1.5.)
- 1.7 — the data API (`data.*` methods, `data.changed`). No table change; the minor marks plugins that need it.

Checks:
- A plugin exports `collabhost_plugin_contract() -> u32` = `(major << 16) | minor` (added by `export_plugin!`). Plugins
  built before 1.1 have no such symbol and count as 1.0.
- Webox refuses a plugin built for another **major** version, or a **newer minor** version than its own.
- The repository index repeats it as `contract`, so incompatible plugins are greyed out before any download.

Bumping:
- **Minor**: something added at the end of `HostApi` / `PluginVTable` that older hosts lack.
- **Major** (and `ABI_VERSION` with it): a field removed, reordered or retyped.

What keeps the boundary stable:
- Only `#[repr(C)]` structs, integers, raw pointers, NUL-terminated UTF-8 strings and `extern "C"` function pointers
  cross it. No `String`, `Vec`, `Box`, `bool`, enums or trait objects.
- Function pointers are `Option<extern "C" fn ...>` (same layout as a plain pointer; null = `None`). Webox refuses a
  table with a missing entry instead of calling a null pointer.
- Each side frees what it allocated: plugin strings go back through the plugin's `free_str`, host strings through the
  host's.
- Panics never unwind across the boundary. Plugin-side shims catch them (the hook then reports "no change"), and so do
  the host callbacks. A panic in an `extern "C"` function would otherwise abort Webox.
- A plugin must not keep threads running after `stop` returns. Webox may unload the library afterwards (uninstall,
  update, "Reload").
- "Reload" (and the start) do not block the window: the old instances' `stop` and `destroy` run on a worker thread, which
  also hashes and opens the libraries (the library's own initialisers run there). Only the new instance and its `start`
  are made on the UI thread, a frame later. So `stop` must not need the UI thread, and `start` must return at once:
  start processes, write files and wait on a thread of your own. Switching a plugin off still calls `stop` on the UI
  thread, so keep it short there too (end your threads and processes without long waits).

</details>

<details>
<summary><b>Events and methods</b> (contract 1.6): the mechanism and naming rules</summary>

Since 1.6 the tables no longer grow per feature. A plugin receives **events** and calls host **methods** by name, with
JSON payloads, through one entry on each side:

- `PluginVTable.events: *const c_char` — space-separated events the plugin subscribes to (`Plugin::EVENTS`). Webox sends
  only these.
- `PluginVTable.on_event(inst, name, json) -> *mut c_char` — an event fired: its JSON answer (freed with the plugin's
  `free_str`), or null = not handled / no answer.
- `HostApi.call(ctx, method, json) -> *mut c_char` — a host method: its JSON result (freed with the host's `free_str`),
  or null = unknown method.

Webox reads `events` / `on_event` only from plugins that report 1.6. A panic in `on_event` or in a host method answers
null.

```rust
const EVENTS: &'static str = "settings.changed";
fn on_event(&mut self, name: &str, payload: &str) -> Option<String> { /* ... */ None }
// in start(host) or later:
if host.has("ui.toast") { host.call("ui.toast", r#"{"text":"Hallo"}"#); }
```

`host.capabilities` returns every method and event with its version as one flat object
(`{"host.capabilities":1,"ui.toast":1,...,"settings.changed":1}`). `Host::version(name)` / `Host::has(name)` read it, so
a plugin can detect something newer than its own contract and degrade when the host lacks it.

Naming and versioning:
- Names are `<area>.<name>`, lower case. Methods are verbs (`ui.toast`, `space.send`); events say what happened
  (`settings.changed`, `message.received`). Methods and events share one namespace.
- Payloads are JSON objects. They only gain **optional** fields; each addition bumps that name's version in
  `host.capabilities`. Readers ignore unknown fields.
- Anything incompatible (field removed, retyped, made required, new semantics) gets a **new name** (`space.history2`);
  the old one stays as long as it can.
- A method that cannot do its work answers `{"error": "..."}`. Null means only "no such method".
- Adding a method or event needs no contract bump: register it in `METHODS` / `EVENTS` in `src/extras/plugins/mod.rs`
  and list it here. The contract minor still goes up when the tables themselves change.

The fixed hooks of 1.0–1.4 stay; older plugins keep using them. `on_message(author, text)` is a display hook (called for
the rows on screen on every repaint, without a space or message id), and the `send` hook posts into whichever space is
open. A plugin that reacts to messages uses `message.received` and `space.send`. [Auto-Antwort](https://github.com/PianoNic/WeboxPlugins/tree/main/plugins/auto-reply)
uses all three.

**The read-only copy.** Host methods run on the plugin's thread, so they never touch the window's data. Instead the
window copies what they may read: the space list, the people and the newest 200 messages of every loaded space. It does
so only while an enabled plugin subscribes to `message.received` (a plugin that only reads subscribes and ignores the
event). The copy is made when such a plugin appears (with every list loaded so far), kept current, and dropped when the
last such plugin goes. `space.history`, `spaces.list`, `messages.search` and `people.search` read it, make no network
request and are safe from any thread. [Webex MCP](https://github.com/PianoNic/WeboxPlugins/tree/main/plugins/mcp) uses
them (with `ui.confirm` before every `space.send`) to let a local AI client read Webex through Webox.

</details>

<details>
<summary><b>Events</b> (what a plugin receives)</summary>

All events fire on the **UI thread**: answer at once and do slow work on a thread of your own. The number is the
payload version.

- **`settings.changed`** (1) — the plugin's setting values changed; also once before every start. Payload: all values
  (as `settings.get`). Answer ignored.
- **`message.received`** (1) — a message arrived live, once per message id, also your own (from any client). Answer
  ignored.
  ```json
  {"space": "…", "id": "…", "author": "…", "text": "…", "mine": false, "direct": true, "mentioned": false}
  ```
  `direct` = a 1:1 space, `mentioned` = it @-mentions you.
- **`message.deleted`** (2) — a message Webox had loaded was deleted (from any client), once per id. `text` is the last
  known plain text, `date` / `time` are UTC, `team` / `team_name` the space's team (`""` outside one; added in 2).
  ```text
  {"space", "space_name", "team", "team_name", "id", "author", "email", "text", "mine", "parent", "published_ms", "date", "time"}
  ```
  Answer `{"keep": true, "style": "text"|"overlay"|"plain", "collapsed"?: bool, "attachments"?: bool}` to keep it on
  screen, drawn as deleted (see [Deleted and edited messages](#reference)). Anything else: it goes as before.
- **`message.edited`** (2) — a loaded message's text changed, once per id and new text. `old_edited`: the old text was
  itself an edit (its original was never seen). Version 2 added `team` / `team_name`, `email`, `published_ms`,
  `old_edited`.
  ```text
  {"space", "space_name", "team", "team_name", "id", "author", "email", "mine", "published_ms", "old_edited", "old_text", "new_text"}
  ```
  Answer `{"history": [...], "current"?: spans, "inline"?: bool}`: earlier texts, oldest first, each a string or spans,
  shown above the text. Anything else: nothing shown.
- **`message.menu`** (2) — a message's menu opens (right click anywhere on it, or its "···"), once per opening.
  `deleted`: a deleted message a plugin keeps; `edited`: edited per the service, or showing earlier texts.
  ```text
  {"space", "id", "deleted", "edited", "mine", "link"?}
  ```
  `link` (version 2): the link, or the address of the link card, that was right-clicked.
  Answer `{"items": [{"id", "label", "icon"?, "danger"?}]}` (or the bare list): entries appended after a separator, at
  most 8 per plugin, labels at most 80 characters (entries without `id` or `label` are skipped). `icon` is a Momentum
  icon name (`delete-regular`; unknown = none), `danger` draws it red. Anything else: nothing added. Without a
  subscribed plugin the menu is unchanged.
- **`message.menu_action`** (2) — one of the plugin's own entries was picked (`item` = its `id`). Sent only to the
  plugin that offered it. Payload `{"space", "id", "item", "link"?}` (`link` as above, version 2). Answer ignored.
- **`space.menu`** (1) — a space's menu in the list opens (right click on its row or its "···"), once per opening.
  Payload `{"space", "title", "direct", "team"}`. Answer as `message.menu`; entries go after a separator at the end.
  Without a subscribed plugin the menu is unchanged.
- **`space.menu_action`** (1) — one of the plugin's space-menu entries was picked. Sent only to that plugin. Payload
  `{"space", "item"}`. Answer ignored.
- **`message.edit_tag_clicked`** (1) — "(edited)" below a message, or "Edited" in its header, was clicked. Both
  are buttons (pointer cursor) only while a plugin subscribes. `text` is the current plain text. Payload
  `{"space", "id", "text", "mine", "published_ms"}`. Answer ignored; the plugin may open `ui.dialog`.
- **`i18n.strings`** (1) — the plugin's translations are wanted: before it starts and after every language change.
  Payload `{"lang", "fallbacks"}`. Answer `{"strings": {"English source": "translation"}}`. See
  [Translations](#reference).
- **`data.changed`** (1) — a data subscription's result changed. Payload `{"sub", "rev", "ops"}`. Answer ignored. See
  [Data API](#reference).
- **`ui.action`** (1) — a node with `"event"` in one of the plugin's views was clicked. Payload `{"view", "id"}`. Answer
  ignored; set a new view or call `ui.dispatch` from here. See [Views](#reference).
- **`ui.view.shown`** (1) — one of the plugin's views appeared on screen or went. Payload `{"id", "visible"}`, so a
  hidden view needs no updates.
- **`chats.opened`**, **`chats.read`**, **`chats.send`**, **`chats.older`**, **`chats.reply`**, **`chats.edit`**,
  **`chats.delete`**, **`chats.react`**, **`chats.typing`**, **`chats.attachment`** (1) — see [External chats](#reference). Each
  goes only to the plugin that provides the chat.
- **`video.play`**, **`video.action`** (1) — see [Video links](#reference).
- **`ui.progress_cancelled`** (1) — Cancel was pressed on one of the plugin's progress cards (`ui.progress`). Payload
  `{"id"}`. Answer ignored; stop the work and remove the card with `{"id", "done": true}`.

</details>

<details>
<summary><b>Host methods</b> (what a plugin calls)</summary>

Call with `host.call(name, json)`. Results are JSON; `{}` means done. The number is the payload version.

- **`host.capabilities`** (1) — no argument. Returns `{name: version, ...}` for every method and event.
- **`ui.toast`** (1) — `{"text": "..."}`. Shown as "<plugin name>: text" (same as the `toast` hook): in the window while
  it is in front, otherwise as a desktop toast. Safe from any thread (it wakes the window).
- **`log.write`** (1) — `{"text": "..."}`. Written to the plugin log (same as the `log` hook).
- **`settings.get`** (1) — no argument. Returns the plugin's setting values (same as `settings_get`).
- **`settings.set`** (1) — `{"id": "...", "value": ...}`. Saves one of the plugin's own settings on the next frame,
  exactly like a change on its page: validated against the schema (a refused value goes to the plugin log), passwords
  into the OS keyring, then `settings.changed`. For values the plugin makes itself, e.g. a generated token.
- **`space.send`** (1) — `{"space": "...", "text": "..."}`. Posted into that space as a new plain-text message on the
  next frame, through the plugins' send hooks like a typed one. Dropped for a space you cannot write in. The composer is
  not touched.
- **`space.history`** (2) — `{"space": "...", "limit": n}` (default and at most 200). The last `limit` messages Webox has
  loaded, oldest first, system lines left out. `date` / `time` UTC as in `message.deleted`. Version 2 added everything
  but `author` / `mine` / `text`. No network request: a space never opened holds only what arrived live. From the
  read-only copy.
  ```text
  {"messages": [{"id", "author", "email", "mine", "text", "date", "time", "published_ms"}]}
  ```
- **`spaces.list`** (1) — `{"limit": n, "query": "..."}`, both optional (limit 50, at most 500). The space list in its
  order (latest activity first), hidden spaces left out, `query` matched in the title. `unread` is a flag (Webox keeps no
  count), `last` the list's display text of the last activity ("17:05", "Mo"), `writable` false for closed and
  announcement spaces (`space.send` drops those). From the read-only copy.
  ```text
  {"spaces": [{"id", "title", "direct", "unread", "last", "writable"}]}
  ```
- **`messages.search`** (1) — `{"query": "...", "space": "...", "limit": n}` (`space` optional; limit 20, at most 200).
  Returns `{"messages": [...]}` as `space.history` plus `"space"` / `"space_title"`, newest first: the loaded messages
  whose text contains `query`, case-insensitive. Webex's server-side search (which Webox's own message
  search uses) is not asked. From the read-only copy.
- **`people.search`** (1) — `{"query": "...", "limit": n}` (limit 20, at most 200). Contacts, then the people of the
  loaded spaces, each once, `query` matched in name or e-mail. `status` is the presence Webox follows, as the service
  names it ("active", "inactive", "dnd"; `""` = unknown). From the read-only copy.
  ```text
  {"people": [{"id", "name", "email", "status"}]}
  ```
- **`ui.confirm`** (2) — `{"text", "title"?, "ok"?, "cancel"?, "timeout"?, "options"?}` (timeout 120 s, at most 600). Shows a dialog
  ("<plugin name>: text", two buttons) and **blocks** until the person answers. Returns `{"ok": bool}`: `true` only for
  the `ok` button. The X, Esc, the timeout (`"timeout": true`) and switching the plugin off or uninstalling it all answer
  `false`, so a thread joined in `stop` never waits for it. Questions show one at a time. Refused on the UI thread
  (`on_event`, `start`): call it from a thread of your own. Version 2: `options` (at most 24 texts of 80 characters) adds a
  drop-down with the first one selected, and a confirmed answer has `"option"`, the index of the chosen one.
- **`ui.save_file`** (1) — `{"name"}` → `{"path"}`, or `{"cancelled": true}`. Shows the system's save dialog in the person's
  download folder with that file name (made safe: no path parts or reserved characters) and **blocks** until it closes.
  The plugin writes the file itself. One dialog per plugin at a time. Switching the plugin off answers `cancelled`. Refused
  on the UI thread.
- **`ui.progress`** (1) — `{"id", "text", "got", "total"?}` shows or updates a small card with a progress bar (`total` 0 or
  missing: no percentage) and Cancel (`ui.progress_cancelled`); `{"id", "done": true}` removes it. At most 8 cards per
  plugin, `text` at most 120 characters. The cards go when the plugin is switched off. Safe from any thread.
- **`ui.dialog`** (1) — a read-only dialog. Returns `{}`, or `{"error"}` with no title or no tabs.
  ```text
  {"title": "…", "tabs": [{"label"?, "time_ms"?, "text", "alt"?, "disabled"?, "hint"?}], "selected"?: 0, "switch"?: {"label": "…", "on"?: false}}
  ```
  An optional switch, a row of tabs (`label`, or `time_ms` shown as local "25.11.2026, 14:05"; a `disabled` tab is
  greyed out with `hint` as tooltip), and the selected tab's `text` (spans, see
  [Deleted and edited messages](#reference)), or its `alt` while the switch is on. `selected` defaults to the last tab.
  At most 50 tabs. Does not block, so it may be called from `on_event`. A new one replaces the one shown. It closes with
  "Close", the X or Esc, and when its plugin is switched off.
- **`clipboard.write`** (1) — `{"text": "..."}`. Puts the text on the clipboard on the next frame.
- **`ui.dispatch`** (1) — `{"action": "space.open", "space": "..."}`. Runs a UI action on the next frame with the same guards as the built-in UI (see "Actions and state keys"); a refusal shows its toast. Unknown actions and missing arguments are answered with `{"error"}`.
- **`message.keep`** (2) — `{"deleted": [...], "edited": [...], "replace": bool}`. Gives again what the answers to
  `message.deleted` / `message.edited` keep, e.g. after a restart. `deleted` entries are `message.deleted` payloads plus
  the answer's fields (`"style"`, `"collapsed"`, `"attachments"`); `edited` entries are
  `{"id", "history": [...], "current"?, "inline"?}` as the answer (version 2). `replace` first drops everything kept so
  far (`{"replace": true}` forgets it all). Lists already on screen are drawn again.
- **`reactions.show_avatars`** (1) — `{"enabled": true, "max": 3, "size": "small", "hide_self": false}`, every field
  optional (these are the defaults). Webox then draws small round avatars of the people who reacted inside each
  reaction chip, after the count: the first `max` (1–10, clamped) in the service's order, overlapping, then "+K" for
  the rest. `size`: `small` (14 pt) or `medium` (18 pt); anything else answers `{"error"}` and changes nothing.
  `hide_self` leaves your own reaction out. Hovering an avatar shows the name. Avatars come from the people and photo
  caches, no network request. `{"enabled": false}` turns them off. Remembered per plugin; a plugin switched off or
  unloaded stops counting, and with several the last enabled one wins. Without any, chips look as before. Safe from any
  thread. [Who reacted](https://github.com/PianoNic/WeboxPlugins/tree/main/plugins/who-reacted) calls it in `start`
  and on every settings change. It is a method, not a decoration bit: decorations belong to design plugins (the last
  enabled one wins, and a bit cannot carry `max` or `size`), while a method needs no table change, is versioned by name
  and can be checked with `host.has`.
- **`camera.filter`**, **`camera.source`**, **`media.open`**, **`media.read`**, **`media.close`** (1) — see
  [Camera pictures](#reference). Safe from any thread.
- **`i18n.language`** (1) — `{}` → `{"lang": "de", "fallbacks": ["de_CH", "de"]}`: the active Webox language, as
  `i18n.strings` sends it. See [Translations](#reference). Safe from any thread.
- **`data.model`**, **`data.get`**, **`data.query`**, **`data.subscribe`**, **`data.unsubscribe`** (1) — the typed data
  model and its query language, see [Data API](#reference). Safe from any thread.
- **`ui.view.set`** (1) — `{"id": "status", "tree": {...}}`. A declarative view (see [Views](#reference)), validated and
  compiled once; it replaces the plugin's view of that id. Returns `{}`, or `{"error"}` listing every finding with its
  JSON path (nothing is replaced then). `id`: 1 to 64 letters, digits, `.`, `_`, `-`; at most 16 views per plugin. Safe
  from any thread; sets wake the window at most 30 times a second per plugin.
- **`ui.view.clear`** (1) — `{"id": "status"}` removes that view, `{}` all of the plugin's views. They also go when the
  plugin is switched off.
- **`chats.spaces`**, **`chats.messages`**, **`chats.status`**, **`chats.sent`**, **`chats.provider`**, **`chats.typing`**,
  **`chats.attachment`**, **`chats.notify`**, **`chats.avatar`** (1) — conversations of another service in Webox, see
  [External chats](#reference). Safe from any thread.
- **`video.source`** (1) — the answer to `video.play`, see [Video links](#reference). Safe from any thread.
- **`plugin.data_dir`** (1) — `{}` → `{"path": "..."}`: the plugin's own folder (`plugin-files/<plugin key>` in Webox's
  configuration folder), created if missing, readable only by the user on Linux and macOS. It is deleted when the plugin
  is uninstalled (not on an update). Safe from any thread.
- **`themes.user_assets_dir`** (1) — `{"theme": "<theme id>"}` → `{"path": "..."}`: that theme's user-assets folder (see
  [User assets](#user-assets)), created if missing. The id must be a theme id (reverse-DNS, lower case); the theme does not
  need to be installed yet. A plugin that imports files for a theme writes them below this folder and nowhere else, as
  the paths the theme's manifest names after `user:`. Safe from any thread.
- **`themes.reload`** (1) — `{"theme": "<theme id>"}`. Loads that theme again on the next frame and applies it again if it
  is in use, so files written into its user-assets folder show at once. Does nothing for a theme that is not installed or
  open as a theme folder. Safe from any thread.

</details>

<details>
<summary><b>External chats</b> (methods and events <code>chats.*</code>)</summary>

A plugin can show conversations of another service in Webox, each row and the open chat with the plugin's `label`
("Teams"). The message list and its message actions are Webox's own; the message box is a plain one whose text goes to the
plugin. Check `host.has("chats.spaces")` first: older versions of Webox lack all of this, and `host.has("chats.reply")` (or
any other name below marked "v2") for the second version.

Where they appear is the person's choice, per plugin (Settings > Plugins > the plugin, **Show in its own space**, on by
default):

- **In a space of their own**: the plugin gets an icon in the navigation (the rail under Messaging; in the Discord-like
  layouts a server icon in the server bar) with a dot while one of its chats is unread. It opens a list of only the plugin's
  chats, under the service's name, next to the open chat.
- **With the Webex spaces**: in the space list under the plugin's heading ("Teams chats"); their unread chats count for the
  Messaging dot.

**Capabilities.** What the person can do besides sending follows the events the plugin listens to (its `EVENTS`):
`chats.reply` (Reply), `chats.edit` (Edit message, the up arrow in an empty message box), `chats.delete` (Delete
message), `chats.react` (reactions: quick reactions, the picker, clicking a chip), `chats.typing` (Webox says when the
person types) and `chats.attachment` (pictures). Webox draws a control only for an event the plugin listens to; editing
and deleting only for the person's own messages (`mine`). Forwarding, quoting into a Webex space, reminders, flags and
message links never exist there.

Methods (answer `{}` or `{"error"}`, safe from any thread):

- **`chats.provider`** — `{"name"?, "section"?, "icon_svg"?, "icon_png"?}`. Optional (newer than the other methods: check
  `host.has("chats.provider")`). How the plugin's chats are presented: `name` is the service ("Microsoft Teams", the icon's
  tooltip and the title of its space), `section` the heading of its chats ("Teams chats"), and the icon either `icon_svg`
  (SVG markup) or `icon_png` (a base64 PNG). Write the texts in English; Webox shows them through the plugin's
  [translations](#reference). Each call replaces the previous one; it may come before the first `chats.spaces` (the icon
  then shows with an empty list, e.g. before signing in). Without it (and for a plugin that predates it) the name is the
  plugin's own, the heading "&lt;name&gt; contacts" and the icon its initials. An SVG is checked like a theme's icon (at most
  256 KB, no scripts, entities, embedded documents or outside references, something visible) and drawn in its own colours; a
  PNG may have 256 KB and 1024 x 1024 px. An SVG is a mask, like Webox's own navigation icons: only its shape counts (its
  colours are dropped) and it is drawn in the navigation's icon colour (at rest, selected, on the server bar's highlight), so
  draw a one-colour glyph on a transparent background, filling a square view box as a 24 px icon does. A PNG keeps its
  colours and is shown as a square with rounded corners. An icon that fails these checks refuses the whole call (`{"error"}` says why) and keeps the previous one.

- **`chats.spaces`** — `{"label", "spaces": [{"id", "title", "direct"?, "unread"?}]}`. The plugin's whole list, in display
  order; it replaces the previous one. Messages of chats no longer listed are dropped.
- **`chats.messages`** — `{"space", "messages": [...], "remove"?: [ids], "replace"?: bool, "start"?: bool}`. Adds
  messages, or replaces those with the same id, sorted by time. `remove` takes messages out, `replace` first drops what
  was there, `start` says that nothing older exists. The space must be listed. Each message:
  ```text
  {"id", "author", "author_id"?, "text", "html"?, "mine"?, "published_ms", "edited"?,
   "edited_ms"?, "deleted"?, "reply_to"?, "reactions"?: [...], "attachments"?: [...],      (the second line: v2)
   "system"?}                                                                               (chats.messages version 2)
  ```
  - `html` is drawn instead of `text` by the same HTML-subset reader as Webex messages; nothing in it is ever loaded.
    Mentions are part of it (as text).
  - `edited_ms` (> 0) marks it edited like `edited`.
  - `system` (`host.version("chats.messages")` 2 or later): something that happened in the chat rather than a message, one
    of `"call"` (a call or meeting held, ended or recorded), `"missed_call"`, `"join"`, `"leave"`, `"rename"` or `"other"`
    (also any other value). It is drawn as a system row, like Webex's "... started a call": its `text` as one line (at most 480
    characters, the plugin's own words, already in the person's language) with the kind's icon, no author, avatar or
    actions; `html`, `reactions` and `attachments` are left out, and one without text is left out. Older versions of Webox
    ignore it and show an ordinary message, so give such a message an `author` (the service's name) as well.
  - `deleted`: the message is gone on the service. Webox shows "This message was deleted." in its place, without its
    text, reactions or pictures, and offers no action on it.
  - `reply_to`: the id of the message it answers. When `html` does not start with a quote (`<blockquote>`) of its own and
    that message is loaded, Webox puts a quote of it (author, first line) in front, drawn as a Webex reply's quote.
  - `reactions`: `[{"emoji", "count", "mine"?, "people"?: [names]}]`, at most 50 per message, 50 names each. `emoji` is
    the emoji itself ("👍"); a text with letters is left out, so is a count of 0 (and the second of the same emoji).
  - `attachments`: `[{"id", "kind": "image", "name"?, "mime"?, "size"?, "width"?, "height"?}]`, at most 20. Only pictures
    (`kind` `image`) are drawn, inline as in Webex; any other kind is left out (name files in `text` / `html`). The
    bytes come from the plugin only, see `chats.attachment`.
- **`chats.status`** — `{"text", "error"?}`. A line above the message box of the plugin's chats (`""` clears it).
- **`chats.sent`** — `{"id", "error"?}`. A `chats.send`, `chats.reply`, `chats.edit`, `chats.delete` or `chats.react` is
  done. With an `error` it is shown; the text of a send or reply goes back into the message box. Answer each one: Webox
  keeps at most 50 waiting (an unanswered edit, delete or reaction is forgotten after 2 minutes).
- **`chats.typing`** (v2) — `{"space", "person", "name"?, "on"?}`. Someone types in the chat ("Anna is typing…" above the
  message box); `on` false: stopped. Shown for 10 s unless said again; their next message ends it as well.
- **`chats.attachment`** (v2) — `{"space", "message", "attachment", "data"}` (base64, at most 16 MB) or `{..., "error"}`:
  the bytes of a picture Webox asked for with the `chats.attachment` event. Bytes for a picture it did not ask for are
  refused. With an error the picture shows that it failed to load.
- **`chats.avatar`** (v3) — `{"space", "data"}` or `{"person", "data"}` (base64 PNG, JPEG, GIF or WebP, at most 1 MB). The
  picture of a chat (its row, instead of initials; the space must be listed) or of a person (the avatar of the messages whose
  `author_id` it is). Each call replaces that one's picture; at most 2000 per plugin. Check `host.has("chats.avatar")`:
  older versions of Webox lack it.
- **`chats.notify`** (v2) — `{"space", "text", "author"?, "title"?, "mention"?}`. A desktop notification for a new
  message, shown like a Webex message's: quiet hours, Do not disturb, "mentions only" (`mention`), the preview setting
  and the taskbar flash apply, and nothing shows while that chat is open in the active window. A click opens the chat.
  `title` defaults to the chat's title.

Events (only to the plugin that provides the chat, answer ignored, UI thread: return at once):

- **`chats.opened`** — `{"space"}`. The chat was opened: give its messages with `chats.messages`.
- **`chats.read`** — `{"space", "id"}`. Its newest message is on screen in the active window. Not sent with read receipts off.
- **`chats.send`** — `{"space", "id", "text"}`. Send this text, then call `chats.sent` with the same `id`.
- **`chats.older`** — `{"space", "before"}`. The person scrolled to the top; answer with `chats.messages`.
- **`chats.reply`** (v2) — `{"space", "id", "parent", "text"}`. Send `text` as an answer to message `parent`; then
  `chats.sent`.
- **`chats.edit`** (v2) — `{"space", "id", "message", "text"}`. The person's own message gets this text; then
  `chats.sent`, and give the changed message with `chats.messages`.
- **`chats.delete`** (v2) — `{"space", "id", "message"}`. Delete the person's own message (Webox asked first); then
  `chats.sent`, and `remove` it or give it with `deleted`.
- **`chats.react`** (v2) — `{"space", "id", "message", "emoji", "on"}`. Add (`on`) or take back the person's reaction.
  Webox changes the chip at once; give the message again with `chats.messages` when the service has it.
- **`chats.typing`** (v2) — `{"space", "on"}`. The person started typing (at most once every 5 s while the text changes)
  or emptied the message box / sent it. Not answered.
- **`chats.attachment`** (v2) — `{"space", "message", "attachment"}`. A picture is on screen and its bytes are wanted;
  asked once per picture. Fetch it from the service yourself and answer with the `chats.attachment` method.

Limits per plugin: 500 spaces, 30 spaces with messages (the one updated longest ago is dropped and gets `chats.opened`
again when it is opened), 1000 messages per space and per call, 50 actions waiting for `chats.sent`, 32 000 characters of
text and 64 000 bytes of HTML per message (longer HTML is left out), 300 characters per id, 120 per title or name, 24 per
label, 40 per heading, 20 people typing per chat, 20 notifications waiting. Control and text-direction characters are taken
out.

What Webox guarantees:

- Nothing about an external chat reaches Webex. The chats are kept apart from the spaces, messages, drafts and the selected
  space, and every id (pictures included) starts with `external:`, which `Client::req` (the one way requests enter the
  cloud thread, `src/cloud/external.rs`) refuses for every kind of request.
- What is typed there, and every action on its messages, goes only to the chat's plugin: no send hook, slash command,
  `message.*` event, menu entry of another plugin, draft file, read-only copy or data API (its notifications included)
  sees it, and no plugin can post into it with `space.send`.
- Webox never fetches anything of the other service: pictures are only the bytes the plugin hands over, so the service's
  sign-in never leaves the plugin.
- Calls, files other than pictures, GIFs, threads, forwarding, scheduled sending and link previews do not exist there.
- Everything goes when the plugin is switched off. Nothing is written to disk by Webox.

</details>

<details>
<summary><b>Video links</b> (a plugin as the video source; <code>video.*</code>)</summary>

A plugin can supply the media behind a video link card. Webox fetches and plays it in its own player (bar, keys, full screen
and speaker as for shared videos, in the theme's look). Cards with a play button are YouTube links today. Without a plugin
that takes the link they play in YouTube's own player.

- **`video.play`** (event) — the person pressed play. Payload `{"id", "url", "title", "start"}`: `url` is the video's plain
  address, `start` in seconds. Webox sends nothing else and never before that press. Answer `{"take": true}` at once and
  work on a thread of your own; enabled plugins are asked in order until one takes it.
- **`video.source`** (method) — the answer, within 45 seconds:
  ```text
  {"id", "qualities": [{"label", "video", "audio"?, "bytes"?}], "selected"?: 0, "buttons"?: [{"id", "label", "icon"?}]}
  {"id", "error": "why not"}
  ```
  `video` is the address of an MP4 or WebM file. With `audio` (MP4 or WebM with sound only) the picture comes from `video`
  and the sound from `audio`; `bytes` is the size of `video`, for the progress when the server names none. `buttons` are shown in the player's bar (`icon`: a Momentum icon name, the label is the
  tooltip). An answer that is late or for an unknown `id` gets `{"error"}`.
- **`video.action`** (event) — one of the buttons was pressed: `{"url", "title", "button"}`. Sent only to the plugin that
  plays the video. For a download, ask with `ui.confirm` (`options`) and `ui.save_file`, and show `ui.progress`.

What Webox checks: addresses must be https to a public host name (no IP literals, local names, user names or passwords),
also after each of at most 5 redirects, and only public IP addresses are connected to. No cookies, tokens or Webex data are
sent. The server's type must be `video/mp4`, `video/webm`, `audio/mp4` or `audio/webm`, the content must be MP4 or WebM, and a
file may have 2 GB at most. Files are streamed into the playback cache and deleted when the player closes. At most 24
qualities (labels of 24 characters) and 4 buttons (60 characters).

When no plugin takes the link, or the one that does is switched off, answers late, with an error or with addresses that cannot
be fetched or played, the link plays in YouTube's own player. If a plugin had taken it, a toast says why.

</details>

<details>
<summary><b>Data API</b> (contract 1.7; methods <code>data.*</code>, event <code>data.changed</code>)</summary>

Everything Webox keeps in memory, as one typed model (`webox-data/1`) with stable ids: me, people and their presence,
spaces, teams, loaded messages (reactions, files, link previews, quotes, read receipts, kept deleted messages), the
current call and its participants, call history, meetings and calendar events, toasts on screen, display settings,
message reminders and scheduled messages, and the plugin list. No call makes a Webex request. The design, the full
inventory and the theme side are in [data-api.md](data-api.md); the generated field list is
[data-model.json](data-model.json) (also the answer of `data.model`).

**Model rules.** Times are Unix milliseconds. Images are opaque handles (`"img:person:<id>"`), never URLs or tokens.
A field that is not known is absent (left out of the item). Fields, kinds and enum values are only ever added within
`webox-data/1`; treat unknown enum values as "other". A person's id is the Webex person id, or `"email:<address>"` while
only the e-mail is known; when the id arrives, subscriptions get a `rekey`. Relations hold the target's id and can be
followed in queries and `fields` with a dot: `peer.presence.state`.

| Collection | Entity | Contents |
|---|---|---|
| `people`, `contacts` | `person` | everyone Webox knows / the people of my spaces |
| `presence` | `presence` | presence per person (same id as the person) |
| `spaces`, `teams` | `space`, `team` | my spaces (hidden ones only when the query names `hidden`), my teams |
| `messages(space)`, `thread(message)` | `message` | loaded messages of a space, oldest first / a thread root and its replies |
| `calls`, `call_history` | `call`, `call_record` | the current call (0 or 1), call history once loaded |
| `meetings`, `notifications` | `meeting`, `notification` | running meetings and calendar events, toasts on screen |
| `settings`, `reminders`, `plugins` | `setting`, `reminder`, `plugin` | display settings (a whitelist: no token, ids, paths or e-mail), reminders and scheduled messages, plugins |
| `me`, `app` | `me`, `app` | one item each: the signed-in user, the window's state |

**Queries** are text (or the same as JSON, `{"from", "where", "search", "group", "sort", "limit", "offset"}`):

```text
people where presence.online and name ~ $q sort name limit 50
spaces where kind == 'direct' or team == null sort -last_activity
messages($space) where author == @me and at > now() - days(7) sort -at
contacts search $q in name, email, presence.text
spaces where len(members) >= 3 and any(members, presence.in_call)
teams sort name; spaces where favorite and team == null sort title
```

- Clauses: `where`, `search <value> in <fields>` (matches only, prefix matches first), `group by`, `sort a, -b` (`-` =
  descending; absent values sort last), `limit` (default 500, at most 5000), `offset`. `;` joins queries; each item
  then carries `"entity"`.
- Operators: `== != < <= > >=`, `in` (in a list), `contains`, `starts_with`, `~` (contains, ignoring case and accents),
  `and`, `or`, `not`, parentheses, `+` / `-` on numbers. Values: fields, `'text'` / `"text"`, numbers, `true`, `false`,
  `null`, `[lists]`, `$params` (from `params`; `$space.selected` and `$nav.page` read the window when not given), `@me`
  (my person id; `@me.person.name`).
- Functions: `len` / `count`, `any(list, expr)`, `all(list, expr)` (inside, fields are the item's; `it` is the item),
  `now()`, `minutes(n)`, `hours(n)`, `days(n)`, `lower(s)`.
- Every query is checked against the model before it runs. Errors say what and where:
  `query: column 14: 'nmae' is not a field of person (did you mean 'name'?); fields: id, name, ...`.

**Methods** (each answers `{"error": "..."}` when it cannot do its work):

- **`data.model`** — `{}` → `{"version": "webox-data/1", "entities": {...}, "collections": [...], "types": {...}, "functions": [...]}`.
- **`data.get`** — one entity by id. `fields` optional (default: every stored field).
  ```json
  {"entity": "person", "id": "8f0c…", "fields": ["name", "presence.state", "presence.until"]}
  → {"item": {"id": "8f0c…", "name": "Anna Berg", "presence": {"state": "meeting", "until": 1764082800000}}, "rev": 42}
  ```
- **`data.query`** — `{"query", "params"?, "fields"?, "limit"?, "cursor"?}` → `{"items", "total", "rev", "cursor"?, "groups"?}`.
  `limit` is the page size (default 100, at most 5000); pass `cursor` back for the next page. `total` counts the result
  before paging; `groups` (with `group by`) lists `{"key", "count", "start"}`.
  ```json
  {"query": "spaces where unread sort -last_activity", "fields": ["title", "peer.name"], "limit": 20}
  → {"items": [{"id": "Y2lz…", "title": "Anna Berg", "peer": {"name": "Anna Berg"}}], "total": 1, "rev": 9}
  ```
- **`data.subscribe`** — `{"id", "query", "params"?, "fields"?, "limit"?}` → the first page like `data.query` plus
  `{"sub": id}`. The plugin must list `data.changed` in its `EVENTS`. `limit` is how many items it follows (default 500,
  at most 5000). The same `id` again replaces the subscription. At most 32 per plugin.
- **`data.unsubscribe`** — `{"id"}` → `{}`.

**Event `data.changed`** (1) — what changed in one subscription's result, only the subscribed fields:

```json
{"sub": "online", "rev": 10, "ops": [
  {"op": "insert", "at": 3, "item": {"id": "…", "name": "…", "presence": {"state": "active"}}},
  {"op": "update", "id": "…", "set": {"presence.state": "meeting", "presence.until": 1764082800000}},
  {"op": "move", "id": "…", "to": 0},
  {"op": "remove", "id": "…"},
  {"op": "rekey", "from": "email:a@b.c", "to": "8f0c…"}]}
```

Apply the ops in order: `remove` drops the item, `insert` puts it at index `at`, `move` takes it out and puts it at `to`
(indices of the list as it is at that op), `update.set` replaces the named fields (dotted names as in `fields`). A
change to a field the subscription does not select sends nothing. `rev` goes up by one per event: after a gap (a busy
plugin), call `data.query` again; more than 1000 ops arrive as `{"op": "reset"}` (query again). Events come on the UI
thread after the frame's work, at most 10 per second per subscription.

**Limits and cost.** 5000 items per query part and subscription, 32 subscriptions per plugin, a query text of at most
4096 characters. The store exists only while a plugin uses it (calls a `data.*` method or lists `data.changed`); it is
dropped when the last such plugin is switched off. It is updated only where Webox's state changed, and a subscription
runs again only when a field it reads changed. A call from a plugin thread right after the store was switched on waits
up to 2 s for its first fill; on the UI thread (`start`, `on_event`) it answers at once, with `"ready": false` while the
store is still empty (a subscription made there gets the items as `insert` ops). Device lists (`me.cameras`,
`me.audio.inputs` / `outputs`), `me.features` and `call.stats` are read when asked (device lists never on the UI thread),
cannot be filtered or sorted, and are not followed by `data.changed`. Typing indicators that expire without a "stopped
typing" event update with the next change.

**Permissions.** Plugins are native code with full access, so no scope refuses them. Webox records which scopes of
[data-api.md section 6](data-api.md#6-privacy-and-permissions) a plugin's reads used (for example `messages.content`),
so Settings > Plugins can show "reads message content". Themes get the scope checks; plugins do not.

```rust
const EVENTS: &'static str = "data.changed";
fn start(&mut self, host: Host) {
    // people who are in a call or meeting right now, with their status line
    let first = host.call("data.subscribe", r#"{"id": "busy", "query": "people where presence.in_call sort name",
        "fields": ["name", "presence.state", "presence.until"]}"#);
    // first: {"sub": "busy", "items": [...], "total": n, "rev": r}
}
fn on_event(&mut self, name: &str, payload: &str) -> Option<String> {
    // name == "data.changed": {"sub": "busy", "rev": …, "ops": [...]}; apply the ops to the list kept from `first`
    None
}
```

</details>

<details>
<summary><b>Views</b> (declarative widgets; methods <code>ui.view.*</code>, events <code>ui.action</code>, <code>ui.view.shown</code>)</summary>

A plugin cannot draw, but it can describe a small widget tree that Webox draws with its own primitives
(docs/theming-engine.md §4). The tree is parsed, validated and compiled once per `ui.view.set`; each frame only lays out
and paints the compiled tree. A layout places it with `{"view": "<plugin key>/<view id>"}`: a view in a region at the edge
of what is left becomes a side panel there, one that fills the middle (no component there) becomes the central panel.

A node is an object with exactly one kind key:

| Kind | Value | Own keys |
| --- | --- | --- |
| `row`, `column` | the children | `gap` (pt), `align`: `start` / `center` / `end` / `stretch` across the axis (row: `center`, column: `stretch`) |
| `stack` | the children, on top of each other | (children use `anchor`) |
| `text` | the text | `font`: a role of the type scale (`caption`, `small`, `secondary`, `label`, `body`, `body_large`, `subtitle`, `title`, `heading`, `banner`, `display`, `hero`) or a size 6–64; `weight`: `regular` / `semibold`; `color`, `hover_color`; `wrap`; `halign` |
| `icon` | a Momentum icon name (`plus-regular`) | `size` (16), `color` (`text2`), `hover_color` |
| `separator` | `horizontal` / `vertical` | `color` (`sep`): a 1 pt line along the box's top or left edge |
| `spacer` | `{}` | grows unless it has `w` / `h` |

Every node also takes: `w`, `h` (pt; default: its content), `grow` (takes a share of what its row or column leaves), `pad`
(1, 2 or 4 numbers: all, [x, y], [left, top, right, bottom]), `offset` [dx, dy] (after layout), `anchor` in a stack
(`fill` default, `center`, `left`, `right`, `top`, `bottom`, `top_left`, ...), `fill`, `hover_fill`, `stroke` [width,
colour], `radius`, `circle`, `fade` (seconds the hover fill fades in), `tooltip`, and what a click does: `"action": "<bus
id>", "args": {...}` (an action of "Actions and state keys", with the same guards as the built-in UI) or `"event": "<id>"`
(sent back to the plugin as `ui.action`). A click on a child does not also fire its parent.

Colours are theme names only, never values: a role of the resolved theme (`win`, `card`, `conv`, `composer`, `selected`,
`hover`, `search`, `text1`, `text2`, `accent`, `link`, `sep`, `green`, `badge`, ... — the fields of `Th` in
`src/ui/theme/mod.rs`), a component colour (`chat_header.call_button.background`, see `src/ui/theme/values.rs`), or
`white`, `black`, `transparent`. Unknown kinds, keys, colours, fonts, icons and actions are errors. Limits per view: 256
nodes, 8 levels, 4 KB of text.

A **theme's views** live in its layout file and also bind data (docs/data-api.md §3; plugins cannot use these keys):

```json
"data": { "scopes": ["me.basic", "people.basic", "people.presence"], "actions": [],
          "params": { "tab": "online", "q": "" },
          "sources": { "people": "contacts where ($tab == 'all' or presence.online) and name ~ $q sort name" } },
"views": { "people": { "column": [
    { "input": "$q", "hint": "{t('Search')}", "h": 36 },
    { "text": "{t('Online') | upper} — {count(people)}", "font": "caption", "weight": "semibold", "color": "text2" },
    { "list": "people", "as": "p", "row_h": 62, "grow": true, "empty": { "text": "{t('Nobody here yet')}" },
      "item": { "row": [ { "avatar": "{p}", "size": 32, "presence": true },
                         { "text": "{p.name}", "color": "{p.presence.online ? 'text1' : 'text2'}", "grow": true } ],
                "gap": 12, "action": "space.open", "args": { "space": "{p.direct}" } } } ] } }
```

| Kind | Value | Own keys |
| --- | --- | --- |
| `list` | a source | `as` (the item's name), `item` (a node, or one per kind: `{"person": ..., "space": ...}`), `row_h`, `empty`, `scrollbar`: `thin` |
| `repeat` | a source | `as`, `item`, `gap`, `empty`; at most 64 items, those that do not fit whole are left out |
| `switch` | an expression | `cases` (value → node), `default` |
| `avatar` | an expression: a person or space | `size`, `presence` |
| `input` | `$<param>` | `hint`, `font`, `weight` |

Any node of a theme's view also takes `when` and `enabled` (expressions) and `"set": {"<param>": value}` (a click sets a
param). Texts are format strings: `{expression}` parts, `{{` / `}}` for braces. A `color`, `fill`, `hover_fill` or `icon`
may be `{condition ? 'a' : 'b'}`. Expressions: paths from an item (`p.presence.state`, `@me.person.name`), `$params` and
the state keys (`$space.selected`), literals, `not` / `and` / `or`, `==` `!=` `<` `<=` `>` `>=`, `c ? a : b`, `t('…')`
(translated), `count(source)`, `len(x)`, and the formatters `upper`, `lower`, `date`, `datetime`, `rel`, `presence`,
`status_line`, `default(x)`. Every field read must be in `data.scopes`; a sensitive scope the user did not grant reads as
empty. Actions are the theme catalogue: free ones (navigation, `space.open`, `space.new`, `search.open`,
`settings.open`, `panel.toggle`, ...) and those of a declared tier (`write.spaces`: `space.favorite*`; `write.calls`:
`call.mute`, `call.video`, `call.hang_up`); they run only from a click.

```json
{ "row": [
    { "icon": "headset-regular", "size": 20 },
    { "text": "In a call", "font": "secondary", "color": "text2", "grow": true },
    { "text": "Mute", "event": "mute", "fill": "accent", "hover_fill": "link", "radius": 8, "pad": [12, 6], "color": "white" } ],
  "gap": 8, "pad": 8 }
```

</details>

<details>
<summary><b>Translations</b> (optional; event <code>i18n.strings</code>, method <code>i18n.language</code>)</summary>

Write every text of a plugin in English. Webox shows that English unless the plugin also supplies translations. Nothing
else changes: same contract 1.6, no new table entry.

1. List `i18n.strings` in your `EVENTS`.
2. Webox sends it once the plugin starts and again whenever the language changes:

   ```json
   { "lang": "de", "fallbacks": ["de_CH", "de"] }
   ```

   `lang` is the active Webox language code (as in **Settings > General > Language**); `fallbacks` is the chain to try, most
   specific first (the user's locale, then the code, then its base language).
3. Answer with the strings you have for the first language you know, keyed by the exact English text:

   ```json
   { "strings": { "Replace :) with 🙂": "„:)“ durch 🙂 ersetzen", "Counter reset": "Zähler zurückgesetzt" } }
   ```

Webox keeps the table per plugin and applies it to everything it draws from the plugin: its name and description, the
settings page (section titles and descriptions, labels, help texts, choice options, the file filter name),
`message.menu` / `space.menu` entries, `ui.dialog` (title, tab labels and hints, the switch label) and toasts. A text
missing from the table, an empty answer or no answer at all shows the English text. A plugin that does not subscribe is
unchanged.

For text the plugin builds itself (messages it sends, dynamic toast text, the result of a settings button), call
`i18n.language`: it returns the same `{"lang", "fallbacks"}` object.

```rust
const EVENTS: &'static str = "i18n.strings";
fn on_event(&mut self, name: &str, _json: &str) -> Option<String> {
    (name == "i18n.strings").then(|| r#"{"strings":{"Counter reset":"Zähler zurückgesetzt"}}"#.to_string())
}
```

The example answers German for every language; a real plugin picks the table from `lang` / `fallbacks` and answers
`{"strings": {}}` (or nothing) for a language it doesn't have.

</details>

<details>
<summary><b>Deleted and edited messages</b> (message logger hooks, diff spans)</summary>

**Detection.** Webox compares every list of a space it receives with the one it replaces. A message that turned into the
"… deleted …" row (same id), or that is missing although the new list reaches back to it, was deleted. A message
whose text changed was edited. Only messages Webox had loaded count: what changed while Webox was closed, or in a space
not opened since start, fires nothing. In a loaded space a live delete or edit folds the list again at once (the
service's `tombstone`, cloud/activities), so the events come right away.

**Deleted message styles** (the answer to `message.deleted`):
- `"style": "text"` — kept where it was written (the "deleted" row, which stands at the deletion time, goes). Text in
  danger red with "(deleted)" below, pictures grey (in colour under the pointer).
- `"style": "overlay"` — text keeps its colour, a red wash lies over the message.
- `"style": "plain"` — drawn like any message (no red, no "(deleted)", pictures in colour), e.g. after the person
  switched the highlight off.
- `"collapsed": true` — a run of such messages of one day without replies folds into one row "N deleted messages"
  (link colour, arrow) that unfolds on a click.
- `"attachments": false` — drawn without its pictures, files ("📎" lines) and link cards.

A kept deleted message has no toolbar. Its menu (right click) has only "Copy message" (plus the text or picture
actions of what was clicked) and the plugins' `message.menu` entries. A menu never starts or ends with a separator.

**Edit history** (the answer to `message.edited`): `{"history": [...]}` shows the earlier texts above the text, with
"(edited)" below it.
- An entry is a string (struck through, secondary grey) or **spans**: `[{"text", "kind"?}]` (or `{"spans": [...]}`).
  Kind `"added"` (green), `"removed"` (red, struck through) or none (secondary grey), e.g. a diff against the next
  version. At most 400 spans and 20,000 characters per line.
- `"current"`: the current text as spans. Its `added` parts are drawn green in the message when the spans spell exactly
  the text Webox shows (rich text or emoji that change it leave it as is).
- `"inline": false`: no earlier text in the message, only "(edited)".

Without such a plugin Webox draws every list exactly as received.

**Keeping and forgetting.** Kept messages are local: Webox holds them in memory while a plugin that listens to either
event is on, and never sends them anywhere. To keep them across restarts the plugin stores the payloads itself
(`host.set`) and gives them back with `message.keep` on start. To forget one message, an edit history or a space's log,
the plugin drops it from its records and gives the rest again with `message.keep` and `"replace": true`. A deleted
message no longer kept goes as Webox deletes any message (its "… deleted …" row comes back); an edit history no longer
given disappears.

The [Nachrichtenprotokoll](https://github.com/PianoNic/WeboxPlugins/tree/main/plugins/message-logger) plugin does all of
this: menu entries from `message.menu`, clearing a space's log from `space.menu`, and its edit history dialog is
`ui.dialog` opened on `message.edit_tag_clicked`.

</details>

<details>
<summary><b>Camera pictures</b> (frame filters, video source, media)</summary>

Pictures are too big for JSON (720p at 30 fps is 110 MB/s of RGBA), so they never travel as JSON. The plugin passes
addresses as numbers. All in `src/media/camera/hook.rs`.

- **`camera.filter`** — `{"fn": <address>, "ctx": <address>}`; `{"fn": 0, "ctx"?}` removes it. Returns `{}` or
  `{"error"}`. Registers the plugin's frame filter, an `extern "C" fn(ctx, *mut VideoFrame) -> i32` (plugin-api
  `FrameFn`). One per plugin; a second call replaces the first. Removing it waits until a running call has returned.
  Use `Host::camera_filter(closure)`, which does all of this.
- **`camera.source`** — `{"path": "..."}`, `""` = the camera. Returns `{}` or `{"error"}` (no such file). A video file
  (looping, paced at its own frame times) or a picture replaces the camera, at the camera's maximum resolution up to
  1280 x 720. The camera stays closed. Decoded with the platform's framework (`src/media/video/`, no codec of our own); a
  file it cannot decode shows the camera's error panel. Only the plugin that set the file can clear it; the last call
  wins.
- **`media.open`** — `{"path", "width", "height"}`. Returns `{"id", "still"}` or `{"error"}`: a video (looping) or a
  picture as RGBA pictures of exactly that size (scaled to fill, overhang cut off evenly). A video decodes on a host
  thread, a picture or two ahead. At most 4 per plugin.
- **`media.read`** — `{"id", "data": <address>, "width", "height", "stride"}`. Returns `{"pts"}` or `{"error"}`: copies
  the next picture (the current one again while the next is not decoded yet) into the plugin's buffer of
  `stride * height` bytes. The size must be the one given to `media.open`.
- **`media.close`** — `{"id"}`, or `{}` for all of the plugin's. Returns `{}`.

**The frame filter.** `hook::apply` is the one place every camera picture passes: the capture worker calls it right
after the device's picture is decoded and before anything uses it. That covers the Settings > Video preview and the
call's camera (`src/media/camera/send.rs`), so the far end sees the filtered picture too. Without a filter `apply` costs
one atomic load and the picture stays in the device's format. With one, the picture is converted to full-size RGBA
(`VideoFrame`: `width`, `height`, `stride`, `data`, `seq`, `time_us`) and handed to the filter's own thread, which edits
it in place.

**Time budget.** The camera thread waits at most 20 ms per frame (`hook::BUDGET`, of the 33 ms a 30 fps frame has) for
all filters together. A filter that misses it is skipped for that frame: Webox shows that filter's previous picture
again (a replaced background never flashes the real room), or black before it has one. While its thread is busy with an
earlier frame, the next frames skip it at once; its late result becomes the picture shown again. A slow plugin lowers
its own frame rate, never the camera's.

**Why a method, not a table entry.** The filter is an address passed as a number in JSON. `HostApi` and `PluginVTable`
stay as they are, so the contract stays 1.6 and no plugin needs rebuilding. An older host answers null for
`camera.filter`, and `host.has("camera.filter")` tells the plugin. The only new boundary type is `#[repr(C)] VideoFrame`,
which starts with its `size` like `ThemeInfo` so it can grow. plugin-api 1.6.1 adds `VideoFrame`, `FrameFn`,
`Host::camera_filter` (a closure behind a panic-catching shim; dropping the returned `CameraFilter` removes it and frees
the closure) and the `file` settings field. Picture pointers (`media.read`'s `data`) work the same way: the plugin owns
the buffer, the host only writes into it during the call.

**Lifetime.** Before a plugin's `stop` (switched off, updated, uninstalled, Webox closing) Webox removes its filter
(waiting for a running call), its camera source and its open media. A filter never runs while or after its plugin
stops, and the library is never unloaded under it.

Everything stays on the machine: pictures go from the camera through the filters to the preview and the call, nowhere
else. The [Video](https://github.com/PianoNic/WeboxPlugins/tree/main/plugins/video) plugin uses all of them (video or
picture as the camera, background blur / picture / video with person segmentation, mirror, brightness / contrast, soft
focus, a name overlay, a low-light boost).

</details>

<details>
<summary><b>Plugin settings</b> (contract 1.2)</summary>

A plugin declares its settings as a schema. Webox draws the form on the plugin's page (**Settings > Plugins > a
plugin > Settings**), validates and saves the values, and passes them to the plugin. No UI code crosses the
boundary, only JSON. Built-in plugins (GIF-Extras) use the same format, so their pages look the same.

```rust
use collabhost_plugin_api::{Schema, Values};

fn settings(&self) -> Option<Schema> {
    Some(Schema::new()
        .section("Replacements", "What is replaced when you send a message.")
        .toggle("smiley", "Replace \":)\"", "", true)
        .text("shrug_text", "Text for /shrug", "", "¯\\_(ツ)_/¯")
        .number("delay", "Delay (s)", "", 2.0, 0.0, 10.0, 0.5)   // default, min, max, step
        .choice("mode", "Mode", "", "a", &[("a", "Simple"), ("b", "Exact")])
        .multiline("notes", "Notes", "", "")
        .password("token", "API key", "Stored in the keychain.")
        .file("bg", "Background image", "", "Images", &["png", "jpg"])
        .button("reset", "Reset counter", ""))
}
fn settings_changed(&mut self, v: &Values) { self.smiley = v.bool("smiley").unwrap_or(true); }
fn settings_action(&mut self, id: &str) -> Option<String> { (id == "reset").then(|| "Counter reset".into()) }
```

`host.settings()` returns the same values at any time.

**ABI** (appended in 1.2, so older tables stay valid; read only from plugins that report 1.2 or newer):
- `PluginVTable.settings_schema(inst) -> *mut c_char` — schema JSON (freed with the plugin's `free_str`); null = no
  settings.
- `PluginVTable.settings_changed(inst, json)` — all current values as a flat JSON object, after every change and once
  before every `start`.
- `PluginVTable.settings_action(inst, id) -> *mut c_char` — a button was pressed; an optional message to show, or null.
- `HostApi.settings_get(ctx) -> *mut c_char` — the current values (freed with the host's `free_str`).

Tables of older plugins end before these entries. A plugin without a schema has no settings.

**Schema JSON** (`version` 1):

```json
{ "version": 1, "sections": [
  { "title": "Ersetzungen", "description": "...", "fields": [
    { "type": "bool", "id": "smiley", "label": "...", "description": "...", "default": true },
    { "type": "string", "id": "shrug_text", "label": "...", "default": "..." },
    { "type": "multiline", "id": "notes", "label": "...", "default": "" },
    { "type": "password", "id": "token", "label": "..." },
    { "type": "number", "id": "delay", "label": "...", "default": 2, "min": 0, "max": 10, "step": 0.5 },
    { "type": "choice", "id": "mode", "label": "...", "default": "a", "options": [ { "value": "a", "label": "Einfach" } ] },
    { "type": "file", "id": "bg", "label": "...", "default": "", "filter": "Bilder", "extensions": ["png", "jpg"] },
    { "type": "button", "id": "reset", "label": "..." }
  ] } ] }
```

A top-level `"fields": [...]` without sections works too.

Rules:
- `id`: letters, digits, `_`, `.` and `-`, at most 64 characters, unique. `label` is required. At most 64 fields.
- A field with an unknown type or bad values is left out; the rest still shows.
- Number defaults are clamped into `min..max`. A choice default that is not an option becomes the first option.
- Validation before saving:
  - bool: a bool.
  - string: no line breaks, at most 1000 characters.
  - multiline: at most 20,000 characters. password: at most 4096.
  - number: within `min..max` and on the `step` grid.
  - choice: one of the options.
  - file: a path without line breaks, at most 4096 characters (`""` = none).
  - A refused value is not saved; the reason appears under the field.
- `file` (plugin-api 1.6.1): a path field with "Browse…", which opens the system's open-file dialog (on its own
  thread) filtered to `extensions` (letters and digits, no dot) under the name `filter`, plus "All files".
  "Remove" clears it. The path can also be typed. Older hosts leave the field out, like any unknown type.
- The plugin always receives every field (buttons excluded). A stored value that no longer validates (e.g. after a
  schema change) is replaced by the default. An unset password is `""`.

**Storage.** `<config>/plugin-settings/<plugin key>.json` (`{"values": {...}}`). Passwords go to the OS keyring: the
Windows Credential Manager (generic credential `Webox/plugin/<key>/<id>`) or, on Linux, the Secret Service through
`secret-tool`. The file records only that a keyring entry exists. Without a keyring the value is stored in the file under
`fileSecrets`, and the page says it is not encrypted. `--sample` runs keep passwords in memory only.

**Search.** The settings search (top of the Settings navigation) also finds plugin settings by label, description,
section and plugin name. A hit opens that plugin's page.

</details>

<details>
<summary><b>Design plugins</b> (palettes, accent themes, decorations)</summary>

A design plugin either replaces the base theme's main colours (`palette()`, contract 1.0: backgrounds, text, accent,
links) or, since 1.3, only its accents (`accents(&ThemeInfo)`). With accents, backgrounds and body text stay the base
theme's, so an accent theme works on all ten themes, dark and light. Example: `plugins/pride-theme`. The last enabled
design plugin wins, unless the person orders them under Settings > Themes > **Theme patches**: there each design
plugin is a patch in a user-ordered list, applied in that order (see [Themes](#themes)).

**Accents (1.3).** Webox calls `accents` with the active base theme (`ThemeInfo`: `light`, `background` = the content
cards, `surface` = the window, `text` = primary text, as 0xRRGGBBAA) and uses what comes back. A field left at 0 keeps
Webox's colour. The plugin picks readable values itself: `collabhost_plugin_api::color` has WCAG helpers (`contrast`,
`readable(c, bg, min)`, `fill_for_text(c, min)`, `text_on(fill)`, `mix`). Aim for 4.5:1 for text and text on fills, 3:1
for dots, rings and control fills.

`Accents` fields:
- `accent` — toggles, the composer's focus line when there is no gradient, small accents.
- `link` — links (`Th::link`).
- `focus` — keyboard focus ring, the outline of a focused text field.
- `selection` — text selection (drawn at 40 %).
- `unread` — unread dots in the lists.
- `badge` (`badge_text`) — the badge dot on the rail.
- `rail_selected` — the circle behind the selected rail item (its icon is drawn in the primary text colour).
- `button` / `button_text` — primary (filled) buttons; hover and pressed shades are derived.
- `control` / `control_icon` — checked checkboxes and radio buttons, the filled part of sliders / the tick and dot.
- `mention` — mentions of you (and the message list's accent text such as "Zur Originalnachricht springen").
- `scrollbar_hover` — the message list's scrollbar thumb under the pointer.
- `gradient` (`gradient_len` stops, at most 12) — the composer's focus line as a horizontal gradient.

ABI: `PluginVTable.accents(inst, *const ThemeInfo, *mut Accents) -> i32` (1 = it is an accent theme), appended in 1.3
and read only from plugins that report 1.3. Both structs start with `size` (the writer's `size_of`), so later versions
can append fields. Accent overrides apply only through `Th::tk()`, never to theme fields that share a token: the red
hang-up buttons stay red.

**Decorations (1.4).** `decor(&ThemeInfo) -> Option<Decor>` declares more than colours. Webox draws everything; no UI
code crosses the boundary. `ThemeInfo` gained `text_secondary`, so the plugin can check both text colours.

- **Washes** (`Wash`: up to 12 `stops`, `angle` in degrees (0 = left to right, 90 = top to bottom), `opacity` over the
  base colour, optional gradient `border` in pt) for the `window` (behind rail and header), the `list_card` and the
  `content_card`. The plugin picks the opacity. Keep text readable: the Pride Theme lowers each wash until primary and
  secondary text keep 4.5:1 over every stop. Message text sits on the content card, so keep that wash faint.
- **Decorations**: bits in `flags` (`collabhost_plugin_api::deco`), drawn in the `stripes` colours:
  - `RAIL_STRIPE` — a vertical band of the stripes along the rail's left edge.
  - `HEADER_STRIPE` — a 2 pt gradient under the header.
  - `AVATAR_RING_SELF` / `AVATAR_RING_ALL` — a ring in the stripe colours around your own avatar / everybody's.
  - `PRESENCE_RING` — a ring around presence dots.
  - `SELECTED_ROW` — a gradient outline on the selected list row.
  - `TAB_PILLS` — a gradient outline on the selected text tab ("All", "Messages", ...).
  - `NAV_UNDERLINE` — a gradient underline on the selected settings navigation item.
  - `TOGGLE_TRACK` — switched-on toggles with a gradient track.
  - `BADGE_CYCLE` — unread dots (and the rail badge) cycling through the stripes from row to row.
  - `SCROLLBAR` — scrollbar thumbs in a vertical gradient.
  - `PROGRESS` — progress bars in a horizontal gradient.
  - `SEND_BUTTON` — the send button with a gradient outline and a soft gradient fill under its glyph.
  - `NAME_FLAG` — a small flag (the stripes, stacked) after your name in the profile menu.
  - `SEND_BURST` — effect: confetti and hearts from the send button for 0.9 s when you send.
  - `REACTION_RIPPLE` — effect: a gradient ring spreading from a reaction you add (0.6 s).
  - `JUNE_SPARKLE` — effect: "Happy Pride!" with twinkles for 2.6 s, once a year on the first start in June
    (`pride_sparkle_year` in the settings).

Effects are painted on a layer that takes no input. The window repaints only while one runs (`request_repaint_after`,
16 ms); otherwise nothing animates. None starts while Windows asks for fewer animations ("Animationen in Windows
anzeigen" off; `WEBOX_REDUCE_MOTION` elsewhere). The `decor` entry is read only from plugins that report 1.4. Older
design plugins keep working with their palette or accents. Screenshots: `WEBOX_SHOT_PRIDE_SPARKLE=1` forces the sparkle.

</details>

<details>
<summary><b>Repository index</b> (the format)</summary>

A repository is a static file, usually `index.min.json` on the `repo` branch of a plugins monorepo (the same model as
Aniyomi extension repositories). Two shapes are accepted.

A plain array (the shape SchulyPlugins uses):

```json
[
  {
    "name": "Slash Commands",
    "pkg": "dev.webox.plugins.slash-commands",
    "version": "1.4.0",
    "contract": "1.4",
    "description": "Adds /shrug, /tableflip and /count, and turns :) into a smiley.",
    "authors": ["PianoNic"],
    "icon": "icons/dev.webox.plugins.slash-commands.png",
    "homepage": "https://github.com/PianoNic/WeboxPlugins/tree/main/plugins/slash-commands",
    "minWebox": "46.10.0",
    "files": {
      "windows-x86_64": { "file": "files/dev.webox.plugins.slash-commands/1.4.0/windows-x86_64/collabhost_slash_commands.dll", "sha256": "<64 hex>", "size": 181248 },
      "linux-x86_64":   { "file": "files/dev.webox.plugins.slash-commands/1.4.0/linux-x86_64/libcollabhost_slash_commands.so", "sha256": "<64 hex>", "size": 412312 }
    }
  }
]
```

Or an object that also names the repository:

```json
{ "formatVersion": 1, "name": "Webox Plugins", "description": "Official Webox plugins", "homepage": "https://github.com/PianoNic/WeboxPlugins",
  "plugins": [ { "...": "entries as above" } ] }
```

Fields (required ones marked):
- `kind` — `"plugin"` (the default) or `"theme"`. A theme needs no `contract` and has exactly one file, under the key
  `"any"`: the zip of its package (see [Themes](#themes)). Older Webox versions skip theme entries. An unknown kind
  is skipped.
- `pkg` (**required**) — reverse-DNS id (`[a-z0-9_-]` labels, at least two, none empty). The install folder name and the
  key of the on/off state.
- `version` (**required**) — semver. An update is offered when a repository has a newer compatible version.
- `contract` (**required**) — plugin-api contract `major.minor` the binaries were built for.
- `files` (**required**) — platform key -> `{ file, sha256, size }`. Keys: `windows-x86_64`, `linux-x86_64`,
  `linux-aarch64`, `macos-aarch64`, `macos-x86_64` (`<os>-<arch>` from Rust's `std::env::consts`).
  - `file` (**required**) — path relative to the index URL (`/`-separated names of letters, digits, `.`, `_`, `-`, none
    starting with `.`, so no `..`), or an absolute `https://` URL. The last segment is the installed file name: keep
    the library's own name (`collabhost_<name>.dll`, `libcollabhost_<name>.so`) and put the version in the folders.
  - `sha256` (**required**) — lowercase hex SHA-256 of the binary; pinned at install time.
  - `size` — bytes. When present, the download must match exactly.
- `name` — display name (defaults to `pkg`).
- `description`, `homepage`, `icon` — shown on the page. `icon` is a URL or a path relative to the index.
- `authors` — array of names (a single string works too).
- `minWebox` — lowest Webox version (semver) that may install it.

Entries that do not validate (bad id, version, contract, hash or file name, or no files) are skipped, and the page shows
how many. The rest still loads. Duplicate `pkg` entries keep the first one.

</details>

<details>
<summary><b>What the app does</b> (fetch, install, update, uninstall)</summary>

- **Repositories** (**Settings > Plugins > Available**): the official repository
  (`https://raw.githubusercontent.com/PianoNic/WeboxPlugins/repo/index.min.json`; override with `official` in
  `plugin-repos.json` or the `WEBOX_PLUGIN_REPO` environment variable), plus the ones the user adds or removes. Stored in
  `plugin-repos.json` in the config folder.
- **Fetching**: when the page opens and on "Refresh", on worker threads. Responses are cached in `plugin-repos/`
  with `ETag` / `Last-Modified` and revalidated with `If-None-Match` / `If-Modified-Since`. The cached list shows at once
  and stays when a fetch fails. "Automatically check for updates" (on by default) checks once a day, only while
  repository plugins are installed. It reports updates, and installs them only for the packages listed in `autoInstall`
  (the per-plugin "Update automatically" switch) when no warning is due. No other background polling.
- **Install**: the platform's file is downloaded off the UI thread with a progress bar.
  - HTTPS only, capped at the index's `size` or 64 MB, 10 s to connect and 5 min overall.
  - Redirects are followed by hand, only to the same host or to GitHub's raw / release CDN (`raw.githubusercontent.com`,
    `github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`,
    `github-releases.githubusercontent.com`, `codeload.github.com`).
  - Hashed while it streams into `<pkg>/.staging-*`. On a hash or size mismatch it is deleted and nothing loads.
  - On the UI thread: hashed again, renamed to `<pkg>/<version>/`, recorded in `installed.json` (temp file, then rename),
    and loaded at once without a restart.
- **Update**: the old version is stopped and unloaded, the new one moved into place and loaded. If it does not load, it is
  removed and the old one comes back. The old folder is deleted only after success.
- **Uninstall**: stops and unloads the plugin, then deletes `<pkg>/` and its `installed.json` entry.
- **Every start**: leftover `.staging-*` / `.old-*` folders are removed. Each installed plugin is hashed against the
  pinned `sha256` before it loads; a file changed on disk is refused ("The file was changed after installation").
- **Warnings**: before the first install at all, and before every install from a non-official repository, a dialog says
  that plugins are native code with full access to the account and the signed-in session, and to install only from
  trusted sources. Adding a non-official repository shows the same warning. `installed.json` records which repository
  each plugin came from.

</details>

<details>
<summary><b>Tests</b></summary>

Run `cargo build` (it builds the example plugins), then `cargo test`.

- `src/extras/themes/tests.rs` — theme packages: the zip reader (unsafe names refused), the manifest checks with file and
  JSON path for every finding, modes, fonts and images, the last good version kept on an error, hot reload of a folder,
  installing (a wrong id or a broken package refused, a changed zip not loaded) and `--lint-ui` exit codes.
  `plugin_repo/tests.rs` `theme_install_update_uninstall` installs, updates and uninstalls a theme from a repository.
- `src/extras/plugin_repo/tests.rs` — index parsing (array and object form, invalid entries), contract and platform
  checks, transport rules, persistence of the repository list, the ETag cache, refusal of a SHA-256 or size mismatch and
  of foreign redirects, and a full install, update, tamper check and uninstall of the example plugin. These run against
  an in-process HTTP server on 127.0.0.1, which a test-only policy allows. The app itself never allows plain HTTP.
- `src/extras/plugin_settings/tests.rs` — schema parsing (what plugin-api writes, broken and odd schemas), validation,
  defaults, persistence with keyring and file fallback, a native plugin notified on every change and before start,
  buttons, the search, the built-in GIF-Extras schema, and the `file` field. `os_keyring_roundtrip` (`--ignored`) checks
  the real OS keyring.
- `src/extras/plugins` —
  - table gating (a 1.4 plugin loads and gets no events), events reaching subscribers only, `call` (unknown methods
    answer null, `host.capabilities` lists the registry), panics in events and host methods;
  - `message.received` firing once per message id and only to subscribers, `space.send` / `space.history`;
  - `chats.rs`: external chats reaching only their own plugin, limits and cleaning, everything gone when switched off
    (`src/cloud/external.rs`: no request about one enters the cloud thread);
  - the read-only copy (made only while a plugin listens, dropped after it), `spaces.list`, `messages.search`,
    `people.search`;
  - `ui.confirm` (answered, refused, timed out, refused on the UI thread, answered "no" when the plugin is switched off so
    `stop` does not hang), `settings.set` / `clipboard.write`;
  - `message.deleted` / `message.edited` firing once, a kept deleted message staying (with its style, also when it
    vanished without a tombstone), edit history attaching, `message.keep` restoring and replacing, everything kept going
    when the plugin is switched off, lists staying as received without such a plugin;
  - `logger_tests.rs`: `space.menu` / `space.menu_action` reaching only the offering plugin and nothing without one,
    `message.edit_tag_clicked` opening a `ui.dialog` that closes with its plugin, the version 2 payloads, spans,
    `current`, `"inline": false`, `"plain"` / `"collapsed"` / `"attachments": false`;
  - `kept.rs`, `dialog.rs` and `ui/messages`: parsing, diff colours, folded runs, menus without dangling separators;
  - `video.rs`: a link taken and answered once, late and foreign answers refused, addresses checked and lists capped;
    `tasks.rs`: progress cards bounded and gone with their plugin, the save dialog answered, and never blocking `stop`;
  - `reactions.show_avatars` (off without a plugin, follows the plugin's switch, `max` / `size` clamped or refused);
  - `camera_filter_and_source_follow_the_plugin`: a plugin registering both through `Host::camera_filter` /
    `camera.source` and losing them when switched off.
- `src/ui/messages/who_reacted.rs` — which reactors a chip shows, "+K", hiding your own reaction, the width.
- `src/media/camera/hook.rs` — frame filters (called once per frame with the picture edited in place, a filter over the
  budget skipped at once with its last picture shown instead of the raw one, removal waiting for a running call, owner
  and ctx), the RGBA conversions, scaling, a picture as camera source and `media.read` clip.
- `src/media/video/tests.rs` (`file_source_loops`) — a video as camera source starting over at the end, paced at its own
  rate.

</details>

<details>
<summary><b>Actions and state keys</b> (unstable until theme packages ship)</summary>

Every change the UI makes to app state goes through one action bus (`App::dispatch`, `src/app/bus.rs`), whatever started
it: a shortcut, a built-in button, and later a plugin (`ui.dispatch`) or a theme's widget. The same guards apply to every
caller, and a refusal shows the same toast as the built-in path. The ids below are published early so plugin authors can
plan with them (docs/theming-engine.md, decision 7); they may still change until theming-engine phase 7.

| Action | Arguments | Guards |
| --- | --- | --- |
| `nav.page` | `page`: `messaging` / `meetings` / `calls` / `whiteboards` / `contacts` / `teams` / `voicemail` / `settings` | |
| `nav.back`, `nav.forward` | | |
| `nav.prev_space`, `nav.next_space` | | |
| `search.open`, `settings.open`, `shortcuts.toggle`, `contacts.open` | | |
| `space.new` | | opens "Create a space" |
| `message.new` | | opens the "new message" pane |
| `space.open` | `space` | the space is known |
| `space.favorite` | `space`, `on` | the space is known |
| `space.favorite_toggle`, `space.add_people`, `space.leave`, `space.reload`, `space.copy_info` | | act on the selected space |
| `list.tab` | `tab`: `all` / `direct` / `spaces` / `public` | |
| `ui.rail_wide` | | toggles the labelled rail |
| `panel.toggle` | `panel`: `list` / `profile` (the profile panel beside a 1:1 conversation, `conversation` variant `profile_panel: side`) / `members` (the member list beside a group space, `member_list: side`) | |
| `call.start` | `email`, `name`?, `video`? | no call in progress; `locus::call_allowed`; connected |
| `call.hang_up`, `call.mute`, `call.video` | | a call is in progress; does what the call window's button does |
| `voice.mute`, `voice.deafen` | | always: mutes / unmutes the microphone, or deafens (speaker silent, microphone muted) / undeafens (the microphone as before); unmuting while deafened undeafens. Kept across calls and restarts, applied to a running call at once (`write.calls`) |
| `call.share` | | a call is in progress; the share picker, or our share stops (the call window's share button) |
| `call.popout` | | a call is in progress; a call shown inside its conversation moves to the call window (closing that window brings it back) |
| `call.join` | `space` | the space is known; no call in progress |
| `settings.open` | `page`? (`audio`, `video`, `appearance`, ... — the Settings pages) | |
| `menu.status`, `menu.space` | `menu.space`: `space` | opens the built-in menu at the widget |
| `menu.audio` | `side`: `input` or `output` | opens the microphone or speaker menu above the widget: the device (a submenu of radio rows), the microphone's Smart Audio mode or the output volume, and "Voice settings"; a change is saved and reaches a running call at once |
| `menu.space_settings` | `space` | the space is known; opens the space settings menu at the widget |
| `conv.tab` | `tab`: `messages` / `people` (a 1:1 conversation's profile) / `content` / `meetings` / `apps` | a space is open; the shown tab again shows the messages |
| `space.pins`, `space.find` | `space` | the space is known; opens or closes its pinned messages (at the widget) or its find bar |
| `call.start_in` | `space`, `video`? | the space is known; a 1:1 call with the partner (then as `call.start`), or the group space's meeting (as `call.join`) |
| `composer.tool` | `tool`: `attach` / `screenshot` / `emoji` / `gif` / `mention` / `markdown` / `later` / `more` | a space is open; pickers and menus open at the widget |
| `profile.open`, `space.open_direct` | `person` (the data model's person id) | the person is known; `space.open_direct` opens the 1:1 conversation, else the profile card |
| `app.zoom_in`, `app.zoom_out` | | |

Built-in only (not dispatchable from outside): `app.quit`, `list.filter` and `composer.command` (formatting keys).

State keys (read-only):

| Key | Value |
| --- | --- |
| `nav.page` | the page id (as in `nav.page`) |
| `space.selected` | the selected space's id, or none |
| `space.selected.direct`, `space.selected.closed` | bool |
| `call.active` | bool |
| `call.muted` | bool: my microphone is muted (with or without a call; `voice.mute`) |
| `voice.deafened` | bool: deafened: the speaker output silent and the microphone muted (`voice.deafen`) |
| `call.state` | `incoming`, `connecting`, `ringing`, `connected`, `reconnecting` or `ended` (still on screen); none without a call |
| `call.space` | the id of the call's conversation (the 1:1 space with the other side, or the space whose meeting it is), or none |
| `call.name` | the call's name (the other side, or the space) |
| `call.camera`, `call.sharing` | bool: my camera is on; my screen share runs or is starting |
| `nav.can_back`, `nav.can_forward` | bool: `nav.back` / `nav.forward` has somewhere to go |
| `ui.rail_wide`, `ui.list_hidden` | bool |
| `ui.profile_panel` | bool: the profile panel beside a 1:1 conversation is open (shown where the layout has one) |
| `ui.member_list` | bool: the member list beside a group space is open (shown where the layout has one) |
| `unread.count` | number of unread spaces |
| `window.width_class` | `narrow` (< 720 pt), `medium` (< 1100 pt), `wide`; layout conditions only |

A layout places a plugin's view as a leaf `{"view": "<plugin key>/<view id>"}` (see "Views").

</details>

<details>
<summary><b>UI components</b> (layout contracts: one section per contract)</summary>

A layout (`webox-ui-layout/1`, docs/theming-engine.md) places components; each keeps all of its behaviour in Webox. A
component's contract says what a layout or theme may rely on: its need, its smallest size, the state keys it reads, the
actions it dispatches, its slots, variants (the first option is the default) and stylable parts. Additions keep the
version; a change of meaning gets a new id. The authoritative table is `SPECS` in `src/ui/layout/mod.rs`; one section per
contract follows.

**Needs.** *Required*: every layout places it. *Required, or reachable*: placed, or reachable through a route the layout
declares (a toggle, a switch case or a menu entry). *Part of `conversation`*: drawn inside the conversation; a layout that
places a part on its own is refused until the composite's next contract version.

**Slots** take the layout's own views: `{"slot": "space_list", "slots": {"footer": "self_panel", "row": "dm_row"}}`. The
component keeps the behaviour (selection, menus, scrolling); the view draws.

#### `header@1` (required, at least 560 × 32 pt)

The window's top bar: back and forward, the search pill, "Start a conversation", "Connect to a device", the profile
picture with the status menu, and the window controls. If a layout leaves it out, the window still gets a caption strip
with the controls.

- Reads `call.active`, `unread.count`. Emits `nav.back`, `nav.forward`, `search.open`, `space.new`.
- Slots: `actions` (the top bar's buttons; Settings > Customize the interface, "Top bar"), `lead` (with `bar: title`, a view
  at the title bar's left edge, as wide as it wants, e.g. back and forward buttons reading `nav.can_back` and
  `nav.can_forward`).
- Variants: `bar`: `full`, `title` (a slim title bar: the open conversation's name and the window controls; the status menu
  opens where `menu.status` was clicked). `profile`: `menu` (the status menu as a menu list), `card` (a profile card: a
  banner (the cover, else `profile.banner.background`), the large picture with its presence dot, a status bubble that opens
  the status editor, name, e-mail and status, then the menu's entries in rounded cards; colours `popout.*`, `profile_card.banner`).
  `search`: `pill` (`search.open` puts the cursor in the header's search field with its result menu), `switcher` (Discord's
  Quick Switcher: `search.open`, Ctrl+K and Ctrl+F without an open conversation show a 570 pt modal over the dimmed window,
  colours `dialog.*`, with a large field "Where would you like to go?", the results and a hint line; without text the recent
  conversations, with text the matching conversations, then the matching people and a typed e-mail address; Up / Down
  choose, Enter or a click opens the conversation or the person's 1:1 (started when there is none), Esc or a click outside
  closes it. No search field is drawn in the header).
  Parts: `search`, `avatar`, `device_button`, `nav`, `profile_card`.

#### `rail@1` (required, or reachable; at least 48 × 300 pt)

Navigation between the pages (Messaging, Meetings, Calling, ...), or a server bar of teams and favourite spaces.

- Reads `nav.page`, `ui.rail_wide`, `unread.count`. Emits `nav.page`, `ui.rail_wide`, `settings.open`.
- Slots: `items` (the tabs, in the person's order), `more_menu` (the "…" menu).
- Variants: `orientation`: `vertical`. `labels`: `when_wide` (labels in the wide rail, Alt+Shift+Q), `never`, `always`.
  `source`: `pages`, `teams_and_spaces` (the server bar: home, teams as coloured icons that filter the list, favourite
  spaces outside teams, "+", the other pages at the bottom).
- Parts: `item`, `item.badge`. Settings stays reachable: the rail's gear and its "…" menu are never both hidden.

#### `space_list@1` (required, or reachable; at least 220 × 200 pt)

The list of spaces with its tabs (All, Direct, Spaces, Public), filters, sections (favourites, other) and rows. Selection,
unread state, drag to reorder favourites, the row menu and scrolling stay in Webox.

- Reads `space.selected`, `unread.count`. Emits `space.open`, `space.favorite`, `space.new`, `list.tab`.
- Slots: `top` (above the rows: Recommended messages, or a view as high as it wants; it gets `list.team`, the name of the
  team the list shows, "" for the conversations, and `list.page`), `row.trailing`, `footer` (a view under the rows, e.g. a
  self panel), `row` (a view that draws each row; it gets the row as `row`: `row.id`, `row.title`, `row.sub`,
  `row.sub_color`, `row.selected`, `row.unread`, `row.hovered`, `row.pressed`, `row.draft`, `row.menu`, `row.direct` (a 1:1
  conversation), `row.channel` (a group space listed under its team), `row.pinned` (a favourite in the list of conversations, no team shown), and `{"avatar": "{row}"}` draws its picture),
  `footer_top` (a view above the `footer`, as high as it wants and nothing while its root's `when` hides it, e.g. a voice
  panel reading `call.active`, `call.state`, `call.name` and `call.space`).
- Variants: `row`: `two_line`, `one_line` (the compact view). `style`: `card` (a rounded card, inset rows), `flat` (a list
  with a 1 pt border and a rounded top-left corner, full-width 42 pt rows, a thin scroll bar that shows on hover, no gap
  to the conversation). `header`: `title`, `none` (no title row, filter, tabs or recommended messages). `sections`:
  `favorites`, `flat`. `home`: `all`, `no_teams` (Discord's DMs: a team's spaces only under the team in the server bar, the list of conversations has the rest with favourites pinned on top). `self_panel`: `inside` (the
  `footer` view inside the list), `span` (the `footer` view as a floating rounded card across the rail and the list, the
  rail's icons ending above it; its background is your cover picture, else a colour from your picture, under a dark veil,
  else `night.panel.background`, with a `night.panel.border` line).
- Parts: `row`, `row.avatar`, `row.unread`. Values: `space_list.width`, `space_list.width.min`, `space_list.width.max`,
  `space_list.corner`, `space_list.footer.height`, `space_list.footer.inset`.

#### `conversation@1` (required, at least 420 × 300 pt)

The selected space: header, tabs, messages and composer, as one composite. It keeps the couplings between its parts (the
composer's height pushing the list, reply and edit banners, the jump button above the composer).

- Reads `space.selected`, `space.selected.direct`, `space.selected.closed`, `call.active`, `call.space`. Emits
  `space.favorite`, `call.start`, `call.hang_up`, `call.popout`.
- Slots: `header` (a view that draws the header, as high as its root; it gets the open space as `chat`: `chat.id`,
  `chat.title`, `chat.direct`, `chat.sub` and `chat.sub_color` (a 1:1 partner's presence line, else the team's name),
  `chat.favorite`, `chat.closed`, `chat.meeting`, `chat.in_call`, `chat.tab`, `chat.members` and `chat.can_call`, false where
  Webex allows no call or meeting: hide the call buttons then), `composer_tools` (a view
  at the boxed composer's right, as wide as it wants; it gets `composer.gif_open`, `composer.emoji_open` and
  `composer.has_text`).
- Variants: `header`: `banner` (the cover banner), `bar` (48 pt, no cover, the tabs in a row below), `pills` (a 49 pt bar
  with the space tabs as pills in it). `messages`: `flat`, `cozy` (7 minute groups, 40 pt avatars, the time in the gutter
  on hover). `composer`: `bar` (the toolbar under the text), `box` (a rounded box 8 pt from the sides, its buttons inline).
  `receipts`: `row`, `none` (no "Seen by" row). `send`: `buttons`, `enter` (no Send / Send later buttons in the box).
  `replies`: `quote`, `line` (with cozy rows, a reply's quote as one line above it). `reactions`: `chips` (round chips,
  emoji | count), `pills` (24 pt pills with radius 8, the emoji, the count and the reactor's picture when one person reacted,
  then a round "add reaction" button; colours `message_list.reaction.*`). `pickers`: `separate` (the emoji picker and the
  GIF picker each in their own popup), `tabs` (one popout that the GIF and emoji buttons open on their tab: GIFs and
  Emojis, the GIFs tab the standard picker's search and results in two columns; with the GIF Extras plugin on, that
  plugin's popup in the same look, with Stickers and its start page of tiles. The Emojis tab has a category rail,
  collapsible sections and the hovered emoji's shortcode; reacting to a message opens the popout with only that tab;
  colours `popout.*`). `call`: `window` (a running call shows in the call window), `inline` (the call shows inside its
  conversation: a stage between the header and the messages, arranged by `surfaces.call_inline`, with "pop out" (`call.popout`)
  and full-screen buttons and a drag handle at its bottom edge (double-click: the default height); the call window opens
  only when popped out, and closing it brings the call back; while another conversation is open the stage is not shown;
  the incoming-call toast stays as it is). `mentions`: `list` (the @mention popup with 70 pt rows, name over e-mail
  address, at the caret), `compact` (exactly over the message box, colours `mention_popup.*`: a small header per section,
  40 pt rows with a 24 pt avatar and its presence dot, the name at the left and the e-mail address muted at the right, the
  selected row a rounded fill; the all-mention comes after the people of the space, behind a thin line, and reads
  `@everyone` with "Notify everyone in this space"; typing `@every` or `@all` finds it, and it is sent as Webex's @all; the
  `:name` emoji autocomplete then takes the same surface, with the header "Emoji matching :name" and 36 pt rows with the
  emoji and its `:shortcode:`).
  `profile_panel`: `none`, `side` (in a 1:1 conversation that is not closed, a 340 pt card floating at the right (corner
  radius 8, a 1 pt border and a soft shadow, 8 pt from the window's edge, the header, the bottom and the messages), while
  `ui.profile_panel` is on; `panel.toggle` with `profile`
  opens and closes it, and it stays open across conversations and restarts. The messages and composer narrow beside it; a
  conversation narrower than 756 pt does not show it. From the top: a 120 pt banner (the person's cover, else a colour from
  their picture's average colour), round "More" (Show full profile, Copy email) and "Call" buttons on it, the 80 pt picture
  overlapping the banner with its presence dot, the name, e-mail and status line, a card with the directory details Webex
  gives (job title, department, member since; each left out when Webex has none) and a full-width "Show full profile"
  button that opens the contact card. Colours `profile_panel.*`). `member_list`: `none`, `side` (Discord's member list:
  in a group space, a flat 240 pt panel on the channel list's surface at the right, from under the header to the bottom,
  while `ui.member_list` is on; `panel.toggle` with `members` opens and closes it and it stays open across spaces and
  restarts. The messages narrow beside it; a conversation narrower than 640 pt does not show it. A top row with the search
  field (only above 20 members) and a small "Add people" button; then the members in groups with a "Name — count" header:
  Moderators (when the space has any), Online (available, busy, away, do not disturb, in a meeting or call), Offline
  (dimmed, no status dot), each sorted by name. A row is 42 pt: the 32 pt picture with its presence shape, the name, a
  muted line only for a status message, "In a meeting" or "In a call", and a small tag for bots and people of another
  organisation. A click opens the person's popout to the left of the panel, a right click their menu (profile, message,
  call, copy e-mail, the moderator actions). Only the rows in view are drawn. Without it the header's people button opens
  the People page. Colours `member_list.*`). `system`: `centred` (Webex's centred info rows: calls,
  joins and leaves, renames, ...), `line` (chat-app system rows: one line in the message column with a small icon centred in
  the avatar column, green phone for a call, grey tilted phone for a missed one, green arrow for a join or add, red arrow for
  a leave or removal, grey pencil for a rename, else a grey info icon, asked for by the names `handset-filled`,
  `arrow-right-bold`, `arrow-left-bold` (without a theme's own: Momentum's `arrow-tail-down-bold` turned), `edit-filled`, `delete-regular` (a grey trash can for a deleted message), `info-circle-regular` so a theme can draw its own; the sentence in
  the muted text colour with each person's own name in bold in the primary text colour (a click opens their profile), the
  time at the end in a smaller font ("today at 19:54"); the row has the hover fill; it starts like a group of messages, with the group gap above it and the next message starting a new group below it, while consecutive system rows stack without a gap). `toolbar`: `bar` (Webex's hover toolbar), `float` (Discord's: a bar
  16 pt from the message's right edge, half over its top edge, radius 8, a 1 pt border and a soft shadow; the three most
  recently used reactions (filled up with 👍 ❤️ 😂), a separator, then Add reaction, Edit on my own messages, Reply, Forward
  and More, 32 pt buttons with 20 pt icons named `reactions-regular`, `edit-regular`, `reply-regular`,
  `forward-message-regular`, `more-regular`; colours `message_list.toolbar.*`).
  `search`: `menu` (the header's search field with its result menu; the full search's results replace the space list),
  `side` (a 240 pt search box at the right end of the chat header, a little wider while it has the focus, "Search <chat
  name>", the magnifier at its right and a clear button once something is typed; Ctrl+F and "Search in space" put the cursor
  in it. While it has the focus a popover under it offers the filters Webex's search can apply (`from:` a person, `in:` a
  space, `has: file`, `before:` a date) and the recent searches; a chosen filter shows as a chip in the box. Enter opens
  a 420 pt results panel at the right of the conversation (in place of the profile panel; the messages narrow beside it):
  the number of results, then the results grouped by chat, each a card like a message row (picture, name, time, the text
  with the match marked, attachments as chips) with "Jump" on hover; a click opens the message in its chat, and "Load more"
  asks for the next results. Without an `in:` filter the open chat is searched. Esc or the clear button closes it; the
  space list is never replaced. Colours `search_box.*`, `search_panel.*`).
- Parts: `chat_header`, `space_tabs`, `message_list`, `composer` (the sections below), `profile_panel`, `member_list`, `search_panel`. Values:
  `conversation.width.min`, `icon_button.size`, `icon_button.icon`, `icon_button.gap`.

#### `chat_header@1` (part of `conversation`, at least 420 × 60 pt)

The space's title, favourite star, call and meeting buttons, screen share.

- Reads `space.selected`, `space.selected.direct`, `call.active`. Emits `space.favorite`, `call.start`.
- Slots: `actions`. Parts: `banner`, `title`, `call_button`, `share_button` (colours `chat_header.call_button.*`,
  `chat_header.share_button.*`).

#### `space_tabs@1` (part of `conversation`, at least 300 × 28 pt)

Messages, People, Content, Meetings, Apps.

- Reads `space.selected`. Slots: `tabs` (Settings > Customize the interface, "Space tabs"). Parts: `tab`.

#### `message_list@1` (part of `conversation`, at least 300 × 120 pt)

The messages: read state and receipts, the scroll anchor, "new messages" and jump buttons, the hover bar, the context
menu, threads, reactions, attachments.

- Reads `space.selected`. Emits `space.open`.
- Slots: `hover_bar` (the actions over a message; "Message actions"). Parts: `row`, `bubble`, `jump_button`, `reaction` (the `pills` reactions).

#### `composer@1` (part of `conversation`, at least 300 × 60 pt)

Text editing, formatting, mentions, emoji and GIF pickers, attachments, drafts per space, send and schedule.

- Reads `space.selected.closed`. Emits `composer.command`.
- Slots: `toolbar` (its buttons, in the person's order; "Message box toolbar"). Parts: `toolbar`, `send`, `popup`.

#### `settings_nav@1` (required, or reachable; at least 200 × 300 pt)

Settings' page list and its search. Emits `settings.open`. Parts: `row`, `header`, `search`.

- Variants: `style` = `tree` (the Webex list with icons and expanding parents) or `groups` (category headers in small
  capitals: User Settings, App Settings, Webox; rows 32 high; Sign Out and the version at the end). `icons` (for
  `groups`) = `none` (labels only) or `leading` (a 20 px monochrome icon in front of every row, sub-pages and Edit
  profile / Sign Out included, in the label's colour: muted, brighter when hovered or selected).

#### `settings_page@1` (required, at least 360 × 300 pt)

The open Settings page. A layout places it but cannot restructure the pages: the pages are the same code in every look.

- Emits `nav.back` (the close button and Esc with `frame: overlay`).
- Variants: `frame` = `page` (two cards beside the rail) or `overlay` (a layer over the whole window below the header,
  opening with a short fade and scale: the sidebar region on the left with the navigation right-aligned in it, the page
  column at most 740 wide, a round close button with "ESC" under it; the layout leaves the rail out of its settings case).
  `controls` = `webex` (check boxes, radio buttons, thin sliders, outlined buttons) or `pill` (switches, radio cards, filled
  sliders and buttons, section headers in small capitals with dividers).
- Parts: `title`, `section`, `toggle`, `radio`, `slider`, `button`, `close`. Colours `settings.*` (sidebar and content
  background, nav row selected / hovered, header text, divider, input, toggle on / off / knob, radio background / hovered /
  selected / ring, slider track / fill / grabber, secondary and primary button); each defaults to a role of the theme
  (`card`, `conv`, `selected`, `hover`, `text2`, `sep`, `search`, `green`, `accent`, `pill`), so a theme's palette carries
  over without setting them.

#### `page@1` (required, at least 420 × 300 pt)

Every other page (Meetings, Calling, Contacts, Teams, Whiteboards, Voicemail) drawn whole.

- Reads `nav.page`. Emits `space.open`, `call.start`. Parts: `list`, `detail`.

**Call surfaces.** Besides `surfaces.main`, a layout may give `surfaces.call_window` (the call window, below its title
bar), `surfaces.dock` (the calling dock's body) and `surfaces.call_inline` (the call inside its conversation, with
`conversation` variant `call: inline`). Each is a tree of the same nodes holding only the two call components; a layout
without them gets the built-in ones (`src/ui/layout/call.json`: the participants panel docked right while it is open, the
dock's call card, the inline stage with `arrangement: grid`). The state key `panel.roster.open` is true while the participants panel is open and fits.
The tiles themselves (video, names, mute and speaker states, the screen share) stay Webox's; a layout only arranges them.

```json
"surfaces": { "main": { ... },
  "call_window": { "switch": "panel.roster.open",
    "cases": { "true": { "dock": "left", "size": { "pref": 320 }, "child": { "slot": "call_roster" },
                         "rest": { "slot": "call_stage", "variants": { "controls": "top", "filmstrip": "bottom" } } } },
    "default": { "slot": "call_stage", "variants": { "controls": "top", "filmstrip": "bottom" } } } }
```

#### `call_stage@1` (required on a call surface, at least 240 × 200 pt)

The call itself: the other side's picture or avatar, your self view, the received screen share with its film strip, the
control bar, the statistics panel. In the dock it is the call card.

- Reads `call.active`, `call.muted`, `call.state`, `call.camera`, `call.sharing`. Emits `call.mute`, `call.video`,
  `call.share`, `call.hang_up`, `call.popout`. Inside the conversation it is a row of tiles (rounded, the picture or a large
  avatar, the name and a muted microphone at the bottom left, a green ring around the speaker) with round controls under
  them (camera, share, the microphone with a chevron to the audio devices, hang up); every control dispatches the action
  the call window's button stands for.
- Variants: `arrangement`: `speaker` (the other side fills the stage, your video as a movable picture-in-picture), `grid`
  (your video as a tile beside theirs). `filmstrip`: `right`, `left`, `bottom` (where the person goes while a screen is
  shared). `controls`: `bottom`, `top` (the control bar under the title bar). `stats`: `center`, `left`, `right` (the
  call statistics panel).
- Parts: `tile`, `control_bar`, `filmstrip`, `stats`.

#### `call_roster@1` (optional, at least 240 × 200 pt)

The participants panel (mute, hand, host, invite). It shows only while it is open; where it goes is the layout's.

- Reads `call.active`. Parts: `row`.

</details>
