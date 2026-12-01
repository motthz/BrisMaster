"""Blocca una candidata se manca un caso protetto o se un caso peggiora."""
import argparse
from pathlib import Path
import re
import sys

from compare_appearance_games import read_rows
from compare_session_games import compare_case, load_cases
from run_recognition_matrix import APPEARANCE, RESERVE, SESSIONS


def reserve_cases(path):
    lines = path.read_text(encoding="utf-8-sig").splitlines()
    if not any(re.match(r"^test result: ok\. [1-9]\d* passed; 0 failed;", line) for line in lines):
        raise ValueError(f"{path}: prova di riserva incompleta o fallita")
    cases = {}
    for line in lines:
        line = re.sub(r"^test \S+ \.\.\. ", "", line)
        if result := re.fullmatch(r"(riserva-[\w-]+); seed=(\d+); Ok\(\(20, (\d+)\)\); [\d.]+s", line):
            name, seed, confirmations = result.groups()
            key = name, int(seed)
            if key in cases:
                raise ValueError(f"{path}: caso di riserva duplicato")
            cases[key] = int(confirmations)
    if len(cases) != 4:
        raise ValueError(f"{path}: attesi 4 esiti di riserva, trovati {len(cases)}")
    return cases


def directories(root):
    for group, matrix in (("appearance", APPEARANCE), ("sessions", SESSIONS), ("reserve", RESERVE)):
        folder = root / group
        actual = {file.stem for file in folder.glob("*.log")}
        if actual != matrix.keys():
            raise ValueError(f"{folder}: log mancanti {sorted(matrix.keys() - actual)}, "
                             f"aggiunti {sorted(actual - matrix.keys())}")
    return (
        read_rows(root / "appearance"),
        load_cases(root / "sessions"),
        reserve_cases(root / "reserve/01-riserva.log"),
    )


def main():
    # Su Windows la console non è UTF-8: le frecce nei messaggi interrompevano il controllo.
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    try:
        baseline, candidate = directories(args.baseline), directories(args.candidate)
        regressions = 0
        for kind, count, base, current in zip(("aspetto", "sessioni", "riserva"), (24, 33, 4), baseline, candidate):
            if len(base) != count or base.keys() != current.keys():
                raise ValueError(f"{kind}: attesi {count} casi appaiati, trovati {len(base)} e {len(current)}")
            for case, before in sorted(base.items()):
                after = current[case]
                if kind == "sessioni":
                    losses = compare_case(before, after)
                elif kind == "riserva":
                    losses = [f"interventi {before} → {after}"] if after > before else []
                else:
                    losses = []
                    for metric, old in before.items():
                        new = after.get(metric)
                        if (metric not in after or old is not None and
                                (new is None or new > old or metric == "attese" and new != old)):
                            losses.append(f"{metric} {old} → {new}")
                for loss in losses:
                    print("PEGGIORA", kind, *case, loss)
                regressions += len(losses)
            print(f"{kind}: {count} casi appaiati")
        print(f"{regressions} regressioni")
        return int(regressions != 0)
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    raise SystemExit(main())
