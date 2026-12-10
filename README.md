# vile

vile is a desktop editor for Vial keyboard layouts (`.vil` files). Edit keys and
layers, review the changes, then save the file.

## Download

Download the macOS Apple silicon or Linux x86_64 app from the
[latest release](https://github.com/jemcorr/vile/releases/latest).

## Updates

vile can update itself. Automatic checks are off by default. To turn them on,
open the command menu (`⌘K` or `Ctrl+K`) and choose **Updates: turn on automatic
checks**. vile then checks about 10 seconds after launch and once a day,
downloads and verifies a signed update against the pinned release key, and offers
**Restart to update**. Choose **Updates: turn off automatic checks** to stop.
**Check for updates** always works.

Each check sends a request to github.com. The request carries your IP address
and the updater's User-Agent. It sends no layout data.

- **macOS:** keep `vile.app` in `/Applications` so updates can replace the
  bundle automatically.
- **Tauri builds (v0.8.0 and earlier):** install the first GPUI release once
  by hand.

## Run from source

Install the Rust toolchain in `rust-toolchain.toml` (rustup installs it
automatically). On Linux, also install the system development packages for GPUI
and HID (`build-essential`, `pkg-config`, `libssl-dev`, `libudev-dev`,
`libfontconfig-dev`, `libwayland-dev`, `libx11-xcb-dev`, `libxcb1-dev`,
`libxcb-randr0-dev`, `libxcb-xfixes0-dev`, `libxkbcommon-dev`,
`libxkbcommon-x11-dev`, `libvulkan1`).

From the repository root, start the desktop app or build a release binary:

```sh
cargo run -p vile-desktop
cargo build --release -p vile-desktop
```

On macOS, install the release app bundle into `/Applications/vile.app` with:

```sh
sh tools/install-local.sh
```

## Edit a layout

Open a `.vil` file with **Open file…** (`⌘O` on macOS, `Ctrl+O` elsewhere). Select
keys on the board and choose a keycode, or press Enter to type one. Use the
layer controls to copy, move, or swap existing layers. The command menu (`⌘K` or
`Ctrl+K`) lists the available actions.

Edits stay in the app until you save. Review the diff, then choose **Save** or
**Save as…**. You can also export the layer sheet to **PNG**, **SVG**, or
**PDF** from the command menu. If you name keys, vile stores them in a
neighboring file with `.vile.json` appended to the full layout filename. For example,
`my-keymap.vil.vile.json` belongs beside `my-keymap.vil`. Keep both files when
you move or share the layout.

You can edit offline without a connected keyboard. **Open from keyboard…** reads
a connected Vial keyboard into a new layout, and **Compare with keyboard…** shows
how the open layout differs from it. Both only read. **Write to keyboard…** lists
the planned changes and writes nothing until you approve them. vile then reads
each change back, reads the whole keyboard again, and keeps a journal of what the
keyboard held before. Writing macros or firmware keys asks you to hold the
keyboard's unlock keys. vile does not flash firmware. You can also load a saved
`.vil` in Vial with **File → Load saved layout**.

## Command line

The repository includes a CLI for layouts and connected keyboards:

```sh
cargo run -q -p vile-cli -- check path/to/layout.vil
cargo run -q -p vile-cli -- show path/to/layout.vil --layer 0
```

File-changing commands print a diff and leave the input unchanged unless you
pass `--write` or `--output PATH`.

The `device` commands work with a connected Vial keyboard. `list`, `read` and
`compare` send only read requests and print how many they sent. `write-key`,
`apply` and `restore` write; without `--approve` they print the plan and its
digest and send no write. Close Vial first.

```sh
cargo run -q -p vile-cli -- device list
cargo run -q -p vile-cli -- device read --output path/to/dir
cargo run -q -p vile-cli -- device compare path/to/layout.vil
```

`device read` reads the keyboard twice and writes `snapshot.json` and
`exchanges.txt`, every request and reply in hex. It writes `layout.vil` only when both reads match and every part decodes. With more
than one keyboard connected, choose one with `--path` as `device list` prints
it.

See [CHANGELOG.md](CHANGELOG.md) for release notes.

## License

vile is licensed under the GNU General Public License, version 3 or later
(GPL-3.0-or-later). See [LICENSE](LICENSE).
