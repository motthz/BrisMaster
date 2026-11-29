#!/usr/bin/env python3
"""Fase 5 di Massima 2.0: punteggio dell'imbuto.

Per ogni idea e ogni validatore (contro Massima, contro il bot umano) il risultato si
confronta con il riferimento: +1 se sopra il riferimento più il range della fase 1, -1 se
sotto il riferimento meno il range, 0 altrimenti. Riferimento contro Massima: 50%;
contro il bot umano: Massima stessa contro il bot umano sugli stessi mazzi (riga BASE).
Passa allo stadio dopo chi ha punteggio > 0.

Uso: fase5_punteggio.py CARTELLA_RIS MAZZI [--json FILE]
"""
import json, re, sys
from pathlib import Path

RANGE = {500: 1.20, 5000: 0.38, 50000: 0.13}  # mazzi in duplicato -> partite 1k/10k/100k


def leggi(p):
    t = p.read_text()
    m = re.search(r"Punteggio \(pareggio = ½\): ([0-9.]+)%", t)
    return float(m.group(1)) if m else None


def main():
    d = Path(sys.argv[1]) / sys.argv[2]
    mazzi = int(sys.argv[2])
    r = RANGE[mazzi]
    base_p = d / "BASE_umano.txt"
    base = leggi(base_p) if base_p.exists() else None
    idee = sorted({p.name.rsplit("_", 1)[0] for p in d.glob("*.txt")} - {"BASE"},
                  key=lambda x: ("BSM".index(x[0]), int(x[1:])))
    righe = []
    for i in idee:
        vm = leggi(d / f"{i}_massima.txt") if (d / f"{i}_massima.txt").exists() else None
        vu = leggi(d / f"{i}_umano.txt") if (d / f"{i}_umano.txt").exists() else None
        def voto(v, rif):
            if v is None or rif is None:
                return None
            return 1 if v > rif + r else -1 if v < rif - r else 0
        a, b = voto(vm, 50.0), voto(vu, base)
        tot = None if a is None or b is None else a + b
        righe.append({"idea": i, "massima": vm, "umano": vu, "voto_massima": a, "voto_umano": b,
                      "punteggio": tot, "passa": None if tot is None else tot > 0})
    out = {"mazzi": mazzi, "partite": 2 * mazzi, "range": r, "rif_umano": base, "righe": righe}
    if "--json" in sys.argv:
        Path(sys.argv[sys.argv.index("--json") + 1]).write_text(json.dumps(out, ensure_ascii=False))
    finite = [x for x in righe if x["punteggio"] is not None]
    print(f"{len(finite)} idee finite su {len(righe)}; passano {sum(x['passa'] for x in finite)}; riferimento umano {base}")
    for x in sorted(finite, key=lambda x: -(x["punteggio"] * 100 + (x["massima"] or 0))):
        print(f"{x['idea']:5} {x['massima']:6.2f} {x['umano']:6.2f}  {x['voto_massima']:+d} {x['voto_umano']:+d} = {x['punteggio']:+d}")


if __name__ == "__main__":
    main()
