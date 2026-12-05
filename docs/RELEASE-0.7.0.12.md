# BrisMaster 0.7.0.12

## Finestra coperta per due prese: l'app capisce quante prese si sono giocate mentre non guardava

- Capita di continuo: mentre l'avversario pensa si passa a un'altra finestra (la chat, il browser, un messaggio) e si torna dopo qualche secondo. Se nel frattempo si giocano due prese intere e una carta pescata viene giocata subito, quella carta non compare mai sullo schermo: quando il tavolo torna la mano ha una carta in meno e due nuove, proprio come dopo una presa sola. Fino alla 0.7.0.11 l'app riprendeva contando una presa sola: da lì tutte le giocate finivano nella presa sbagliata (registrate come sicure) e, alla fine del mazzo, l'app restava ad aspettare una pescata che non arrivava più e perdeva le ultime tre prese.
- Ora, quando il mazzo finisce (la briscola compare in una mano, o la presa dopo comincia senza pescata, o l'avversario gioca la briscola), l'app sa quante prese sono state giocate davvero: mette la presa che mancava nel tratto in cui il tavolo era coperto, sposta le giocate viste dopo al loro numero giusto e segue la partita fino in fondo. Le carte di quelle prese nascoste restano ignote (il consiglio lo sa).

## Risultati di verifica

Banco della finestra coperta o ridimensionata: 4 partite, tavolo coperto da un'altra finestra per 1-6 momenti di gioco (fino a due prese intere) in cinque punti della partita, finestra ridimensionata, coperta e poi tornata a un'altra grandezza (220 partite).

- Partite seguite (giocate viste giuste, nessuna sicura sbagliata, 20 prese, consiglio giusto dopo il ritorno): 170 su 220 (77,3%) → 182 su 220 (82,7%).
- Giocate viste registrate giuste: 7745 su 8480 (91,3%) → 8081 su 8480 (95,3%).
- Giocate registrate sicure ma sbagliate: 342 → 195.
- Con il tavolo coperto per due prese intere: partite seguite 4 su 20 → 16 su 20; le partite che non arrivavano in fondo (meno di 20 prese) sono passate da 15 a 8 su tutto il banco.
- 14 partite migliorano, nessuna peggiora (confronto riga per riga).

Banchi esistenti: avvio a partita già cominciata (84 partite) identico riga per riga; lag, rivincite e prima presa: vedi la PR.

## Installazione

Scarica **BrisMaster-Setup.exe** da **Assets** per installare o aggiornare l’app in Windows. **BrisMaster.exe** è la versione portatile.
