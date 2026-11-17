#!/usr/bin/env python3
"""Web UI and reverse proxy for the native Vela package (standard library only).

Started by `./vela.sh run` next to the server. It does what docker/nginx.conf does: serves the
built admin web from web/ and forwards the API, the Voice WebSocket, MCP and health routes to the
server. Proxied requests are plain TCP tunnels (one request per connection), so streaming
responses and WebSockets pass through untouched. Request URLs are never logged: Voice tickets
travel in the WebSocket query string.

Environment: VELA_WEB_ROOT (default web), VELA_WEB_BIND (default 127.0.0.1), VELA_WEB_PORT
(default 8080), VELA_SERVER_PORT (default 8000), VELA_MQTT_WS_PORT (default 9001).
"""
import asyncio
import mimetypes
import os
import re
import sys
import urllib.parse

ROOT = os.path.realpath(os.environ.get("VELA_WEB_ROOT", "web"))
BIND = os.environ.get("VELA_WEB_BIND", "127.0.0.1")
PORT = int(os.environ.get("VELA_WEB_PORT", "8080"))
SERVER = ("127.0.0.1", int(os.environ.get("VELA_SERVER_PORT", "8000")))
MQTT_WS = ("127.0.0.1", int(os.environ.get("VELA_MQTT_WS_PORT", "9001")))
MAX_HEAD = 64 * 1024

for ext, kind in (
    (".js", "text/javascript"), (".mjs", "text/javascript"), (".css", "text/css"),
    (".wasm", "application/wasm"), (".svg", "image/svg+xml"), (".json", "application/json"),
    (".woff2", "font/woff2"), (".map", "application/json"), (".webmanifest", "application/manifest+json"),
):
    mimetypes.add_type(kind, ext)

REASONS = {200: "OK", 400: "Bad Request", 404: "Not Found", 405: "Method Not Allowed", 502: "Bad Gateway"}
API_PATH = re.compile(r"^/(api|voice)(/|$)")


def response(status, body=b"", ctype="text/plain; charset=utf-8", extra=(), head_only=False):
    lines = [
        f"HTTP/1.1 {status} {REASONS[status]}",
        f"Content-Type: {ctype}",
        f"Content-Length: {len(body)}",
        "Connection: close",
        *extra,
    ]
    return ("\r\n".join(lines) + "\r\n\r\n").encode("latin-1") + (b"" if head_only else body)


def serve_static(method, path):
    if method not in ("GET", "HEAD"):
        return response(405)
    head_only = method == "HEAD"
    try:
        rel = urllib.parse.unquote(path.split("?", 1)[0]).lstrip("/")
        full = os.path.realpath(os.path.join(ROOT, rel))
    except ValueError:
        return response(404, b"not found", head_only=head_only)
    if full != ROOT and not full.startswith(ROOT + os.sep):
        return response(404, b"not found", head_only=head_only)
    if os.path.isdir(full):
        full = os.path.join(full, "index.html")
    if not os.path.isfile(full):
        # Single-page app: unknown routes get index.html, missing files with an extension do not.
        if "." in os.path.basename(rel):
            return response(404, b"not found", head_only=head_only)
        full = os.path.join(ROOT, "index.html")
        if not os.path.isfile(full):
            return response(404, b"web UI not found; is the web/ folder present?", head_only=head_only)
    with open(full, "rb") as handle:
        body = handle.read()
    kind = mimetypes.guess_type(full)[0] or "application/octet-stream"
    if kind.startswith("text/") or kind in ("application/json", "image/svg+xml"):
        kind += "; charset=utf-8" if "charset" not in kind else ""
    cache = "public, max-age=31536000, immutable" if "/assets/" in full.replace(os.sep, "/") else "no-cache"
    return response(200, body, kind, (f"Cache-Control: {cache}",), head_only)


async def proxy(reader, writer, request_line, headers, target, peer):
    try:
        ureader, uwriter = await asyncio.open_connection(*target)
    except OSError:
        writer.write(response(502, b"The Vela server is not accepting connections yet. It opens its "
                                   b"port after every provider model has been downloaded; check logs/server.log."))
        await writer.drain()
        return
    lower = {name.lower(): value for name, value in headers}
    upgrade = "upgrade" in lower.get("connection", "").lower()
    out = [request_line]
    for name, value in headers:
        key = name.lower()
        if key == "x-forwarded-for" or (key == "connection" and not upgrade):
            continue
        out.append(f"{name}: {value}")
    forwarded = lower.get("x-forwarded-for")
    out.append(f"X-Forwarded-For: {forwarded + ', ' if forwarded else ''}{peer}")
    if "x-forwarded-proto" not in lower:
        out.append("X-Forwarded-Proto: http")
    if not upgrade:
        out.append("Connection: close")
    uwriter.write(("\r\n".join(out) + "\r\n\r\n").encode("latin-1"))

    async def client_to_upstream():
        try:
            while True:
                data = await reader.read(65536)
                if not data:
                    break
                uwriter.write(data)
                await uwriter.drain()
            if uwriter.can_write_eof():
                uwriter.write_eof()
        except (ConnectionError, OSError):
            uwriter.close()

    async def upstream_to_client():
        try:
            while True:
                data = await ureader.read(65536)
                if not data:
                    break
                writer.write(data)
                await writer.drain()
        except (ConnectionError, OSError):
            pass

    sender = asyncio.ensure_future(client_to_upstream())
    try:
        # The exchange ends when the server closes its side.
        await upstream_to_client()
    finally:
        sender.cancel()
        uwriter.close()


async def handle(reader, writer):
    peername = writer.get_extra_info("peername")
    peer = peername[0] if peername else "unknown"
    try:
        try:
            raw = await reader.readuntil(b"\r\n\r\n")
        except (asyncio.IncompleteReadError, asyncio.LimitOverrunError, ConnectionError):
            return
        lines = raw[:-4].decode("latin-1").split("\r\n")
        request_line = lines[0]
        parts = request_line.split(" ")
        if len(parts) != 3:
            writer.write(response(400))
            await writer.drain()
            return
        method, target, _ = parts
        headers = []
        for line in lines[1:]:
            name, sep, value = line.partition(":")
            if sep:
                headers.append((name.strip(), value.strip()))
        accept = next((v for k, v in headers if k.lower() == "accept"), "")
        path = target.split("?", 1)[0]

        if path in ("/voice/v1/", "/health", "/ready") or API_PATH.match(path):
            await proxy(reader, writer, request_line, headers, SERVER, peer)
        elif path == "/mcp":
            writer.write(serve_static(method, "/index.html"))
        elif path.startswith("/mcp/"):
            # Browser page loads under /mcp/ get the SPA; MCP POST, SSE and DELETE go to the server.
            if method == "GET" and "text/html" in accept:
                writer.write(serve_static(method, "/index.html"))
            else:
                await proxy(reader, writer, request_line, headers, SERVER, peer)
        elif path == "/mqtt-ws":
            await proxy(reader, writer, request_line, headers, MQTT_WS, peer)
        elif path.startswith("/mqtt/"):
            writer.write(response(404))
        else:
            writer.write(serve_static(method, target))
        await writer.drain()
    except (ConnectionError, OSError):
        pass
    finally:
        writer.close()


async def main():
    server = await asyncio.start_server(handle, BIND, PORT, limit=MAX_HEAD)
    print(f"web UI listening on http://{BIND}:{PORT} (server {SERVER[0]}:{SERVER[1]}, root {ROOT})", flush=True)
    async with server:
        await server.serve_forever()


if __name__ == "__main__":
    try:
        asyncio.run(main())
    except KeyboardInterrupt:
        pass
    except OSError as error:
        print(f"web UI could not start on {BIND}:{PORT}: {error}", file=sys.stderr, flush=True)
        sys.exit(1)
