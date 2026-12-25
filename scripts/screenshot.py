#!/usr/bin/env python3
"""Turns the coloured --demo output (on stdin) into assets/demo.svg."""
import html, re, sys

COLORS = {"1;31": ("#ff7b72", 700), "1;32": ("#7ee787", 700), "1;33": ("#ffd866", 700), "36": ("#79c0ff", 400), "2": ("#8b949e", 400)}
lines = ["$ its-always-chrome", *sys.stdin.read().rstrip("\n").split("\n")]
top, step, width = 66, 24, 820
rows = []
for n, line in enumerate(lines):
    spans, style = [], None
    for part in re.split(r"(\x1b\[[\d;]*m)", line):
        if part.startswith("\x1b["):
            style = COLORS.get(part[2:-1])
        elif part:
            color, weight = style or ("#e6edf3", 400)
            spans.append(f'<tspan fill="{color}" font-weight="{weight}">{html.escape(part)}</tspan>')
    rows.append(f'<text x="24" y="{top + n * step}" xml:space="preserve">{"".join(spans)}</text>')
height = top + len(lines) * step + 4
dots = "".join(f'<circle cx="{26 + i * 22}" cy="24" r="6.5" fill="{c}"/>' for i, c in enumerate(["#ff5f57", "#febc2e", "#28c840"]))
print(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}" role="img" aria-label="Terminal showing the answer: It&#39;s Chrome.">'
      f'<rect width="100%" height="100%" rx="12" fill="#0d1117"/>{dots}'
      f'<g font-family="ui-monospace,SFMono-Regular,Menlo,Consolas,monospace" font-size="16">{"".join(rows)}</g></svg>')
