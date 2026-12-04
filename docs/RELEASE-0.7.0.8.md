# BrisMaster 0.7.0.8

## Finestra del gioco coperta per una presa: la partita non si perde più

- Se mentre giocavi passavi a un'altra finestra (o un'altra finestra copriva il sito) per il tempo di una presa intera, quando il tavolo tornava visibile l'app prendeva una delle carte nuove in mano per la pescata che aspettava e non contava la presa giocata intanto. Da lì in poi la carta dell'avversario finiva nella presa sbagliata, le prese dopo si registravano sbagliate (anche come sicure) e il consiglio partiva da una partita sbagliata finché l'app non si accorgeva dell'errore, a volte qualche presa dopo, a volte mai.
- Ora, quando dopo un tratto senza tavolo in mano manca una carta che avevi e le carte nuove sono più di quelle da pescare, l'app conta la presa che non ha visto (con la carta dell'avversario ignota, come già fa dopo un'interruzione) e riprende subito da quello che si vede.
- Le prese viste restano registrate come prima; le carte dell'avversario giocate mentre il tavolo era coperto restano ignote, come prima.

## Risultati di verifica

Banco nuovo della finestra coperta o ridimensionata: quattro semi, finestra coperta per 1-6 stati del tavolo (fino a due prese intere) dall'inizio delle prese 2, 5, 9, 13 e 17, finestra ridotta o ingrandita (0,6, 0,75, 1,3) e coperta poi tornata a un'altra grandezza (220 partite).

- Partite seguite fino in fondo (giocate viste tutte giuste, nessuna giocata sicura sbagliata, consiglio giusto dopo il ritorno): 99 su 220 (45,0%) → 166 su 220 (75,5%).
- Giocate viste registrate giuste: 6940 su 8480 (81,8%) → 7681 su 8480 (90,6%); giocate sicure ma sbagliate 680 → 344.
- Turni con il consiglio sbagliato dopo il ritorno del tavolo: 300 su 2176 (13,8%) → 163 su 2176 (7,5%).
- Nessuna partita che prima era seguita peggiora. Restano da sistemare le coperture di due prese intere: dalla mano non si capisce se le prese non viste sono una o due, e la numerazione delle prese resta spostata di una.
- La finestra solo ridotta o ingrandita era già seguita bene e non cambia.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
