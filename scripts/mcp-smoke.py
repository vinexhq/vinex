"""Checks that a command serves vinex's MCP server over stdio.

    python3 -I scripts/mcp-smoke.py <command> [<arg>...]

Starts <command> (found with shutil.which, so `npx` finds `npx.cmd` on
Windows) and, waiting for each response before the next step:

1. initialize (30 s: a first `npx` downloads); the protocol version must be
   2025-11-25;
2. notifications/initialized;
3. tools/list (10 s); a tool named vinex_eval must be listed;
4. tools/call vinex_eval {"expr": "1 + 1"} (10 s): not an error, displayed
   "2";
5. only then closes stdin; the server must exit 0 within 5 s.

Every line the server writes to stdout must be a JSON-RPC 2.0 message.
Prints `mcp-smoke: ok (<n> tools)` and exits 0; otherwise prints what failed
and the server's stderr, stops the server (and its children), and exits 1.
Exits 2 on a usage error. Standard library only.
"""

import json
import os
import queue
import shutil
import signal
import subprocess
import sys
import threading
import time

PROTOCOL = "2025-11-25"


class Failed(Exception):
    pass


def usage():
    print("usage: python3 -I scripts/mcp-smoke.py <command> [<arg>...]", file=sys.stderr)
    sys.exit(2)


def start(argv):
    program = shutil.which(argv[0])
    if program is None:
        raise Failed(f"cannot find {argv[0]!r} on PATH")
    options = {}
    if os.name == "posix":
        # Its own process group, so that stopping it stops its children
        # (npx runs node, which runs vinex).
        options["start_new_session"] = True
    else:
        options["creationflags"] = subprocess.CREATE_NEW_PROCESS_GROUP
    return subprocess.Popen(
        [program] + argv[1:],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        **options,
    )


def stop(process):
    if process.poll() is not None:
        return
    if os.name == "posix":
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except OSError:
            pass
    else:
        subprocess.run(
            ["taskkill", "/T", "/F", "/PID", str(process.pid)],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    try:
        process.kill()
    except OSError:
        pass
    process.wait()


def pump(stream, lines):
    """Puts each line of `stream` on `lines`, then None at its end."""
    for line in iter(stream.readline, b""):
        lines.put(line)
    lines.put(None)


class Server:
    def __init__(self, argv):
        self.process = start(argv)
        self.lines = queue.Queue()
        self.stderr = []
        threading.Thread(target=pump, args=(self.process.stdout, self.lines), daemon=True).start()
        self.stderr_thread = threading.Thread(
            target=lambda: self.stderr.extend(iter(self.process.stderr.readline, b"")),
            daemon=True,
        )
        self.stderr_thread.start()
        self.ended = False

    def send(self, message):
        try:
            self.process.stdin.write(json.dumps(message).encode() + b"\n")
            self.process.stdin.flush()
        except OSError as e:
            raise Failed(f"cannot write to the server: {e}")

    def message(self, deadline, waiting_for):
        """The next stdout message, or None at the end of stdout."""
        left = deadline - time.monotonic()
        if left <= 0 or self.ended:
            if self.ended:
                return None
            raise Failed(f"no response to {waiting_for}")
        try:
            line = self.lines.get(timeout=left)
        except queue.Empty:
            raise Failed(f"no response to {waiting_for}")
        if line is None:
            self.ended = True
            return None
        try:
            message = json.loads(line)
        except ValueError:
            raise Failed(f"stdout line is not JSON: {line[:200]!r}")
        if not isinstance(message, dict) or message.get("jsonrpc") != "2.0":
            raise Failed(f"stdout line is not a JSON-RPC 2.0 message: {line[:200]!r}")
        return message

    def request(self, id, method, params, seconds):
        message = {"jsonrpc": "2.0", "id": id, "method": method}
        if params is not None:
            message["params"] = params
        self.send(message)
        deadline = time.monotonic() + seconds
        while True:
            response = self.message(deadline, method)
            if response is None:
                raise Failed(f"the server's stdout ended before it answered {method}")
            if response.get("id") == id and "method" not in response:
                if "error" in response:
                    raise Failed(f"{method} failed: {json.dumps(response['error'])}")
                result = response.get("result")
                if not isinstance(result, dict):
                    raise Failed(f"{method}: no result object: {json.dumps(response)}")
                return result

    def finish(self, seconds):
        """Closes stdin; the server must end its stdout and exit 0."""
        self.process.stdin.close()
        deadline = time.monotonic() + seconds
        while self.message(deadline, "the end of input (the server did not exit)") is not None:
            pass
        try:
            code = self.process.wait(timeout=max(0.0, deadline - time.monotonic()))
        except subprocess.TimeoutExpired:
            raise Failed(f"the server did not exit within {seconds} s of the end of input")
        if code != 0:
            raise Failed(f"the server exited {code} at the end of input")


def smoke(server):
    result = server.request(
        1,
        "initialize",
        {
            "protocolVersion": PROTOCOL,
            "capabilities": {},
            "clientInfo": {"name": "mcp-smoke", "version": "1"},
        },
        30,
    )
    if result.get("protocolVersion") != PROTOCOL:
        raise Failed(f"initialize: protocol version {result.get('protocolVersion')!r}, not {PROTOCOL}")
    server.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
    result = server.request(2, "tools/list", None, 10)
    tools = result.get("tools")
    names = [t.get("name") for t in tools if isinstance(t, dict)] if isinstance(tools, list) else []
    if "vinex_eval" not in names:
        raise Failed(f"tools/list: no tool named vinex_eval (tools: {names})")
    result = server.request(
        3,
        "tools/call",
        {"name": "vinex_eval", "arguments": {"expr": "1 + 1"}},
        10,
    )
    display = (result.get("structuredContent") or {}).get("value", {})
    display = display.get("display") if isinstance(display, dict) else None
    if result.get("isError") is not False or display != "2":
        raise Failed(f"tools/call vinex_eval 1 + 1: {json.dumps(result)}")
    server.finish(5)
    return len(names)


def main(argv):
    if not argv:
        usage()
    server = None
    try:
        server = Server(argv)
        n = smoke(server)
    except Failed as e:
        print(f"mcp-smoke: {e}")
        if server is not None:
            stop(server.process)
            server.stderr_thread.join(1)
            text = b"".join(server.stderr).decode("utf-8", "replace")
            print("mcp-smoke: the server's stderr:" + ("\n" + text if text else " (empty)"))
        return 1
    print(f"mcp-smoke: ok ({n} tools)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
