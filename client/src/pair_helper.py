"""One-shot ephemeral WebKit2GTK window that signs into Google Messages and
captures both cookies and a BotGuard attestation token as JSON on stdout.

Reads config JSON from stdin:
  {"url": "...", "botguard_js": "...", "required_cookies": [...]}

Exit codes:
  0: success (JSON {"cookies": {...}, "botguard_token": "..."} on stdout)
  1: error (JSON {"error": "..."} on stdout)
  2: user closed the window before completing sign-in
  3: GTK3 / WebKit2 4.1 unavailable
"""

import json
import sys
from urllib.parse import urlparse


def emit_error(msg, code=1, unavailable=False):
    payload = {"error": str(msg)}
    if unavailable:
        payload["unavailable"] = True
    sys.stdout.write(json.dumps(payload) + "\n")
    sys.stdout.flush()
    sys.exit(code)


try:
    import gi

    gi.require_version("Gtk", "3.0")
    gi.require_version("WebKit2", "4.1")
    from gi.repository import Gtk, WebKit2
except Exception as exc:
    emit_error(f"GTK3/WebKit2 4.1 unavailable: {exc}", code=3, unavailable=True)


HANDLER_NAME = "efnyMessagesPair"


class PairingWindow:
    def __init__(self, cfg):
        self.cfg = cfg
        self.required = list(cfg.get("required_cookies", []))
        self.botguard_js = cfg["botguard_js"]
        self.target_url = cfg["url"]
        self.cookies = None
        self.capturing = False
        self.done = False
        self.exit_code = 2

        data_manager = WebKit2.WebsiteDataManager.new_ephemeral()
        self.context = WebKit2.WebContext.new_with_website_data_manager(data_manager)
        self.cookie_manager = data_manager.get_cookie_manager()

        ucm = WebKit2.UserContentManager()
        ucm.register_script_message_handler(HANDLER_NAME)
        ucm.connect(f"script-message-received::{HANDLER_NAME}", self.on_script_message)

        self.webview = WebKit2.WebView(
            web_context=self.context,
            user_content_manager=ucm,
        )
        self.webview.connect("load-changed", self.on_load_changed)

        self.window = Gtk.Window(title="Sign in to Google Messages")
        self.window.set_default_size(920, 720)
        self.window.connect("delete-event", self.on_delete)

        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        box.pack_start(self.webview, True, True, 0)

        self.status_label = Gtk.Label(
            label="Sign in to your Google account. This window closes automatically once connected."
        )
        self.status_label.set_xalign(0.0)
        self.status_label.set_margin_start(12)
        self.status_label.set_margin_end(12)
        self.status_label.set_margin_top(6)
        self.status_label.set_margin_bottom(6)
        box.pack_start(self.status_label, False, False, 0)

        self.window.add(box)
        self.window.show_all()
        self.webview.load_uri(self.target_url)

    def set_status(self, text):
        self.status_label.set_text(text)

    def on_delete(self, _widget, _event):
        if not self.done:
            self.exit_code = 2
        Gtk.main_quit()
        return False

    def on_load_changed(self, view, event):
        if self.done or self.capturing:
            return
        if event != WebKit2.LoadEvent.FINISHED:
            return
        uri = view.get_uri() or ""
        parsed = urlparse(uri)
        if parsed.scheme != "https" or parsed.hostname != "messages.google.com":
            return
        if not parsed.path.startswith("/web/config"):
            return

        self.capturing = True
        self.set_status("Signed in. Capturing session cookies...")
        self.cookie_manager.get_cookies(uri, None, self.on_cookies, None)

    def on_cookies(self, manager, result, _user_data):
        try:
            soup_cookies = manager.get_cookies_finish(result)
        except Exception as exc:
            self.capturing = False
            self.set_status(f"Failed to read cookies: {exc}")
            sys.stderr.write(f"pair: get_cookies failed: {exc}\n")
            return

        jar = {}
        for c in soup_cookies:
            name = c.get_name()
            value = c.get_value()
            if name and value:
                jar[name] = value

        missing = [name for name in self.required if not jar.get(name)]
        if missing:
            self.capturing = False
            msg = f"Waiting for required cookies ({', '.join(missing)})..."
            self.set_status(msg)
            sys.stderr.write(f"pair: {msg}\n")
            return

        self.cookies = jar
        self.set_status("Minting BotGuard attestation token...")
        wrapped = (
            "(async () => {\n"
            "  try {\n"
            f"    const value = await ({self.botguard_js});\n"
            f"    window.webkit.messageHandlers.{HANDLER_NAME}.postMessage("
            "JSON.stringify({ ok: true, result: value }));\n"
            "  } catch (err) {\n"
            f"    window.webkit.messageHandlers.{HANDLER_NAME}.postMessage("
            "JSON.stringify({ ok: false, error: String(err) }));\n"
            "  }\n"
            "})();\n"
        )
        self.webview.evaluate_javascript(wrapped, -1, None, None, None, None, None)

    def on_script_message(self, _ucm, js_result):
        if self.done:
            return
        try:
            raw = js_result.get_js_value().to_string()
            msg = json.loads(raw)
        except Exception as exc:
            self.finish_error(f"Failed to decode script message: {exc}")
            return

        if not msg.get("ok"):
            self.finish_error(msg.get("error") or "BotGuard script failed")
            return

        result = msg.get("result") or {}
        bg_token = result.get("botguard_token")
        if not bg_token:
            self.finish_error("BotGuard script returned an empty botguard_token")
            return

        try:
            inner = json.loads(bg_token)
        except Exception:
            inner = {}
        if isinstance(inner, dict) and inner.get("error"):
            self.finish_error(f"BotGuard error: {inner['error']}")
            return

        self.done = True
        self.exit_code = 0
        out = {"cookies": self.cookies, "botguard_token": bg_token}
        sys.stdout.write(json.dumps(out) + "\n")
        sys.stdout.flush()
        self.window.destroy()
        Gtk.main_quit()

    def finish_error(self, message):
        self.done = True
        self.exit_code = 1
        sys.stdout.write(json.dumps({"error": str(message)}) + "\n")
        sys.stdout.flush()
        self.window.destroy()
        Gtk.main_quit()


def main():
    try:
        cfg = json.load(sys.stdin)
    except Exception as exc:
        emit_error(f"invalid helper config JSON: {exc}", code=1)

    win = PairingWindow(cfg)
    Gtk.main()
    sys.exit(win.exit_code)


if __name__ == "__main__":
    main()
