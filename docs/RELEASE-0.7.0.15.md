# BrisMaster 0.7.0.15

## Finestra coperta per una presa: le giocate dopo il ritorno restano nella presa giusta

- Chi gioca passa spesso a un'altra finestra mentre l'avversario pensa. Se intanto si gioca una presa intera in cui apro con la carta appena pescata, al ritorno la mano è quella di prima più una carta nuova: sembra una pescata normale e la presa nascosta non si vede. Fino alla 0.7.0.14 l'app restava indietro di una presa: tutte le giocate dopo il ritorno finivano nella presa precedente, lette con sicurezza, e il consiglio partiva da una posizione sbagliata.
- Se la presa nascosta l'ha vinta l'avversario, ora l'app se ne accorge subito: tocca a me aprire ma in tavola compare la sua carta. Conta la presa che non ha visto e registra la carta come sua apertura; la partita resta seguita fino in fondo.
- Se l'ho vinta io, dallo schermo non si può sapere finché il mazzo non finisce: quando finisce, l'app sposta le giocate viste dopo il tratto al buio al numero di presa giusto.

## Risultati di verifica

Banco della finestra coperta o ridimensionata (4 partite, 220 casi):

- Giocate viste registrate giuste: 8097 su 8480 (95,5%) → 8417 su 8480 (99,3%); giocate sicure sbagliate 187 → 22.
- Partite seguite fino in fondo con tutto giusto: 182 su 220 (82,7%) → 186 su 220 (84,5%).
- Turni con il consiglio sbagliato dopo il ritorno: 155 su 2176 → 111 su 2176.
- 16 partite migliorano, nessuna peggiora (confronto riga per riga).

Banchi dei lag (778 partite intatte su 800), dell'avvio a partita cominciata (125 seguite su 168) e dei movimenti del sito (132 su 132): identici alla 0.7.0.14. Confronto del riconoscimento sui 61 casi: nessun peggioramento.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
