#!/usr/bin/env python3
"""Capture the actual GPUI comparison with Xvfb + Mesa lavapipe.
Usage: python3 scripts/math-shot.py /var/tmp/.../debug/math_compare OUTPUT_DIR [CHECKS_JSON]
MATH_START selects the first sample (0-based); eight samples appear per page.
Requires Xvfb, xdotool, ImageMagick import. Exit 77 means unavailable sockets.
"""
import os
import json
from pathlib import Path
import socket
import subprocess
import sys
import time

binary = str(Path(sys.argv[1]).resolve())
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)
try:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
    with socket.socket(socket.AF_UNIX) as probe:
        probe.bind("\0sudare-math-shot-" + str(os.getpid()))
except OSError as error:
    print("SKIP:", error)
    sys.exit(77)

env = os.environ.copy()
env.pop("WAYLAND_DISPLAY", None)
env.update(RUST_FONTCONFIG_DLOPEN="1", LIBGL_ALWAYS_SOFTWARE="1",
           VK_ICD_FILENAMES="/usr/share/vulkan/icd.d/lvp_icd.json",
           VK_DRIVER_FILES="/usr/share/vulkan/icd.d/lvp_icd.json")
read_fd, write_fd = os.pipe()
xlog = (out / "xvfb.log").open("w")
# Linux abstract Unix sockets work even when /tmp/.X11-unix is read-only (WSL).
# Disable only the pathname listener; TCP stays disabled as well.
xvfb = subprocess.Popen(["Xvfb", "-displayfd", str(write_fd), "-screen", "0",
                         "3840x2160x24", "-dpi", "96", "-nolisten", "tcp",
                         "-nolisten", "unix"],
                        pass_fds=(write_fd,), stdout=xlog, stderr=xlog)
os.close(write_fd)
app = None
try:
    with os.fdopen(read_fd) as display_pipe:
        number = display_pipe.readline().strip()
    if not number:
        print("SKIP: Xvfb could not create a display")
        sys.exit(77)
    env["DISPLAY"] = ":" + number
    with (out / "demo.log").open("w") as log:
        app = subprocess.Popen([binary], env=env, stdout=log, stderr=log)
        window = None
        for _ in range(300):
            result = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^SudaRe math comparison$"],
                                    env=env, text=True, capture_output=True)
            if result.returncode == 0:
                window = result.stdout.splitlines()[0]
                break
            if app.poll() is not None:
                raise RuntimeError("demo exited; inspect demo.log")
            time.sleep(.1)
        if window is None:
            raise RuntimeError("window did not appear")
        def run(*args):
            return subprocess.run(args, env=env, check=True, text=True, capture_output=True).stdout
        run("xdotool", "windowfocus", window)
        run("xdotool", "windowmove", window, "0", "0")
        time.sleep(2)
        def shot(name):
            run("import", "-window", window, str(out / (name + ".png")))
        shot("comparison")
        # Optional JSON: [{"x":445,"y":325,"names":["atom","body","group","fraction"]}].
        # Each later name captures one real Space keypress. MATH_START selects
        # a page of eight samples without changing their global row numbers.
        checks = []
        if len(sys.argv) > 3:
            checks = json.loads(Path(sys.argv[3]).read_text())
        elif env.get("MATH_START", "0") == "0":
            checks = [
                {"x": 445, "y": 325, "names": ["atom", "numerator", "numerator-group", "fraction"]},
                {"x": 454, "y": 226, "names": ["superscript"]},
            ]
        for check in checks:
            run("xdotool", "mousemove", "--window", window,
                str(check["x"]), str(check["y"]), "click", "1")
            for index, name in enumerate(check["names"]):
                if index:
                    run("xdotool", "key", "space")
                time.sleep(.4)
                shot("selection-" + name)
        print("Captured", window, "to", out)
finally:
    if app is not None:
        app.terminate()
        try:
            app.wait(timeout=10)
        except subprocess.TimeoutExpired:
            app.kill()
            app.wait()
    xvfb.terminate()
    xvfb.wait(timeout=10)
    xlog.close()
