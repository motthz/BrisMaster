#!/usr/bin/env python3
"""Fase 5: stato dell'imbuto per il cruscotto (fase5.json). Uso: fase5_stato.py CARTELLA_FASE5 DOC_IDEE OUT"""
import json, re, sys, datetime
from pathlib import Path

RANGE = {500: 1.20, 5000: 0.38, 50000: 0.13}
d, doc, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
descr = {m.group(1): m.group(2) for m in re.finditer(r"^\| ([BSM]\d+) \| (.*?) \| [KURA] \|$", doc.read_text(), re.M)}
descr["BASE"] = "Massima (riferimento contro il bot umano)"


def leggi(p):
    if not p.exists():
        return None
    m = re.search(r"Punteggio \(pareggio = ½\): ([0-9.]+)%", p.read_text())
    return float(m.group(1)) if m else None


rows, riep = [], []
for mazzi in (500, 5000, 50000):
    coda = d / f"coda_{mazzi}.txt"
    if not coda.exists():
        continue
    ids = [l.split("|")[0] for l in coda.read_text().splitlines() if l.strip()]
    ris = d / "ris" / str(mazzi)
    base = leggi(ris / "BASE_umano.txt")
    r = RANGE[mazzi]
    finite = passano = 0
    primo_aperto = True
    for i in ids:
        vm = 50.0 if i == "BASE" else leggi(ris / f"{i}_massima.txt")
        vu = leggi(ris / f"{i}_umano.txt")
        voto = lambda v, rif: None if v is None or rif is None else (1 if v > rif + r else -1 if v < rif - r else 0)
        a, b = (0 if i == "BASE" else voto(vm, 50.0)), voto(vu, base)
        if vm is not None and vu is not None:
            stato = "fatto"
            finite += i != "BASE"
            tot = None if a is None or b is None else a + b
            passano += i != "BASE" and tot is not None and tot > 0
        elif primo_aperto:
            stato, tot, primo_aperto = "in corso", None, False
        else:
            continue
        rows.append({"stadio": f"{2 * mazzi:,}".replace(",", "."), "idea": i, "descrizione": descr.get(i, ""),
                     "massima": vm, "umano": vu, "voto_massima": a, "voto_umano": b,
                     "punteggio": None if i == "BASE" else tot, "stato": stato})
    riep.append({"stadio": f"{2 * mazzi:,}".replace(",", "."), "idee": len(ids) - ("BASE" in ids), "finite": finite, "passano": passano, "rif_umano": base})
ora = datetime.datetime.now(datetime.timezone(datetime.timedelta(hours=1))).strftime("%d/%m/%Y %H:%M")
out.write_text(json.dumps({"rows": rows, "meta": [{"label": "Aggiornato", "value": ora}, {"label": "Idee", "value": str(riep[0]["idee"])}]}, ensure_ascii=False))
print(riep)
