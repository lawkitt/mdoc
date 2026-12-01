"""A test MCP client: one tool call through an installed mdoc-mcp (#1496).

Usage: connector-client.py --shim <path> --never <name> [--never <name>]
           --transcript <file> <tool> [<arguments as JSON>]

Starts the shim as an AI app does, over stdio, makes the one call and prints
{"text": ..., "isError": ...}. Every line the shim writes goes to the
transcript and is searched, decoded, for each word of each --never name; one
found ends the run with an error. Both hosted platforms run it.
"""

import argparse
import json
import queue
import re
import subprocess
import sys
import tempfile
import threading

TOOLS = ["list_documents", "get_document", "deliver_reply"]
# The shim waits 20 s for an mdoc it started, and 30 s for an answer.
TIMEOUT = 90


def strings(value):
    """Every string in a JSON value, keys included."""
    if isinstance(value, str):
        yield value
    elif isinstance(value, list):
        for item in value:
            yield from strings(item)
    elif isinstance(value, dict):
        for key, item in value.items():
            yield key
            yield from strings(item)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--shim", required=True)
    parser.add_argument("--never", action="append", required=True)
    parser.add_argument("--transcript", required=True)
    parser.add_argument("tool", choices=TOOLS)
    parser.add_argument("arguments", nargs="?", default="{}")
    args = parser.parse_args()
    words = [word.lower() for name in args.never for word in re.split(r"\W+", name) if word]
    if not words:
        sys.exit("--never names no word")

    with tempfile.TemporaryFile() as errors, open(args.transcript, "a", encoding="utf-8") as log:
        shim = subprocess.Popen(
            [args.shim], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errors
        )
        timer = threading.Timer(TIMEOUT, shim.kill)
        timer.start()
        # Read apart: an mdoc the shim starts may hold its stdout open, so the
        # end of it may never come.
        lines = queue.Queue()

        def read():
            for raw in shim.stdout:
                lines.put(raw)
            lines.put(b"")

        reader = threading.Thread(target=read, daemon=True)
        reader.start()

        def check(line, when):
            log.write(f"< {line.rstrip()}\n")
            # As sent too, beside its decoded strings: nothing may hide a name.
            try:
                decoded = list(strings(json.loads(line)))
            except ValueError:
                sys.exit(f"not JSON {when}: {line}")
            said = "\n".join([line, *decoded]).lower()
            if any(word in said for word in words):
                sys.exit(f"a name reached the AI app {when}")

        def send(message):
            line = json.dumps({"jsonrpc": "2.0", **message})
            log.write(f"> {line}\n")
            shim.stdin.write(line.encode() + b"\n")
            shim.stdin.flush()

        def request(number, method, params):
            send({"id": number, "method": method, "params": params})
            try:
                raw = lines.get(timeout=TIMEOUT).decode()
            except queue.Empty:
                raw = ""
            if not raw:
                errors.seek(0)
                sys.exit(f"no answer to {method}: {errors.read().decode(errors='replace')}")
            check(raw, f"in the answer to {method}")
            answer = json.loads(raw)
            if answer.get("id") != number or "result" not in answer:
                sys.exit(f"{method} answered {raw}")
            return answer["result"]

        try:
            client = {"name": "mdoc test client", "version": "1"}
            hello = {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": client}
            request(1, "initialize", hello)
            send({"method": "notifications/initialized"})
            tools = [tool["name"] for tool in request(2, "tools/list", {})["tools"]]
            if tools != TOOLS:
                sys.exit(f"the shim offers {tools}")
            call = {"name": args.tool, "arguments": json.loads(args.arguments)}
            result = request(3, "tools/call", call)
            shim.stdin.close()
            if shim.wait(10) != 0:
                sys.exit(f"the shim ended with {shim.returncode}")
            # What it wrote unasked, if anything.
            reader.join(2)
            while not lines.empty():
                if late := lines.get().decode():
                    check(late, "after the answer")
        finally:
            timer.cancel()
            if shim.poll() is None:
                shim.kill()
    text = "\n".join(part["text"] for part in result["content"])
    print(json.dumps({"text": text, "isError": result["isError"]}))


main()
