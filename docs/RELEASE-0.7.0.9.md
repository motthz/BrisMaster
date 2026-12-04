# BrisMaster 0.7.0.9

## Prima presa vista con le due carte già in tavola: punti e consiglio giusti

- Se l'app non vedeva l'apertura della prima presa (un lag del sito proprio all'inizio, o l'app che comincia a guardare un attimo dopo), la prima lettura del tavolo aveva già le due carte insieme e non si poteva sapere chi avesse aperto. L'app supponeva di aver aperto tu: quando non era vero e l'ordine cambiava chi vinceva la presa, da lì in poi credeva che toccasse a te aprire mentre apriva l'avversario. Le carte giocate si registravano comunque giuste, ma i punti restavano sbagliati per tutta la partita e quasi ogni consiglio (15-16 turni su 20) partiva da una posizione sbagliata.
- Ora, se all'inizio della presa 2 apre chi con l'ordine supposto non aveva vinto la prima, l'app capisce che l'ordine era al contrario: rigioca la partita dalla scelta di chi apre con la prima presa invertita e corregge punti, turno e consiglio. Lo fa solo se le due carte della prima presa erano comparse insieme e se chi apre non l'hai indicato tu.

## Risultati di verifica

Banco nuovo della prima presa vista tutta insieme: 40 partite, apertura della prima presa mai vista, con lo schermo fermo o con le catture saltate (80 partite).

- Partite intatte (giocate, punti e carte uscite giusti, consiglio sempre su una posizione giusta): 68 su 80 (85,0%) → 80 su 80 (100%).
- Turni con il consiglio calcolato su una posizione sbagliata: 188 su 1600 (11,8%) → 0 su 1600 (0%).
- Banco dei lag (quattro semi, 800 partite): partite intatte 765 → 767 (95,6% → 95,9%), giocate giuste invariate (31945 su 32000); nessuna partita peggiora.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
