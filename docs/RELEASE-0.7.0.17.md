# BrisMaster 0.7.0.17

## Lag nelle ultime prese: le giocate delle prese 19 e 20 non si scambiano più

- Quando il mazzo è finito non si pesca più, e fra una presa e l'altra il tavolo resta vuoto solo per un attimo. Se in quel momento il sito o il computer rallentano e l'app non riceve schermate per qualche secondo, la seconda carta della penultima presa e il tavolo vuoto non si vedono mai: la prima schermata che arriva mostra già l'ultima presa. Prima l'app prendeva la prima carta dell'ultima presa per la risposta della penultima, e le due giocate finivano scambiate, spesso con i punti finali sbagliati.
- Ora l'app tiene conto della pausa nelle schermate: se la carta della presa in corso non si è più vista dopo la pausa e al suo posto ne compare un'altra da sola, la presa si è chiusa durante il lag. La carta mancante si ricava dalle carte note (a mazzo finito si sanno tutte): la mia risposta è l'altra carta sparita dalla mano, quella dell'avversario è l'unica con cui la presa va a chi ha aperto la presa dopo.
- Dopo una pausa nelle schermate l'app non fa più la media della lettura nuova con quella di prima nello stesso posto: una carta diversa comparsa proprio dove c'era quella di prima veniva letta come la vecchia.

## Risultati di verifica

Banco dei lag nelle ultime prese (prese 17-20, 16 partite, 640 casi):

- Partite intatte: 600 su 640 (93,8%) → 611 su 640 (95,5%).
- Punti finali giusti: 613 su 640 (95,8%) → 623 su 640 (97,3%).
- Con risposta e tavolo vuoto nascosti alla presa 19: giocate e punti giusti in 3 partite su 16 (18,8%) → 16 su 16 (100%).
- Giocate registrate giuste: 25500 su 25600 (99,61%) → 25539 su 25600 (99,76%); sicure ma sbagliate 19 → 7.
- Nessuna partita peggiora.

Banco dei lag in qualunque presa: partite intatte 778 su 800 → 780 su 800, nessuna peggiora. Finestra coperta e app avviata tardi: identici.

Confronto del riconoscimento sui 61 casi: nessun peggioramento.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
