# BrisMaster 0.7.0.6

## Un lag che nasconde la tua risposta e la pescata non rovina più il resto della partita

- Se apriva l'avversario e un lag del sito nascondeva sia la tua risposta sia la pescata, quando lo schermo tornava la presa dopo era già cominciata. Due casi facevano sbagliare quasi tutto il resto della partita:
  - avevi vinto tu e avevi già aperto la presa dopo con la carta appena pescata (mai vista in mano): l'app restava ad aspettare la risposta e poi ripartiva dallo storico sbagliando una presa;
  - aveva vinto l'avversario e aveva già aperto la presa dopo: la carta pescata, dello stesso seme di quella giocata, veniva presa per la carta giocata "letta male" e la mano si correggeva in modo sbagliato.
- In entrambi i casi da lì in poi storico, punti, carte uscite e consiglio erano sbagliati (8 e 13 giocate giuste su 40). Ora l'app riconosce che la presa si è chiusa: la tua risposta è l'unica carta sparita dalla mano e la carta nuova apre la presa dopo. La partita resta giusta.

## Risultati di verifica

Banco dei lag: quattro partite complete, un lag per partita su ogni presa (apertura, risposta, risposta più pescata), con lo schermo fermo o le catture saltate, carta visibile per un solo fotogramma o per nessuno (800 partite).

- Giocate registrate giuste: 31883 su 32000 (99,63%) → 31945 su 32000 (99,83%); giocate sicure ma sbagliate 59 → 12.
- Partite intatte (40 giocate, punti, carte uscite e consiglio giusti): 763 su 800 (95,4%) → 765 su 800 (95,6%).
- Le due partite peggiori del banco passano da 8/40 e 13/40 giocate giuste a 40/40; una terza passa da 37/40 a intatta. Nessuna partita peggiora.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
