# BrisMaster 0.7.0.5

## Un lag che nasconde la tua risposta non scambia più la carta pescata con quella giocata

- Se apriva l'avversario e un lag del sito nascondeva la tua risposta, quando lo schermo tornava la presa era già chiusa e in mano c'era la carta pescata. Se la pescata era dello stesso seme della carta giocata e finiva nello stesso posto della mano (succede spesso: una presa su quattro circa), l'app la prendeva per la carta giocata "letta male". La presa restava aperta, la partita si ricostruiva dallo storico in modo sbagliato e da lì in poi metà delle giocate, i punti e le carte uscite erano sbagliati.
- Ora l'app tiene conto che la carta dell'avversario non c'è più e dalla tua parte del tavolo non c'è niente: la presa si è chiusa, quindi hai risposto per forza con l'unica carta sparita dalla mano, e la carta nuova è davvero la pescata.

## Risultati di verifica

Banco dei lag: quattro partite complete (due in più delle release precedenti), un lag per partita su ogni presa (apertura, risposta, risposta più pescata), con lo schermo fermo o le catture saltate, carta visibile per un solo fotogramma o per nessuno (800 partite).

- Partite intatte (40 giocate, punti, carte uscite e consiglio giusti): 752 su 800 (94,0%) → 763 su 800 (95,4%).
- Giocate registrate giuste: 31781 su 32000 (99,32%) → 31883 su 32000 (99,63%); giocate sicure ma sbagliate 82 → 59.
- Sulle due partite usate finora: partite intatte 375 su 400 (93,75%) → 380 su 400 (95,0%); giocate giuste 15827 → 15914 su 16000 (98,92% → 99,46%).
- Undici partite del banco diventano intatte, una dodicesima migliora (da 32 a 37 giocate giuste), nessuna peggiora.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
