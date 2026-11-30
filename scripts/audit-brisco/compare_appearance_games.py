"""Confronta i casi individuali di siti_possibili e tavoli_varianti."""
import argparse
from pathlib import Path
import re


ROW = re.compile(
    r"PARTITA (siti_possibili|tavoli_varianti) (.+) seed=(\d+) "
    r"completa=(true|false) conferme=(Some\(\d+\)|None) attribuzioni=(\d+) ritardi=(\d+)"
)


ROLES = re.compile(r"RUOLI seed=(\d+) corrette=(\d+) invertite=(\d+) attese=(\d+)")


FINAL_SCORE_ERROR = re.compile(
    r"(.+) seed=(\d+): FALLITA fine partita: (\d+) prese, "
    r"punti \[(\d+), (\d+)\] \(veri \[(\d+), (\d+)\]\), .*"
)


def read_rows(path):
    if path.is_dir():
        logs = sorted(path.glob("*.log"))
        if not logs:
            raise ValueError(f"{path}: nessun log della matrice")
        return {
            (log.name, *case): metrics
            for log in logs
            for case, metrics in read_log(log, require_success=True).items()
        }
    return read_log(path)


def read_log(path, require_success=False):
    rows = {}
    lines = path.read_text(encoding="utf-8-sig").splitlines()
    if require_success and not any(
        re.match(r"^test result: ok\. [1-9]\d* passed; 0 failed;", line) for line in lines
    ):
        raise ValueError(f"{path}: esecuzione del banco incompleta o fallita")
    roles = None
    key = None
    for line in lines:
        line = re.sub(r"^test \S+ \.\.\. ", "", line)
        line = line.strip()
        if key is not None and line.startswith(f"{key[1]} seed={key[2]}: FALLITA storico delle giocate"):
            rows[key].update(prese_mancanti=0, scarto_punti=0)
            continue
        if match := FINAL_SCORE_ERROR.fullmatch(line):
            name, seed, tricks, own, opp, true_own, true_opp = match.groups()
            if key is None or key[1:] != (name, int(seed)) or not rows[key]["fallita"]:
                raise ValueError(f"{path}: punteggio finale senza caso corrispondente")
            rows[key].update(
                prese_mancanti=20 - int(tricks),
                scarto_punti=abs(int(own) - int(true_own)) + abs(int(opp) - int(true_opp)),
            )
            continue
        if match := ROLES.fullmatch(line):
            roles = tuple(map(int, match.groups()))
            continue
        match = ROW.fullmatch(line)
        if not match:
            continue
        bank, name, seed, completed, confirmations, wrong, delayed = match.groups()
        key = bank, name, int(seed)
        if key in rows:
            raise ValueError(f"{path}: caso duplicato {key}")
        rows[key] = {
            "fallita": int(completed == "false"),
            "conferme": None if confirmations == "None" else int(confirmations[5:-1]),
            "attribuzioni": int(wrong),
            "ritardi": int(delayed),
        }
        if completed == "true":
            rows[key].update(prese_mancanti=0, scarto_punti=0)
        if roles is not None:
            role_seed, correct, reversed_roles, expected = roles
            if role_seed != int(seed) or correct + reversed_roles > expected:
                raise ValueError(f"{path}: misure dei ruoli incoerenti per {key}")
            rows[key].update(attese=expected, letture_errate=expected - correct, ruoli_invertiti=reversed_roles)
            roles = None
    if not rows:
        raise ValueError(f"{path}: nessun risultato individuale")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    if args.baseline.is_dir() != args.candidate.is_dir():
        parser.error("usa due file oppure due cartelle di log")
    try:
        baseline = read_rows(args.baseline)
        candidate = read_rows(args.candidate)
    except (OSError, ValueError) as error:
        parser.error(str(error))

    missing = baseline.keys() - candidate.keys()
    extra = candidate.keys() - baseline.keys()
    for case in sorted(missing):
        print("MANCANTE", *case)
    for case in sorted(extra):
        print("AGGIUNTO", *case)

    worse = better = 0
    for case in sorted(baseline.keys() & candidate.keys()):
        before, after = baseline[case], candidate[case]
        for metric, old in before.items():
            if metric not in after:
                print("METRICA MANCANTE", *case, metric)
                worse += 1
                continue
            new = after[metric]
            if old is None or new is None or old == new:
                continue
            regression = metric == "attese" or new > old
            worse += regression
            better += not regression
            print("PEGGIORA" if regression else "MIGLIORA", *case, metric, old, "->", new)

    print(f"{len(baseline)} casi di riferimento, {better} misure migliorate, {worse} peggiorate")
    return int(bool(missing or worse))


if __name__ == "__main__":
    raise SystemExit(main())
