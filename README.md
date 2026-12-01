# usbguard-gui

A KDE desktop GUI for [USBGuard](https://github.com/USBGuard/usbguard), built with Rust, [CXX-Qt](https://github.com/KDAB/cxx-qt) and [Kirigami](https://develop.kde.org/frameworks/kirigami/).

Show the USB devices USBGuard knows about, allow, block or reject them (once or permanently), and view and edit the rules policy.

## Build

Fedora:

```sh
sudo dnf install qt6-qtbase-devel qt6-qtdeclarative-devel kf6-kirigami-devel usbguard
cargo run
```

CXX-Qt finds Qt through `qmake6`; set `QMAKE=/path/to/qmake6` if it is not on `PATH`.
