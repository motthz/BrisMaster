"""Esegue le matrici storiche e i nuovi scenari con lo stesso binario di test."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import subprocess


APPEARANCE = {
    "01-mobile-zone": ("siti_possibili", "SITO=app-mobile SITI_MAZZI=app0,app3 SITI_SEMI=2 BRIS_TEST_ZONE=1"),
    "02-chiaro-zone": ("siti_possibili", "SITO=tavolo-chiaro SITI_MAZZI=app2 SITI_SEMI=2 BRIS_TEST_ZONE=1"),
    "03-affiancate-zone": ("tavoli_varianti", "VARIANTE=affiancate VARIANTI_SEMI=2 BRIS_TEST_ZONE=1"),
    "04-normale": ("tavoli_varianti", "VARIANTE=normale VARIANTI_SEMI=2"),
    "05-briscola-in-piedi": ("tavoli_varianti", "VARIANTE=briscola-in-piedi VARIANTI_SEMI=2"),
    "06-scuro": ("siti_possibili", "SITO=tavolo-scuro SITI_MAZZI=app2 SITI_SEMI=2"),
    "07-chiaro": ("siti_possibili", "SITO=tavolo-chiaro SITI_MAZZI=app0,app2 SITI_SEMI=3"),
    "08-dorsi-blu": ("siti_possibili", "SITO=dorsi-blu SITI_MAZZI=app1 SITI_SEMI=2"),
    "09-legno-piccole": ("siti_possibili", "SITO=legno-piccole SITI_MAZZI=app2 SITI_SEMI=2"),
}
WINDOW_TEST = "window_changes_during_whole_games"
SESSIONS = {
    "01-release-624": (WINDOW_TEST, ""),
    "02-holdout-stable": (WINDOW_TEST, "BRIS_WINDOW_HOLDOUT=1 BRIS_STRESS_WINDOW=Stable"),
    "03-holdout-loss": (WINDOW_TEST, "BRIS_WINDOW_HOLDOUT=1 BRIS_STRESS_WINDOW=CaptureLoss"),
    "04-release-625": ("fresh_capture_loss", ""),
    "05-new-loss": (WINDOW_TEST, "BRIS_WINDOW_SEED=621049 BRIS_STRESS_WINDOW=CaptureLoss"),
    "06-new-interrupted": (WINDOW_TEST, "BRIS_WINDOW_SEED=321107 BRIS_STRESS_WINDOW=Interrupted"),
    "07-new-tiny": (WINDOW_TEST, "BRIS_WINDOW_SEED=857913 BRIS_STRESS_WINDOW=TinyTableWithChrome"),
}
RESERVE = {"01-riserva": ("briscola_extreme_games", "BRIS_STRESS_VALIDAZIONE=1 BRIS_STRESS_SEED=113470")}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--jobs", type=int, default=2)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    env = {key: value for key, value in os.environ.items()
           if not key.startswith(("BRIS_", "SITI_", "VARIANTI_", "SENZA_"))
           and key not in {"SITO", "VARIANTE"}}
    env.update(BRIS_SENZA_INTERVENTI="1", BRIS_TEST_MISURA_RUOLI="1")

    def run(job):
        path, test, flags = job
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("w", encoding="utf-8") as log:
            result = subprocess.run(
                [str(binary), test, "--ignored", "--nocapture"],
                stdout=log, stderr=subprocess.STDOUT,
                env={**env, **dict(flag.split("=", 1) for flag in flags.split())},
                check=False,
            )
        print(f"{result.returncode} {path}", flush=True)
        return result.returncode

    jobs = [(args.output / group / f"{name}.log", test, flags)
            for group, matrix in (("appearance", APPEARANCE), ("sessions", SESSIONS), ("reserve", RESERVE))
            for name, (test, flags) in matrix.items()]
    with ThreadPoolExecutor(max_workers=args.jobs) as executor:
        return int(any(list(executor.map(run, jobs))))


if __name__ == "__main__":
    raise SystemExit(main())
