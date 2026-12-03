# BrisMaster 0.7.0.7

## Rivincita e partita abbandonata: la partita nuova si riconosce subito

- Se abbandonavi una partita a metà (o il sito la chiudeva) e partiva subito una partita nuova, l'app se ne accorgeva solo se il tavolo vuoto con la briscola nuova restava fermo per più di due secondi. Quando l'avversario apriva subito, non succedeva: la partita nuova si attaccava allo storico di quella vecchia e da lì in poi giocate, punti, carte uscite e consiglio erano quasi tutti sbagliati, con il messaggio "Lo schermo non corrisponde alla partita inserita" fino a quando non premevi "Nuova partita".
- Succedeva anche quando nella mano nuova c'era la briscola della partita vecchia (l'app la prendeva per una lettura sbagliata e scartava tutta la mano) o una carta che avevi in mano nella partita vecchia.
- Ora una briscola diversa e tre carte in mano lette con sicurezza, almeno due nuove, fanno ricominciare la partita in meno di un secondo, senza premere niente. La rivincita dopo una partita finita si riconosceva già e non cambia.

## Risultati di verifica

Banco nuovo delle partite di fila: quattro semi, per ognuno la partita A finita del tutto oppure abbandonata dopo ogni presa (0-19) o con un'apertura in tavola (prese 1-20), poi la partita B completa con l'avversario che apre dopo poco più di un secondo (168 coppie di partite). Si misura solo la partita B.

- Partite B intatte (40 giocate, punti, carte uscite e consiglio giusti): 16 su 168 (9,5%) → 166 su 168 (98,8%).
- Giocate registrate giuste nella partita B: 925 su 6720 (13,8%) → 6677 su 6720 (99,4%); giocate sicure ma sbagliate 1400 → 23.
- Nessuna partita peggiora. Restano due casi (partita abbandonata a mazzo finito con un'apertura in tavola, e abbandonata prima della prima giocata con lo stesso primo di mano), da trattare nei prossimi cicli.
- Le partite singole (banco dei lag e tutti i test esistenti) non cambiano: il nuovo controllo scatta solo con una briscola diversa da quella della partita in corso.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
