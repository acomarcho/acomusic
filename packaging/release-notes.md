| | Get | First start |
|---|---|---|
| Mac, Apple chip, macOS 15 or newer | `mac.dmg` | Drag acomusic to Applications. macOS blocks it the first time, because it isn't signed by Apple: open it once, then allow it in System Settings, Privacy & Security |
| Windows 10 or 11, 64-bit | `windows-setup.exe` installs it for you, `windows-portable.exe` is the app as one file | Windows may warn, because it isn't signed: More info, Run anyway |
| Android 9 or newer, 64-bit ARM | `android.apk` | Allow your browser or file app to install apps |
| Linux, 64-bit Intel or AMD | `linux-x86_64.tar.gz` | Unpack it and run `bin/acomusic`. To install it: `tar -xzf acomusic-*-linux-x86_64.tar.gz -C ~/.local --strip-components=1`. Needs glibc 2.39 (Ubuntu 24.04, Debian 13, Fedora 40 or newer), Vulkan, and PulseAudio or PipeWire. Only tried on a virtual screen so far, not on a real desktop |
