# BrisMaster 0.7.0.11

## Lag nel finale: le ultime prese restano giuste anche se il sito si blocca un attimo

- Nelle ultime prese (dalla 17, l'ultima pescata, alla 20) il mazzo è finito, le carte dell'avversario si possono sapere tutte e il consiglio diventa esatto: è il momento della partita dove una giocata sbagliata pesa di più. Fino alla 0.7.0.10, se un lag del sito (schermo fermo o fotogrammi saltati) nascondeva una risposta proprio lì, l'app sbagliava spesso il finale.
- Risposta tua nascosta (apriva l'avversario): il tavolo vuoto si vedeva per un attimo e subito dopo aprivi la presa seguente con l'ultima carta. L'app prendeva quella carta per la risposta: due giocate scambiate e punti sbagliati. Ora la carta dell'avversario sparita dal tavolo, con la tua parte vuota, chiude subito la presa, come succede già prima che il mazzo finisca.
- Risposta dell'avversario nascosta (aprivi tu): dopo il tavolo vuoto l'avversario, che aveva vinto, apriva la presa seguente e l'app prendeva la sua apertura per la risposta, con sicurezza. Ora la carta comparsa dopo il tavolo vuoto apre la presa seguente e la risposta nascosta si ricava: a mazzo finito le carte dell'avversario sono note ed è l'unica con cui la presa è sua.
- Ultima pescata nascosta: se il lag copriva la risposta e la pescata della presa 17 e l'avversario apriva la 18, l'app chiedeva di scrivere la risposta e intanto perdeva le prese 17-19. Ora la briscola comparsa nella tua mano è la prova dell'ultima pescata: la presa 17 resta con la risposta ignota (ricostruita a fine partita) e la partita prosegue giusta.

## Risultati di verifica

Banco nuovo dei lag nel finale: 16 partite, un lag su ognuna delle prese 17-20 (apertura, risposta, risposta e tavolo vuoto; schermo fermo o catture saltate), 640 partite.

- Partite intatte (tutte le giocate giuste, punti giusti, consiglio sempre giusto): 558 su 640 (87,2%) → 600 su 640 (93,8%).
- Punti giusti a fine partita: 584 su 640 (91,3%) → 613 su 640 (95,8%).
- Giocate registrate giuste: 25400 su 25600 (99,22%) → 25500 su 25600 (99,61%).
- Giocate registrate sicure ma sbagliate: 46 → 19.
- Nessuna partita peggiora (confronto riga per riga).

Banchi esistenti:

- Banco dei lag (800 partite, lag su ogni presa): partite intatte 767 → 778 (95,9% → 97,3%), giocate giuste 31945 → 31970 su 32000, sicure sbagliate 12 → 5; nessuna partita peggiora.
- Banco della finestra coperta o ridimensionata (220 partite): partite seguite 170 su 220 invariate, giocate viste giuste 7743 → 7745 su 8480, sicure sbagliate 344 → 342.
- Banchi dell'avvio a partita già cominciata (168 partite), delle rivincite (168 coppie) e della prima presa (80 partite): identici.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
