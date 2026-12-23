#!/usr/bin/env python3
"""Lets an installed, older debug build of Vesper meet good and bad updates.

    test_update.py --app <installed AppImage or Vesper.exe> --update <newer build>
                   --version <its version> --platform linux-x86_64
                   --sign-tool <sign_update>

Everything is signed with a throwaway key and served from this machine, which
only debug builds accept. The bad updates must leave the installed file as it
was. The good one must replace it while Vesper runs and start with a restart.
"""

import argparse
import functools
import hashlib
import http.server
import json
import os
import pathlib
import queue
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

WINDOWS = os.name == "nt"

parser = argparse.ArgumentParser()
for name in ("app", "update", "version", "platform", "sign-tool"):
    parser.add_argument("--" + name, required=True)
args = parser.parse_args()
app = pathlib.Path(args.app).resolve()
update = pathlib.Path(args.update).read_bytes()
tool = str(pathlib.Path(args.sign_tool).resolve())
work = pathlib.Path(tempfile.mkdtemp(prefix="vesper-e2e-"))
served = work / "served"
served.mkdir()


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


server = http.server.ThreadingHTTPServer(
    ("127.0.0.1", 0), functools.partial(Quiet, directory=str(served))
)
threading.Thread(target=server.serve_forever, daemon=True).start()
base = f"http://127.0.0.1:{server.server_port}"


def keygen(name):
    path = work / name
    return path, subprocess.check_output([tool, "keygen", str(path)], text=True).strip()


def release(build, version=args.version, platform=args.platform, key=None):
    """Serves `build` and returns its signed manifest."""
    path, public = key or KEY
    (served / "build").write_bytes(build)
    out = work / "manifest.json"
    subprocess.run(
        [tool, "sign", str(path), platform, str(served / "build"), version, f"{base}/build", str(out)],
        check=True, stdout=subprocess.DEVNULL,
        env={**os.environ, "VESPER_UPDATE_PUBLIC_KEY": public},
    )
    return json.loads(out.read_text())


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def siblings():
    return sorted(p.name for p in app.parent.iterdir())


def start(**extra):
    env = {
        **os.environ,
        "VESPER_UPDATE_MANIFEST_URL": f"{base}/latest.json",
        "VESPER_UPDATE_PUBLIC_KEY": KEY[1],
        "VESPER_DATA_DIR": str(work / "data"),
        **extra,
    }
    process = subprocess.Popen(
        [str(app)], env=env, stderr=subprocess.PIPE, text=True, errors="replace",
        start_new_session=not WINDOWS,
    )
    lines = queue.Queue()

    def pump():
        for line in process.stderr:
            lines.put(line.rstrip())
        lines.put(None)

    threading.Thread(target=pump, daemon=True).start()
    return process, lines


def outcome(lines):
    """What the app settles on, and everything it said until then."""
    said = []
    deadline = time.time() + 120
    while time.time() < deadline:
        try:
            line = lines.get(timeout=max(0.1, deadline - time.time()))
        except queue.Empty:
            break
        if line is None:
            break
        said.append(line)
        if line.startswith("update: ") and line[8:].split("(")[0].split(" ")[0] in (
            "Idle", "Ready", "NeedsMove", "Failed",
        ):
            return line[8:], said
    raise SystemExit("no outcome:\n" + "\n".join(said))


def stop(process):
    if WINDOWS:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], capture_output=True)
    else:
        os.killpg(process.pid, signal.SIGTERM)
    process.wait(20)
    time.sleep(1)


def refuses(what, manifest, expected):
    (served / "latest.json").write_text(json.dumps(manifest))
    before, names = digest(app), siblings()
    process, lines = start()
    result, said = outcome(lines)
    alive = process.poll() is None
    stop(process)
    ok = (
        result.startswith(expected[0])
        and any(expected[1] in line for line in said)
        and alive and digest(app) == before and siblings() == names
    )
    print(f"{'ok  ' if ok else 'FAIL'} {what}: {result}", flush=True)
    if not ok:
        raise SystemExit(f"alive={alive} same={digest(app) == before} {names} {siblings()}\n" + "\n".join(said))


def running_copies():
    if WINDOWS:
        listing = subprocess.check_output(
            ["powershell", "-NoProfile", "-Command",
             "Get-Process Vesper -ErrorAction SilentlyContinue | ForEach-Object { \"$($_.Id) $($_.MainWindowTitle)\" }"],
            text=True)
        return {int(line.split(" ", 1)[0]): line for line in listing.splitlines() if line.strip()}
    found = {}
    for proc in pathlib.Path("/proc").iterdir():
        if proc.name.isdigit():
            try:
                exe = os.readlink(proc / "exe")
                env = (proc / "environ").read_bytes()
            except OSError:
                continue
            if exe.endswith("/usr/bin/vesper") and f"APPIMAGE={app}".encode() in env:
                found[int(proc.name)] = exe
    return found


KEY = keygen("throwaway.key")
OTHER = keygen("other.key")
old = subprocess.check_output([str(app), "--version"], text=True).strip()
print(f"installed {old}, offering {args.version} for {args.platform}")
assert old != args.version

good = release(update)
bad = bytearray(update)
bad[len(bad) // 2] ^= 1
bad = bytes(bad)

(served / "build").write_bytes(bad)
refuses("damaged build", good, ("Failed", "damaged"))
refuses("damaged build with a matching hash",
        {**good, "sha256": hashlib.sha256(bad).hexdigest()}, ("Failed", "signature"))
refuses("another key", release(update, key=OTHER), ("Failed", "signature"))
for platform in ("macos", "windows-x64", "linux-x86_64", "linux-aarch64"):
    if platform != args.platform:
        refuses(f"signed for {platform}", release(update, platform=platform), ("Failed", "signature"))
refuses("older version", release(update, version="0.0.0"), ("Idle", "Checking"))
refuses("older version under a newer number",
        {**release(update, version="0.0.0"), "version": "9.0.0"}, ("Failed", "signature"))
refuses("build that is not the version it is signed as",
        release(update, version="9.0.0"), ("Failed", "checks"))
refuses("signed build that does not start", release(b"nonsense"), ("Failed", "checks"))
refuses("missing build", {**good, "url": f"{base}/missing"}, ("Failed", "downloaded"))
refuses("nonsense manifest", {"version": "9"}, ("Idle", "could not check"))

if not WINDOWS:
    good = release(update)
    os.chmod(app.parent, 0o555)
    try:
        refuses("folder that cannot be written to", good, ("NeedsMove", "NeedsMove"))
    finally:
        os.chmod(app.parent, 0o755)

(served / "latest.json").write_text(json.dumps(release(update)))
process, lines = start(VESPER_UPDATE_RESTART="1")
result, said = outcome(lines)
assert result.startswith("Ready"), "\n".join(said)
assert digest(app) == hashlib.sha256(update).hexdigest(), "installed something else"
print(f"ok   good update: {result}", flush=True)
process.wait(30)
# The restarted copy is the release build, which knows nothing of this test.
for _ in range(60):
    copies = running_copies()
    if copies and process.pid not in copies and (not WINDOWS or any("Vesper" in c for c in copies.values())):
        break
    time.sleep(1)
else:
    raise SystemExit(f"did not start again: {copies}")
time.sleep(10)
copies = running_copies()
assert copies, "the new version did not stay open"
print(f"ok   restarted: {copies}", flush=True)
for pid in copies:
    if WINDOWS:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)
    else:
        os.kill(pid, signal.SIGTERM)
time.sleep(2)
new = subprocess.check_output([str(app), "--version"], text=True).strip()
assert new == args.version, new
left = [name for name in siblings() if ".update" in name or name.endswith(".old")]
assert not left, left
print(f"ok   now {new}, nothing left behind: {siblings()}")
server.shutdown()
shutil.rmtree(work, ignore_errors=True)
sys.exit(0)
