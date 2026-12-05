# BrisMaster 0.7.0.13

## App avviata a partita già cominciata: il finale parte giusto anche quando l'ultima pescata va all'avversario

- Succede spesso di aprire BrisMaster (o premere Avvia) a partita già cominciata. Senza aver visto la distribuzione l'app non sa a che presa è e crede il mazzo ancora pieno. Fino alla 0.7.0.12 se ne accorgeva quando la briscola compariva in mano mia o quando una presa cominciava senza pescata; ma se l'ultima pescata, la briscola, toccava all'avversario, la mia mano non mostrava niente di diverso e alla presa 18, aperta da me, il consiglio partiva ancora dal mazzo pieno. Proprio nel finale, dove le carte dell'avversario si sanno tutte e il consiglio può essere esatto.
- Ora l'app tiene conto della briscola sotto il mazzo: se si era sempre letta bene e poi non c'è più per più di un secondo a inizio presa, con il tavolo vuoto e le tre carte in mano lette bene, il mazzo è finito e la briscola l'ha presa l'avversario. Il consiglio della presa 18 parte dalla posizione giusta (le prese non viste restano segnate come tali, il consiglio lo sa).

## Risultati di verifica

Banco dell'avvio a partita già cominciata: 8 partite, app avviata alle prese 2, 4, 7, 10, 13, 16 o 18, con il tavolo vuoto, con l'apertura o con le due carte in tavola (168 partite).

- Partite seguite (giocate viste giuste, nessuna sicura sbagliata, 20 prese, consiglio giusto a mazzo finito): 64 su 168 (38,1%) → 125 su 168 (74,4%).
- Consigli sbagliati a mazzo finito (prese 18-20): 72 → 0.
- Consigli sbagliati in tutto dopo l'avvio: 1256 su 1680 (74,8%) → 1184 su 1680 (70,5%).
- 61 partite migliorano, nessuna peggiora (confronto riga per riga).

Banco della finestra coperta o ridimensionata (220 partite): giocate viste giuste 8081 → 8097 su 8480 (95,3% → 95,5%), giocate sicure sbagliate 195 → 187, consigli sbagliati dopo il ritorno 163 → 155; 8 partite migliorano, nessuna peggiora.

Banco dei lag (800 partite): identico (778 intatte). Confronto del riconoscimento sui 61 casi contro la 0.7.0.12: nessun peggioramento.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
