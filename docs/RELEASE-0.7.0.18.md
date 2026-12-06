# BrisMaster 0.7.0.18

## App avviata con la presa già in tavola: ogni carta resta al giocatore giusto

- Capita spesso di aprire BrisMaster (o premere "Avvia") mentre sul sito ci sono ancora in tavola le due carte della presa appena giocata. In quel momento in mano si vedono due carte e l'app suppone di aver aperto io: deve capire quale delle due carte in tavola è la mia. Le due carte compaiono insieme, quindi l'ordine non dice niente, e l'app prendeva quella letta con più sicurezza, che metà delle volte era la carta dell'avversario.
- Così la carta dell'avversario finiva nella mia mano e la mia a lui. Le due giocate della prima presa vista erano registrate al giocatore sbagliato e, finché la carta in più non spariva, l'app aveva in mano una carta che non avevo: a volte aspettava la mossa dell'avversario quando toccava a me. Se succedeva alla prima presa della partita, il consiglio era sbagliato per tutta la partita, fino alle ultime prese.
- Ora, quando le due carte compaiono insieme, la mia è quella dalla mia parte del tavolo.

## Risultati di verifica

Banco nuovo dell'avvio con le due carte già in tavola (prese 1-17, 8 partite, 136 avvii):

- Partite seguite: 72 su 136 (52,9%) → 128 su 136 (94,1%).
- Giocate viste registrate giuste: 3016 su 3128 (96,4%) → 3072 su 3128 (98,2%).
- Avvio alla prima presa: consigli sbagliati 31 su 152 turni → 0 (quelli nelle ultime tre prese 4 → 0).
- Nessuna partita peggiora.

Banco dell'app avviata tardi (168 avvii): partite seguite 125 su 168 (74,4%) → 144 su 168 (85,7%), giocate viste giuste 3485 → 3504 su 3640 (95,7% → 96,3%), sicure sbagliate 0. Prima presa, rivincite e finestra coperta: identici.

Confronto del riconoscimento sui 61 casi: nessun peggioramento.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
