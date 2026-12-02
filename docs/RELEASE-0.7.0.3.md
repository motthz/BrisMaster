# BrisMaster 0.7.0.3

## Una presa intera persa per un lag non scambia più le giocate

- Se il sito ha un lag più lungo mentre si chiude una presa, l'app può non vedere né la seconda carta né il tavolo vuoto con la pescata: quando lo schermo torna, la presa dopo è già aperta. In questo caso l'app scambiava le giocate di due prese e da lì storico, punti, carte uscite e consiglio partivano sbagliati.
- **Aprivi tu e non hai visto la risposta né la pescata:** la carta che vedi di nuovo dalla tua parte del tavolo è quella appena pescata e già giocata. Prima diventava la risposta dell'avversario; ora l'app capisce che la presa è chiusa, segna la risposta come non vista, registra giusta la tua apertura e a fine partita ricava dalle carte rimaste la carta mancante.
- **Apriva l'avversario e non hai visto la tua risposta né la pescata:** se in tavola c'è già un'altra tua carta da sola, quella è l'apertura della presa dopo. Prima diventava la tua risposta e la risposta vera finiva nella presa dopo; ora la risposta è l'altra carta sparita dalla mano senza mai vedersi in tavola, l'unica possibile.

## Risultati di verifica

Banco dei lag: due partite complete, un lag per partita su ogni presa (apertura, risposta, risposta più pescata), con lo schermo fermo o le catture saltate, carta visibile per un solo fotogramma o per nessuno (400 partite).

- Risposta e pescata mai viste con le catture saltate (il caso più grave): partite con lo storico giusto 17 su 40 (42,5%) → 25 su 40 (62,5%); giocate registrate giuste 1446 su 1600 (90,4%) → 1475 su 1600 (92,2%).
- Tutte le partite con un lag: storico giusto (40 giocate, punti e carte uscite) 367 su 400 (91,75%) → 375 su 400 (93,75%); giocate registrate giuste 15778 su 16000 (98,61%) → 15807 su 16000 (98,79%); giocate sicure ma sbagliate 83 → 75.
- Nessuna partita del banco peggiora. Confronto appaiato con la 0.7.0.2 (61 casi): nessuna regressione.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
