# messages

A native Linux client for Google Messages (SMS, MMS and RCS), built on [gpui](https://gpui.rs) and
[grcs](https://github.com/escapefromny/grcs). Part of EscapeFromNY, as `org.escapefromny.Messages`.

It works through your Android phone, as Google Messages for web does, so the phone has to be on and
online. Only one web session can be active at a time.

This is an unofficial client. It is not made or endorsed by Google, and a change on their side can
break it.

## Build

`grcs` and `desktop`, which has the library for the desktop's colours, are expected next to this
repository:

```sh
git clone https://github.com/escapefromny/grcs
git clone https://github.com/escapefromny/desktop
git clone https://github.com/escapefromny/messages
cd messages
./install.sh             # debug build for local development
./install.sh --release   # release build
./install.sh --remove    # uninstall
```

On Linux this installs `~/.local/bin/efny-messages`, a launcher and icons.

## Pair

```sh
efny-messages pair
```

This opens a window to sign in to your Google account, then shows an emoji to tap on your phone. The
window needs `python3` with GTK 3 and WebKit2GTK 4.1. `efny-messages pair --help` lists the options
for doing it without one.

The session and your messages are stored unencrypted in `~/.local/share/escapefromny-messages`.
Anyone who can read that folder can read your messages and use the session.

## Attachments

Drop files on a conversation, pick them with the paperclip, or paste a picture. They wait in the
composer until you send, and each goes out as its own message. So does the text in an RCS chat;
otherwise it goes with the last file.

## License

AGPL-3.0-or-later, as `grcs` is. See [LICENSE](LICENSE). The interface icons are from
[Hugeicons](https://hugeicons.com), under the MIT license in
[client/assets/icons/LICENSE](client/assets/icons/LICENSE).
