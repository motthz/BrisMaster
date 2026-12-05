# BrisMaster 0.7.0.14

## La carta pescata che vola verso la mano non è più presa per una giocata

- Molti siti di briscola, a presa finita, fanno volare la carta pescata dal mazzo alla mano già scoperta. Per un attimo (una o due catture dello schermo) la carta nuova sta in mezzo al tavolo, lontana dalla mano. Fino alla 0.7.0.13, se l'app non l'aveva ancora vista arrivare in mano, poteva scambiarla per la pescata già giocata come apertura della presa dopo (il rimedio pensato per il lag che nasconde pescata e giocata): registrava una giocata sicura ma sbagliata e poi si fermava ad aspettare una carta dell'avversario, con le giocate, i punti e il consiglio sbagliati per il resto della partita.
- Ora l'app guarda dove si trova la carta nelle ultime due letture: una carta giocata resta ferma al suo posto, la pescata in volo si sposta. Se la carta si è mossa, l'app aspetta di vederla arrivare in mano e la conta come pescata.

## Risultati di verifica

Banco nuovo dei movimenti del sito: 8 partite intere, ognuna ripetuta con il mouse che solleva le carte della mano, le carte della presa che scivolano verso chi l'ha vinta, la pescata che vola verso la mano (veloce, normale e lenta) e la miniatura dell'ultima presa in un angolo (264 partite).

- Partite seguite (giocate giuste, nessuna sicura sbagliata, 20 prese, punti e consiglio giusti): 236 su 264 (89,4%) → 264 su 264 (100%).
- Con la pescata in volo: 20 su 48 (41,7%) → 48 su 48 (100%).
- Giocate giuste: 9982 su 10560 (94,5%) → 10560 su 10560 (100%); giocate sicure sbagliate 281 → 0.
- 28 partite migliorano, nessuna peggiora (confronto riga per riga). Mouse sulla mano, prese che scivolano e miniatura dell'ultima presa erano già lette bene e restano tali.

Banco dei lag e banco della finestra coperta o ridimensionata: identici alla 0.7.0.13. Confronto del riconoscimento sui 61 casi: nessun peggioramento.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
