"""Confronta replay Briscola appaiati per carta, presa e turno."""
import argparse
import json
from pathlib import Path
import re


WINDOW = re.compile(r"seed=(\d+) scenario=(\w+) punti_veri=(\[[^]]+\]) (\{.*\})")
CAPTURE = re.compile(r"RESULT (\d+) (\[[^]]+\]) (\{.*\})")


def load_cases(directory):
    cases = {}
    files = sorted(directory.glob("*.log"))
    if not files:
        raise ValueError(f"{directory}: nessun log")
    for path in files:
        lines = path.read_text(encoding="utf-8-sig").splitlines()
        if not any(re.match(r"^test result: ok\. [1-9]\d* passed; 0 failed;", line) for line in lines):
            raise ValueError(f"{path}: replay incompleto o fallito")
        parsed = 0
        for line in lines:
            line = re.sub(r"^test \S+ \.\.\. ", "", line)
            if row := WINDOW.fullmatch(line.strip()):
                seed, scenario, points, report = row.groups()
            elif row := CAPTURE.fullmatch(line.strip()):
                seed, points, report = row.groups()
                scenario = "CaptureLoss"
            else:
                continue
            key = path.stem, scenario, int(seed)
            if key in cases:
                raise ValueError(f"{path}: caso duplicato {key}")
            cases[key] = json.loads(points), json.loads(report)
            parsed += 1
        if not parsed:
            raise ValueError(f"{path}: nessun risultato individuale")
    return cases


def index(rows, size, key, label):
    result = {key(row): row for row in rows}
    if len(rows) != size or len(result) != size:
        raise ValueError(f"{label}: risultati mancanti o duplicati")
    return result


def compare_case(before, after):
    truth, old = before
    new_truth, new = after
    if truth != new_truth:
        raise ValueError("punteggio atteso diverso")
    losses = []
    for metric in ("duplicate_events", "wrong_identified", "missing", "wrong",
                   "longest_unavailable_turns", "ready_with_wrong_position"):
        if new[metric] > old[metric]:
            losses.append(f"{metric} {old[metric]} → {new[metric]}")
    if new["tricks"] < old["tricks"]:
        losses.append(f"prese {old['tricks']} → {new['tricks']}")
    for player, expected in enumerate(truth):
        old_error = abs(old["points"][player] - expected)
        new_error = abs(new["points"][player] - expected)
        if new_error > old_error:
            losses.append(f"scarto punti giocatore {player}: {old_error} → {new_error}")

    old_plays = index(old["plays"], 40, lambda row: tuple(row[:2]), "giocate base")
    new_plays = index(new["plays"], 40, lambda row: tuple(row[:2]), "giocate candidata")
    if old_plays.keys() != new_plays.keys():
        raise ValueError("giocate attese diverse")
    for key, (_, _, old_status) in old_plays.items():
        new_status = new_plays[key][2]
        if (old_status == "correct" and new_status != "correct"
                or old_status != "wrong" and new_status == "wrong"):
            losses.append(f"giocata {key}: {old_status} → {new_status}")

    first_reads = lambda report: index(report["first_reads"], report["first_visible"],
                                       lambda row: (row["trick"], row["player"]), "prime letture")
    old_reads, new_reads = first_reads(old), first_reads(new)
    if old_reads.keys() != new_reads.keys():
        raise ValueError("prime apparizioni diverse")
    for key, old_read in old_reads.items():
        for metric in ("face", "role", "registered", "confirmed"):
            if old_read[metric] and not new_reads[key][metric]:
                losses.append(f"prima lettura {key}: perso {metric}")

    if len(old["checkpoints"]) != 20 or len(new["checkpoints"]) != 20:
        raise ValueError("servono 20 checkpoint per partita")
    for turn, (previous, current) in enumerate(zip(old["checkpoints"], new["checkpoints"]), 1):
        if previous["ms"] != current["ms"]:
            raise ValueError(f"timestamp cambiato al turno {turn}")
        if any(previous[metric] is True and current[metric] is not True
               for metric in ("position_correct", "complete_position_correct")):
            losses.append(f"turno {turn}: posizione corretta persa")
        old_status, new_status = previous["status"], current["status"]
        if old_status == "ready" and new_status != "ready":
            losses.append(f"turno {turn}: consiglio {old_status} → {new_status}")
        if old_status != "wrong" and (new_status == "wrong"
                or new_status == "ready" and current["complete_position_correct"] is False
                and (old_status != "ready" or previous["complete_position_correct"] is not False)):
            losses.append(f"turno {turn}: nuovo consiglio su posizione errata")
    return losses


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    try:
        baseline, candidate = load_cases(args.baseline), load_cases(args.candidate)
        if baseline.keys() != candidate.keys():
            raise ValueError(f"casi mancanti: {sorted(baseline.keys() - candidate.keys())}, "
                             f"casi aggiunti: {sorted(candidate.keys() - baseline.keys())}")
        regressions = 0
        for key in sorted(baseline):
            for loss in compare_case(baseline[key], candidate[key]):
                print("PEGGIORA", *key, loss)
                regressions += 1
        print(f"{len(baseline)} casi appaiati, {regressions} regressioni")
        return int(regressions > 0)
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    raise SystemExit(main())
