# usbguard-gui

A KDE (Kirigami) GUI for USBGuard: review, allow and block USB devices and edit the rules policy.

Built with Rust, [CXX-Qt](https://github.com/KDAB/cxx-qt) and [Kirigami](https://develop.kde.org/frameworks/kirigami/).

## Run

```sh
sh scripts/dev/setup.sh            # once: builds the dev image and its toolbox
sh scripts/dev/box cargo run -p usbguard-gui
```

## Development

`sh scripts/dev/setup.sh` once, then run everything in the dev box: `sh scripts/dev/box <command>`. See `AGENTS.md` for the workflow and `docs/` for the decisions behind the project.
