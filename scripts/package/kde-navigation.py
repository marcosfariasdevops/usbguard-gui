#!/usr/bin/env python3
"""Read and navigate the real, English screenshot fixture, never edit/apply a rule."""

import csv
import io
import re
import subprocess
import sys
import time
from pathlib import Path

shots = Path(sys.argv[1])
scale = 2
width = 780


def run(*args):
    return subprocess.run(args, check=True, text=True, capture_output=True).stdout


def norm(text):
    return " ".join(re.findall(r"[a-z0-9:]+", text.lower()))


def read_page(name):
    # Wait for the page's animation and backend notification, then read the rendered labels.
    time.sleep(2)
    path = shots / f"{name}.png"
    run("import", "-window", "root", "-crop", f"{width}x612+0+0", "+repage", str(path))
    enlarged = shots / "ocr.png"
    run("magick", str(path), "-resize", "200%", str(enlarged))
    data = run("tesseract", str(enlarged), "stdout", "--dpi", "192", "--psm", "11", "tsv")
    groups = {}
    for word in csv.DictReader(io.StringIO(data), delimiter="\t", quoting=csv.QUOTE_NONE):
        if word["level"] != "5" or not word["text"].strip():
            continue
        key = (word["block_num"], word["par_num"], word["line_num"])
        groups.setdefault(key, []).append(word)
    lines = list(groups.values())
    print(
        f"Checking rendered page: {name}: "
        + " | ".join(norm(" ".join(word["text"] for word in words)) for words in lines),
        flush=True,
    )
    return lines


def find(lines, label, header=False):
    # OCR can join adjacent glyphs (observed "1rule" in all four styles).
    compact = norm(label).replace(" ", "")
    matches = []
    for words in lines:
        for start in range(len(words)):
            part = ""
            for end in range(start, len(words)):
                part += norm(words[end]["text"]).replace(" ", "")
                if compact not in part:
                    continue
                selected = words[start : end + 1]
                left = min(int(word["left"]) for word in selected)
                top = min(int(word["top"]) for word in selected)
                right = max(int(word["left"]) + int(word["width"]) for word in selected)
                bottom = max(int(word["top"]) + int(word["height"]) for word in selected)
                x, y = (left + right) // (2 * scale), (top + bottom) // (2 * scale)
                if not header or (x > 178 and y < 48):
                    matches.append((part, x, y))
                break
    return min(matches, key=lambda match: len(match[0])) if matches else None


def require(lines, label):
    match = find(lines, label)
    if match is None:
        raise RuntimeError(f"Missing rendered label: {label}")
    return match


def click(x, y):
    run("xdotool", "mousemove", str(x), str(y), "click", "1")


def click_label(lines, label):
    _, x, y = require(lines, label)
    click(x, y)


def back():
    # Kirigami PageRow handles the platform Back shortcut.
    run("xdotool", "key", "--clearmodifiers", "alt+Left")


def require_header(lines, title):
    # Unlike the drawer, the active page header is above the content and to its right.
    if find(lines, title, header=True) is None:
        raise RuntimeError(f"Missing active page header: {title}")


def library(name):
    lines = read_page(name)
    require_header(lines, "Presets")
    if find(lines, "Rules of Fixture") or find(lines, "Rule text of Fixture"):
        raise RuntimeError("Editor still visible after Back")
    require(lines, "1 rule")
    require(lines, "Fixture")
    return lines


def edit(lines, label, name):
    # Both themes anchor the row overflow to the right edge. Find the fixture's row by its rendered name.
    _, _, y = require(lines, "Fixture")
    click(width - 27, y)
    menu = read_page(f"{name}-menu")
    click_label(menu, label)


def rules(name):
    lines = read_page(name)
    require_header(lines, "Rules of Fixture")
    if find(lines, "Rule text of Fixture"):
        raise RuntimeError("Text editor still visible after Back")
    require(lines, "Allow")
    return lines


def text_editor(name):
    lines = read_page(name)
    require_header(lines, "Rule text of Fixture")
    require(lines, "allow id 1d6b:0002")


def rules_to_text(lines, name):
    action = find(lines, "Edit as text")
    if action is not None:
        click(action[1], action[2])
    else:
        # Narrow page toolbars move this action into their overflow.
        click(width - 23, 24)
        click_label(read_page(f"{name}-toolbar"), "Edit as text")
    text_editor(name)


window = run("xdotool", "search", "--onlyvisible", "--class", "usbguard").splitlines()[0]
# 900px allows adjacent PageRow columns. Exercise the one-column responsive layout
# so Back actually pops the owned items, not merely scrolls to an adjacent column.
run("xdotool", "windowsize", window, str(width), "612")
presets = library("presets-fixture")
edit(presets, "Edit rules", "rules-open")
rules_to_text(rules("rules-open"), "text-from-rules")
back()
rules("rules-back")
back()
presets = library("presets-back")
edit(presets, "Edit as text", "text-open")
text_editor("text-open")
back()
presets = library("presets-back-again")
edit(presets, "Edit rules", "rules-reopen")
rules_to_text(rules("rules-reopen"), "text-reopened")
# Leave a three-page stack intact and switch to Settings, then return to Presets.
click(60, 561)
require_header(read_page("settings-from-nested"), "Settings")
click(60, 126)
presets = library("presets-returned")
edit(presets, "Edit as text", "text-reopen")
text_editor("text-reopen")
back()
library("presets-final")
run("xdotool", "windowsize", window, "900", "612")
print("Nested navigation and fixture rule verified", flush=True)
