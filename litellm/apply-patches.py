"""Strictly apply unified diff patches to the installed litellm package."""

from __future__ import annotations

import pathlib
import py_compile
import re
import sys

import litellm

HUNK_RE = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


def apply_patch(root: pathlib.Path, patch_path: pathlib.Path) -> list[pathlib.Path]:
    lines = patch_path.read_text(encoding="utf-8").splitlines(keepends=True)
    touched: list[pathlib.Path] = []
    i = 0
    while i < len(lines):
        line = lines[i]
        if not line.startswith("--- "):
            i += 1
            continue
        i += 1
        if i >= len(lines) or not lines[i].startswith("+++ "):
            raise RuntimeError(f"{patch_path}: expected '+++ ' header at line {i + 1}")
        rel = lines[i][4:].strip().split("\t", 1)[0]
        if rel.startswith("b/"):
            rel = rel[2:]
        target = root / rel
        if not target.is_file():
            raise FileNotFoundError(f"{patch_path}: target not found: {target}")
        i += 1

        orig = target.read_text(encoding="utf-8").splitlines(keepends=True)
        out: list[str] = []
        src_pos = 0

        while i < len(lines) and not lines[i].startswith(("diff --git ", "--- ")):
            m = HUNK_RE.match(lines[i])
            if not m:
                raise RuntimeError(f"{patch_path}: expected hunk header at line {i + 1}, got {lines[i]!r}")
            old_start = int(m.group(1))
            old_count = int(m.group(2)) if m.group(2) is not None else 1
            new_count = int(m.group(4)) if m.group(4) is not None else 1
            i += 1

            hunk_start = old_start - 1
            if hunk_start < src_pos:
                raise RuntimeError(f"{patch_path}: overlapping hunk in {rel} at line {old_start}")
            out.extend(orig[src_pos:hunk_start])
            src_pos = hunk_start

            seen_old = 0
            seen_new = 0
            while i < len(lines) and (seen_old < old_count or seen_new < new_count):
                hline = lines[i]
                i += 1
                if hline.startswith("\\"):
                    continue
                tag, body = hline[0], hline[1:]
                if tag == " ":
                    if src_pos >= len(orig) or orig[src_pos] != body:
                        raise RuntimeError(
                            f"{patch_path}: context mismatch in {rel}:{src_pos + 1}: "
                            f"expected {body!r}, found {orig[src_pos] if src_pos < len(orig) else None!r}"
                        )
                    out.append(orig[src_pos])
                    src_pos += 1
                    seen_old += 1
                    seen_new += 1
                elif tag == "-":
                    if src_pos >= len(orig) or orig[src_pos] != body:
                        raise RuntimeError(
                            f"{patch_path}: removal mismatch in {rel}:{src_pos + 1}: "
                            f"expected {body!r}, found {orig[src_pos] if src_pos < len(orig) else None!r}"
                        )
                    src_pos += 1
                    seen_old += 1
                elif tag == "+":
                    out.append(body)
                    seen_new += 1
                else:
                    raise RuntimeError(f"{patch_path}: unexpected hunk prefix {tag!r} in {rel}")
            if seen_old != old_count or seen_new != new_count:
                raise RuntimeError(
                    f"{patch_path}: hunk count mismatch in {rel}: "
                    f"old {seen_old}/{old_count}, new {seen_new}/{new_count}"
                )

        out.extend(orig[src_pos:])
        target.write_text("".join(out), encoding="utf-8")
        py_compile.compile(str(target), doraise=True)
        touched.append(target)
    return touched


def main() -> None:
    site_packages = pathlib.Path(litellm.__file__).resolve().parent.parent
    patch_dir = pathlib.Path(sys.argv[1])
    patches = sorted(patch_dir.glob("*.patch"))
    if not patches:
        raise RuntimeError(f"no .patch files found in {patch_dir}")
    for patch_path in patches:
        touched = apply_patch(site_packages, patch_path)
        print(f"applied {patch_path.name}: {', '.join(str(p.relative_to(site_packages)) for p in touched)}")


if __name__ == "__main__":
    main()
