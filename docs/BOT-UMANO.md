# Bot umano (fase 3 di Massima 2.0)

Il bot umano gioca come le persone vere. È stimato **solo** sulle partite vere raccolte dal
sito di Motthz (raccolta chiusa il 28/11/2026): 100 partite, 12 persone (browser),
1.900 decisioni con più di una carta in mano. Serve da avversario nei test delle fasi 4 e 5:
il riferimento è la percentuale di Massima contro il bot umano.

## Come funziona

Per ogni carta della mano il bot calcola 20 caratteristiche semplici (`crates/core/src/umano.rs`):
la preferenza della rete di politica di Massima (log-probabilità, limitata a -8), briscola,
punti, forza, carico; quando risponde anche se prende, se taglia, se regala punti, i punti sul
tavolo; a mazzo finito la rete, la briscola e i punti pesano a parte; la carta più povera della
mano; la briscola a inizio partita. Il punteggio è la somma pesata e la carta si sceglie a caso
con probabilità softmax: come una persona, non gioca sempre la stessa carta nella stessa
situazione. Vede solo quello che vedrebbe una persona (`Observation`).

I pesi (`crates/core/nets/umano.txt`) sono stimati per massima verosimiglianza, con una
penalità che li tira verso la rete di politica pura:

```
cargo run --release -p briscola-lab --bin lab-bot-umano -- partite.csv --scrivi crates/core/nets/umano.txt
```

Nel simulatore è l'avversario `umano-vero`.

## Prova su persone mai viste

Ogni persona a turno è tolta dall'allenamento e il modello si misura sulle sue decisioni.

| Modello | Volte la verosimiglianza del caso | Carte indovinate |
|---|---|---|
| Carta a caso | 1,00 | 34,2% |
| Rete di politica pura (allenata su partite fra motori) | 0,96 | 55,9% |
| Rete con temperatura stimata | 1,22 | 55,9% |
| **Bot umano** (penalità 1) | **1,66** | **77,7%** |

Sulle decisioni di allenamento indovina il 78,7%: quasi uguale alle persone mai viste, quindi
con 20 pesi su 1.900 decisioni non c'è sovradattamento. La rete di politica pura spiega le
persone peggio del caso: è troppo sicura di scelte che le persone non fanno.

## Massima contro il bot umano

Stesso tavolo del sito: Massima con 20.000 iterazioni e deduzione (1.000 mani), il bot al
posto della persona, chi apre si alterna.

```
cargo run --release -p briscola-lab --bin lab-sfida-umano -- --partite 100000 --out CARTELLA --vere partite.csv
```

Le partite sono salvate a blocchi di 100 (rilanciato, riprende dai blocchi mancanti;
`--partite 0` stampa solo il riepilogo).

| Avversario di Massima | Partite | Massima vince (pari a metà) | Punti medi dell'avversario |
|---|---|---|---|
| Persone vere | 100 | 76,5% ± 8,3 | 51,7 |
| Bot umano | 10.800 | **77,1% ± 0,8** | 51,3 |

## Statistiche di gioco: persone vere e bot umano

Solo decisioni con più di una carta in mano. Per le persone l'intervallo al 95%.

| Misura | Persone | Bot |
|---|---|---|
| apre con una briscola | 20,8% ± 2,6 | 20,2% |
| apre con un carico (asso o tre non di briscola) | 9,7% ± 1,9 | 8,8% |
| apre con un liscio | 44,7% ± 3,2 | 45,0% |
| risponde e prende | 49,0% ± 3,1 | 46,6% |
| taglia con una briscola una carta non di briscola | 41,1% ± 4,1 | 40,3% |
| su un liscio, prende con una briscola | 27,3% ± 5,0 | 25,5% |
| su un carico, prende | 63,0% ± 9,1 | 63,4% |
| su un carico, prende con una briscola | 88,0% ± 7,4 | 85,2% |
| non prende e regala punti | 35,6% ± 4,2 | 35,2% |
| carica su una carta avversaria che non prende | 5,6% ± 1,8 | 6,4% |
| gioca asso o tre di briscola con il mazzo ancora pieno | 44,4% ± 10,8 | 51,6% |
| prende con la carta più povera possibile | 76,0% ± 4,9 | **69,0%** (fuori) |

11 misure su 12 sono dentro l'intervallo delle persone. L'unica fuori: quando prende, il bot
usa la carta più povera possibile un po' meno spesso delle persone (69% contro 76%).

## Limiti

- 12 persone, e un browser ha 35 partite su 100: il bot imita soprattutto queste persone.
- Un solo bot "medio": non riproduce le differenze fra una persona e l'altra.
- La percentuale delle persone vere ha un margine di ±8,3 punti: il bot è compatibile, ma
  100 partite non bastano per dire di più.
