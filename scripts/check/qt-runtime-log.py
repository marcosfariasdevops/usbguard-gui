#!/usr/bin/env python3
"""Fail on tagged Qt diagnostics; recognize one explicitly approved stock Breeze warning."""

import argparse
import sys
import unittest
from pathlib import Path

HEADER = (
    "qt:warning: QQmlExpression: Expression "
    "file:///usr/lib64/qt6/qml/org/kde/kirigami/controls/PageRow.qml:1061:25 "
    "depends on non-bindable properties:"
)
CONTINUATION = "qt:warning:     QQuickRectangle::gradient"
DIAGNOSTICS = ("qt:warning:", "qt:critical:", "qt:fatal:")


def check(log, allow_known_breeze=False):
    """Return the event count, or reject the first unexpected/malformed diagnostic."""
    lines = log.split("\n")
    index = 0
    count = 0
    while index < len(lines):
        line = lines[index]
        if allow_known_breeze and line == HEADER:
            first = index
            index += 1
            while index < len(lines) and lines[index] == CONTINUATION:
                index += 1
            if index - first not in (2, 3):
                raise ValueError(f"line {first + 1}: incomplete or malformed Kirigami warning block")
            count += 1
            continue
        if line.startswith(DIAGNOSTICS):
            raise ValueError(f"line {index + 1}: unexpected Qt diagnostic: {line}")
        index += 1
    return count


class LogTests(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(check("qt:info: ready\ninfo: connected\nqt:debug: value"), 0)

    def test_exact_blocks(self):
        log = "\n".join((HEADER, CONTINUATION, HEADER, CONTINUATION, CONTINUATION))
        self.assertEqual(check(log, True), 2)

    def test_strict_zero(self):
        with self.assertRaises(ValueError):
            check(HEADER + "\n" + CONTINUATION)

    def test_unexpected_diagnostics(self):
        for line in (
            "qt:warning: Other warning",
            "qt:critical: Critical",
            "qt:fatal: Fatal",
            HEADER.replace("qt:warning:", "qt:critical:"),
            HEADER.replace("qt:warning:", "qt:fatal:"),
            HEADER.replace(":1061:25", ":1062:25"),
            HEADER.replace("/usr/lib64/", "/tmp/"),
            HEADER + " unexpected suffix",
            CONTINUATION,
            CONTINUATION + " unexpected suffix",
        ):
            with self.subTest(line=line), self.assertRaises(ValueError):
                check(line, True)

    def test_malformed_blocks(self):
        for log in (
            HEADER,
            HEADER + "\nqt:info: unrelated\n" + CONTINUATION,
            HEADER + "\nqt:warning:     QQuickRectangle::color",
            "\n".join((HEADER, CONTINUATION, CONTINUATION, CONTINUATION)),
            HEADER + "\n" + CONTINUATION + "\nqt:warning: Other warning",
            HEADER + "\n" + CONTINUATION + "\nqt:critical: Other critical",
            HEADER + "\n" + CONTINUATION + "\nqt:fatal: Other fatal",
            HEADER + "\n" + CONTINUATION + "\nqt:info: gap\n" + CONTINUATION,
            HEADER + "\n" + CONTINUATION + "\n" + HEADER,
            HEADER + "\r\n" + CONTINUATION,
        ):
            with self.subTest(log=log), self.assertRaises(ValueError):
                check(log, True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path, nargs="?")
    parser.add_argument("--allow-known-breeze", action="store_true")
    parser.add_argument("--report", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(LogTests)
        return 0 if unittest.TextTestRunner(verbosity=2).run(suite).wasSuccessful() else 1
    if args.log is None:
        parser.error("log is required unless running --self-test")
    try:
        count = check(args.log.read_bytes().decode("utf-8", errors="replace"), args.allow_known_breeze)
    except ValueError as error:
        print(error, file=sys.stderr)
        return 1
    if args.report:
        print(f"Qt log verified: {count} known Kirigami warning events; 0 unexpected diagnostics")
        if count:
            print(HEADER)
            print(CONTINUATION)
    return 0


if __name__ == "__main__":
    sys.exit(main())
