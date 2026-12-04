# BrisMaster 0.7.0.10

## App aperta a partita già cominciata: la partita arriva in fondo e le giocate sono giuste

- Capita spesso di aprire BrisMaster (o di premere Avvia) quando la partita sul sito è già partita. L'app non può sapere quante prese si sono giocate prima, quindi crede di essere alla presa 1 e che il mazzo sia ancora pieno. Fino alla 0.7.0.9, quando il mazzo finiva davvero l'app restava ad aspettare una pescata che non arrivava più: si bloccava proprio nelle ultime tre prese, quelle dove il consiglio conta di più, e tutte le giocate viste restavano registrate con il numero di presa sbagliato.
- Ora l'app riconosce il mazzo finito in tutti i modi in cui si vede sullo schermo: la briscola scoperta che compare nella tua mano, la presa dopo che comincia senza nessuna pescata (la briscola l'ha presa l'avversario), l'avversario che gioca la briscola. Da lì sa che le prese fatte sono 17, conta quelle che non ha visto all'inizio della partita, rinumera le giocate viste e segue la partita fino in fondo. Il consiglio sa che alcune carte sono uscite senza essere viste (punti e carte uscite di quelle prese restano ignoti).

## Risultati di verifica

Banco nuovo dell'avvio a partita già cominciata: 8 partite, l'app comincia a guardare alla presa 2, 4, 7, 10, 13, 16 o 18, con il tavolo vuoto, con l'apertura in tavola o con le due carte in tavola (168 partite).

- Giocate viste registrate giuste: 36 su 3640 (1,0%) → 3485 su 3640 (95,7%).
- Giocate registrate sicure ma sbagliate: 2697 → 0.
- Partite che arrivano in fondo (20 prese): 9 su 168 (5,4%) → 144 su 168 (85,7%). Le 24 che restano sono gli avvii alla presa 18, a mazzo già finito, dove l'app non vede la briscola e chiede di scriverla.
- Partite seguite (giocate viste giuste, nessuna sicura sbagliata, 20 prese e consiglio giusto a mazzo finito): 0 su 168 → 64 su 168 (0% → 38,1%).

La stessa correzione aiuta anche quando il mazzo finisce mentre la finestra del gioco è coperta o mentre si passa a una partita nuova:

- Banco della finestra coperta o ridimensionata (220 partite): partite seguite 166 → 170 (75,5% → 77,3%), giocate viste giuste 7681 → 7785 su 8480 (90,6% → 91,8%); nessuna partita peggiora.
- Banco delle rivincite (168 coppie di partite): giocate giuste nella partita nuova 6677 → 6707 su 6720 (99,4% → 99,8%), sicure sbagliate 23 → 0.
- Banco dei lag (800 partite) e banco della prima presa (80 partite): identici, riga per riga.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
