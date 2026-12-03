# BrisMaster 0.7.0.4

## Briscola: il consiglio usa sempre la precisione Massima

- Nella Briscola non si sceglie più la precisione: il consiglio viene sempre dalla ricerca ad albero (ISMCTS) con 20.000 iterazioni, la rete che deduce le carte avversarie e tutti i core del PC, cioè la precisione più forte.
- Chi aveva salvato Veloce o Normale nelle impostazioni passa da solo a Massima, anche nella finestra compatta. Le impostazioni della Scopa e degli altri giochi non cambiano.

## Un lag che nasconde la presa vinta dall'avversario non fa più perdere giocate

- Se aprivi tu e un lag del sito nascondeva sia la risposta dell'avversario sia il tavolo vuoto con la pescata, quando lo schermo tornava l'avversario aveva già vinto e aperto la presa dopo. L'app restava ad aspettare la risposta e chiedeva di scriverla; intanto la partita andava avanti e, quando ripartiva da sola, mancavano quattro giocate e punti e carte uscite erano sbagliati.
- Ora l'app riconosce che la presa è chiusa (la tua carta non c'è più, in mano c'è la carta pescata, dalla parte dell'avversario c'è una carta nuova), segna la risposta come non vista, registra l'apertura dell'avversario nella presa giusta e a fine partita ricava dalle carte rimaste la carta mancante.

## Risultati di verifica

Banco dei lag: due partite complete, un lag per partita su ogni presa (apertura, risposta, risposta più pescata), con lo schermo fermo o le catture saltate, carta visibile per un solo fotogramma o per nessuno (400 partite).

- Risposta e pescata mai viste con le catture saltate: partite con lo storico giusto 25 su 40 (62,5%) → 30 su 40 (75,0%); giocate registrate giuste 1475 su 1600 (92,2%) → 1495 su 1600 (93,4%).
- Tutte le partite con un lag: storico giusto (40 giocate, punti e carte uscite) 375 su 400 (93,75%) → 380 su 400 (95,0%); partite intatte anche nel consiglio 370 → 375; giocate registrate giuste 15807 su 16000 (98,79%) → 15827 su 16000 (98,92%); giocate sicure ma sbagliate 75 → 74.
- Sei partite del banco migliorano, nessuna peggiora.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
