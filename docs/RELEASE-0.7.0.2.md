# BrisMaster 0.7.0.2

## Una risposta persa per un lag non sposta più lo storico

- Se il sito ha un piccolo lag proprio mentre l'avversario risponde alla tua carta, la sua carta può non arrivare mai sullo schermo. Se vincevi la presa e aprivi subito la presa dopo con la carta appena pescata, l'app prendeva la risposta della presa dopo per quella mancante: da lì storico, punti e carte uscite slittavano di una presa e il consiglio partiva da una partita sbagliata.
- Ora l'app si accorge che la presa si è chiusa (la carta nuova in tavola dalla tua parte è quella pescata), segna la risposta come non vista, registra giusta la tua apertura e prosegue. Nel frattempo il consiglio avvisa che una carta dell'avversario non è nota; a fine partita la carta mancante si ricava dalle carte rimaste e i punti tornano giusti.
- Una carta che hai pescato e poi giocato non può più sparire da un recupero automatico: se una ricostruzione non la spiega, viene scartata.

## Risultati di verifica

Nuovo banco dei lag: due partite complete, un lag per partita su ogni presa (apertura, risposta, risposta più pescata), con lo schermo fermo o le catture saltate, carta visibile per un solo fotogramma o per nessuno (400 partite).

- Risposta avversaria mai vista: partite chiuse senza errori 66 su 80 (82,5%) → 72 su 80 (90,0%).
- Tutte le partite con un lag: 361 su 400 (90,25%) → 367 su 400 (91,75%); giocate registrate giuste 15749 su 16000 (98,43%) → 15778 su 16000 (98,61%); giocate sicure ma sbagliate 94 → 83.
- Carta visibile per un solo fotogramma: 160 su 160 già recuperate, invariato.
- Nessuna partita del banco peggiora. Confronto appaiato con la 0.7.0.1 (61 casi): nessuna regressione.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
