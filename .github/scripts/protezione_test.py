"""Blocca le pull request che indeboliscono il banco di prova.

Regole (valgono per ogni PR; un umano può sbloccare con l'etichetta
`modifica-test-approvata`):
- file bloccati: non si possono toccare (strumentazione del confronto, workflow);
- cartelle di dati di prova: si possono aggiungere file nuovi, non cambiare o togliere quelli esistenti;
- file di soli test e blocchi `#[cfg(test)] mod ... { }` nel Rust: si possono solo aggiungere righe.
"""
import difflib
import re
import subprocess
import sys

LOCKED_PREFIXES = (
    ".github/",
    "scripts/audit-brisco/",
)
ADD_ONLY_DIRS = ("crates/app/testdata/",)
TEST_ONLY_FILES = {
    "crates/app/src/assistant/session_replay.rs",
    "crates/app/src/vision/low_resolution_tests.rs",
    "crates/app/src/vision/synth.rs",
}


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout


def show(rev, path):
    try:
        return git("show", f"{rev}:{path}").splitlines()
    except subprocess.CalledProcessError:
        return None


def test_regions(lines):
    """Indici (0-based) delle righe dentro `#[cfg(test)] mod nome { ... }`."""
    inside = set()
    i = 0
    while i < len(lines):
        if lines[i].strip() == "#[cfg(test)]":
            j = i + 1
            while j < len(lines) and (not lines[j].strip() or lines[j].strip().startswith("#[")):
                j += 1
            if j < len(lines) and re.match(r"\s*(pub(\([^)]*\))?\s+)?mod\s+\w+\s*\{", lines[j]):
                depth = 0
                k = j
                while k < len(lines):
                    code = re.sub(r'"(\\.|[^"\\])*"', '""', lines[k]).split("//")[0]
                    code = re.sub(r"'(\\.|[^'\\])'", "''", code)
                    depth += code.count("{") - code.count("}")
                    inside.add(k)
                    if depth <= 0 and k > j or depth <= 0 and "}" in code:
                        break
                    k += 1
                inside.update(range(i, j))
                i = k
        i += 1
    return inside


def removed_lines(base, head, protected):
    bad = []
    for tag, b1, b2, _, _ in difflib.SequenceMatcher(None, base, head, autojunk=False).get_opcodes():
        if tag in ("replace", "delete"):
            bad += [n + 1 for n in range(b1, b2) if n in protected]
    return bad


def main(base_ref, head_ref):
    merge_base = git("merge-base", base_ref, head_ref).strip()
    changes = [line.split("\t") for line in git("diff", "--name-status", "-M", merge_base, head_ref).splitlines()]
    problems = []
    for change in changes:
        status, paths = change[0], change[1:]
        old = paths[0]
        if status.startswith("R"):
            problems.append(f"{old}: rinominato in {paths[1]}")
            continue
        if old.startswith(LOCKED_PREFIXES):
            problems.append(f"{old}: file bloccato ({status})")
        elif old.startswith(ADD_ONLY_DIRS) and status != "A":
            problems.append(f"{old}: i dati di prova esistenti non si cambiano ({status})")
        elif old.endswith(".rs") and status != "A":
            base = show(merge_base, old) or []
            head = show(head_ref, old) or []
            protected = set(range(len(base))) if old in TEST_ONLY_FILES else test_regions(base)
            bad = removed_lines(base, head, protected)
            if bad:
                problems.append(f"{old}: righe di test cambiate o tolte ({', '.join(map(str, bad[:10]))}{'...' if len(bad) > 10 else ''})")
    if problems:
        print("La PR modifica il banco di prova. Serve l'etichetta `modifica-test-approvata` messa da un umano.")
        print("\n".join(f"- {p}" for p in problems))
        return 1
    print(f"Banco di prova intatto ({len(changes)} file cambiati).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1], sys.argv[2]))
