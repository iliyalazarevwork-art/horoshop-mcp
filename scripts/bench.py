#!/usr/bin/env python3
"""Measures MCP servers for Horoshop side by side. Every call only reads.

    python3 scripts/bench.py "mine=target/release/horoshop-mcp" "other=node other/dist/index.js"

The servers take the stores from the environment (HOROSHOP_STORES_FILE) as usual.
One line in the table is one thing: the start, the list of the tools, a call.
A call has two numbers: the first one in a new process and the median of the next ones.
"""
import json
import os
import shlex
import statistics
import subprocess
import sys
import time

ROUNDS = 3
CALLS = [
    ("20 orders", "horoshop_orders_get", {"limit": 20}),
    ("50 products", "horoshop_catalog_export", {"limit": 50}),
    ("a page with its SEO", "horoshop_admin_page_get", {"id": os.environ.get("BENCH_PAGE", "1060")}),
    ("brands of the panel", "horoshop_admin_list", {"entity": "brands", "limit": 20}),
    ("all redirects", "horoshop_admin_redirect_list", {}),
    ("marketplace feeds", "horoshop_admin_feed_list", {}),
]


class Server:
    def __init__(self, command):
        self.started = time.perf_counter()
        self.p = subprocess.Popen(shlex.split(command), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.n = 0
        self.ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "bench", "version": "1"}})
        self.start_ms = (time.perf_counter() - self.started) * 1000
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def send(self, message):
        self.p.stdin.write(json.dumps(message).encode() + b"\n")
        self.p.stdin.flush()

    def ask(self, method, params):
        self.n += 1
        t = time.perf_counter()
        self.send({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params})
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise SystemExit("the server stopped")
            if json.loads(line).get("id") == self.n:
                return json.loads(line), len(line), (time.perf_counter() - t) * 1000

    def memory_mb(self):
        return int(subprocess.run(["ps", "-o", "rss=", "-p", str(self.p.pid)], capture_output=True, text=True).stdout) / 1024

    def stop(self):
        self.p.stdin.close()
        self.p.terminate()
        self.p.wait()


def measure(command):
    starts = []
    for _ in range(5):
        s = Server(command)
        starts.append(s.start_ms)
        s.stop()
    rows = {"start, ms": f"{statistics.median(starts):.0f}"}
    s = Server(command)
    answer, size, ms = s.ask("tools/list", {})
    rows["tools"] = str(len(answer["result"]["tools"]))
    rows["list of tools, KB"] = f"{size / 1000:.0f}"
    rows["list of tools, ms"] = f"{ms:.0f}"
    for title, tool, args in CALLS:
        times, failed, size = [], False, 0
        for _ in range(ROUNDS + 1):
            answer, size, ms = s.ask("tools/call", {"name": tool, "arguments": args})
            times.append(ms)
            failed = failed or "error" in answer or answer["result"].get("isError", False)
        rows[title + ", ms"] = "failed" if failed else f"{times[0]:.0f} / {statistics.median(times[1:]):.0f} ({size / 1000:.0f} KB)"
    rows["memory, MB"] = f"{s.memory_mb():.0f}"
    s.stop()
    return rows


def main():
    servers = [a.split("=", 1) for a in sys.argv[1:]]
    if not servers or any(len(s) != 2 for s in servers):
        raise SystemExit(__doc__)
    results = [measure(command) for _, command in servers]
    print("| | " + " | ".join(name for name, _ in servers) + " |")
    print("|---|" + "---:|" * len(servers))
    for key in results[0]:
        print(f"| {key} | " + " | ".join(r[key] for r in results) + " |")


if __name__ == "__main__":
    main()
