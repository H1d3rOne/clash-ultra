"""Private mihomo data-plane fixture used by the Rust ignored integration test."""
import contextlib
import http.client
import json
import os
import pathlib
import socket
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Origin(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"fixture-origin")

    def log_message(self, *_):
        pass


class IPv6Server(ThreadingHTTPServer):
    address_family = socket.AF_INET6


def via(port, host, origin):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=2)
    try:
        conn.request("GET", f"http://{host}:{origin}/")
        response = conn.getresponse()
        return response.status == 200 and response.read() == b"fixture-origin"
    except (ConnectionResetError, http.client.RemoteDisconnected):
        return False
    finally:
        conn.close()


def run():
    with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(("127.0.0.1", 0), Origin) as origin, \
            ThreadingHTTPServer(("127.0.0.1", 0), Origin) as second, IPv6Server(("::1", 0), Origin) as ipv6:
        print(origin.server_port, flush=True)  # Rust generates DST-PORT for the actual bound origin.
        config = json.load(sys.stdin)
        threading.Thread(target=ipv6.serve_forever, daemon=True).start()
        threading.Thread(target=second.serve_forever, daemon=True).start()
        threading.Thread(target=origin.serve_forever, daemon=True).start()
        with contextlib.ExitStack() as ports:
            sockets = [ports.enter_context(socket.socket()) for _ in range(5)]
            for s in sockets:
                s.bind(("127.0.0.1", 0))
            a, b, c, d, controller = [s.getsockname()[1] for s in sockets]
            config.update({
                "listeners": [{"name": name, "port": port, "listen": "127.0.0.1",
                               "type": "http", "rule": name} for name, port in [("port-proxy-a", a), ("port-proxy-b", b), ("port-proxy-c", c), ("port-proxy-d", d)]],
                "hosts": {"media.test": "127.0.0.1", "over.test": "127.0.0.1", "base.test": "127.0.0.1"},
                "external-controller": f"127.0.0.1:{controller}",
                "proxy-groups": [{"name": "FixturePick", "type": "select", "proxies": ["REJECT"]}],
                "ipv6": True, "mode": "rule", "rules": ["MATCH,REJECT"],
            })
            path = pathlib.Path(tmp, "config.yaml")
            path.write_text(json.dumps(config))
        with subprocess.Popen([os.environ["ULTRA_TEST_MIHOMO"], "-d", tmp, "-f", str(path)],
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as core:
            try:
                for port in (a, b, c, d):
                    for _ in range(80):
                        if core.poll() is not None:
                            raise RuntimeError("fixture core exited")
                        try:
                            with socket.create_connection(("127.0.0.1", port), timeout=.2):
                                break
                        except OSError:
                            time.sleep(.05)
                    else:
                        raise RuntimeError("fixture listener not ready")
                assert via(a, "base.test", origin.server_port), "A must still use the base subscription rules"
                assert via(b, "over.test", origin.server_port), "B must not inherit A's override"
                assert not via(a, "over.test", origin.server_port), "A must reject the overridden domain"
                assert via(c, "base.test", origin.server_port), "C must match destination port before NETWORK"
                assert not via(c, "media.test", origin.server_port), "C keyword must precede the port match"
                assert via(b, "media.test", origin.server_port), "B must not inherit C keyword"
                assert via(b, "base.test", second.server_port), "second origin must be reachable"
                assert not via(c, "base.test", second.server_port), "C must reject TCP to the other port"
                for host, port in [("127.0.0.1", origin.server_port), ("[::1]", ipv6.server_port)]:
                    assert via(b, host, port), "sibling must reach the literal IP origin"
                    assert not via(d, host, port), "D must reject the matching destination subnet"
                for field, value, base_ok, over_ok in [
                    ("proxy", "DIRECT", True, True),
                    ("proxy", "FixturePick", False, False),
                    ("rule", "port-proxy-a", True, False),
                ]:
                    target = config["listeners"][0]
                    target.pop("rule", None)
                    target.pop("proxy", None)
                    target[field] = value
                    path.write_text(json.dumps(config))
                    ctl = http.client.HTTPConnection("127.0.0.1", controller, timeout=5)
                    try:
                        ctl.request("PUT", "/configs?force=true", json.dumps({"path": str(path)}),
                                    {"Content-Type": "application/json"})
                        ack = ctl.getresponse()
                        assert ack.status == 204, f"reload not acknowledged: {ack.status}"
                        ack.read()
                        ctl.request("GET", "/configs")
                        assert json.loads(ctl.getresponse().read())["mode"] == "rule"
                    finally:
                        ctl.close()
                    assert via(a, "base.test", origin.server_port) == base_ok
                    assert via(a, "over.test", origin.server_port) == over_ok
                    assert via(b, "over.test", origin.server_port), "sibling routing changed"
                    assert core.poll() is None, "original core exited"
            finally:
                core.kill()
                core.wait()
                ipv6.shutdown()
                second.shutdown()
                origin.shutdown()


if __name__ == "__main__":
    run()
